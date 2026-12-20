import * as React from "react";
import { create } from "zustand";
import { toast } from "sonner";
import { api, errorMessage, events } from "@/lib/ipc";
import { isFinished } from "@/lib/options";
import type { AppUpdate, AppUpdateProgress } from "@/lib/types";
import { useApp } from "@/store/app";

export type UpdatePhase =
  "idle" | "checking" | "available" | "downloading" | "ready" | "installing";

const FIRST_CHECK_DELAY = 5_000;
const CHECK_INTERVAL = 6 * 60 * 60 * 1000;

export const KEPT_DATA_NOTE = "Your settings, history, presets and tools are kept.";

export interface UpdateState {
  phase: UpdatePhase;
  update: AppUpdate | null;
  progress: AppUpdateProgress | null;
  error: string | null;
  lastChecked: number | null;
  /** Restart into the update once no download is unfinished. */
  installWhenIdle: boolean;
  /** The "downloads are running" dialog is open. */
  confirming: boolean;

  /** `manual`: the user asked, so report "up to date" and errors, and download right away. */
  check: (manual?: boolean) => Promise<void>;
  download: (manual?: boolean) => Promise<void>;
  /** Installs now, or asks first when downloads would be interrupted. */
  restart: () => void;
  installNow: () => Promise<void>;
  waitForDownloads: () => void;
  setConfirming: (open: boolean) => void;
}

/** Downloads a restart would lose: the queue isn't kept between sessions. */
export function unfinishedJobCount(): number {
  return useApp.getState().jobs.filter((j) => !isFinished(j)).length;
}

let progressListener: Promise<unknown> | null = null;

export const useUpdate = create<UpdateState>((set, get) => ({
  phase: "idle",
  update: null,
  progress: null,
  error: null,
  lastChecked: null,
  installWhenIdle: false,
  confirming: false,

  check: async (manual = false) => {
    const before = get();
    if (
      before.phase === "checking" ||
      before.phase === "downloading" ||
      before.phase === "installing"
    ) {
      return;
    }
    set({ phase: "checking", error: null });
    let update: AppUpdate | null;
    try {
      update = await api.checkAppUpdate();
    } catch (e) {
      set({ phase: before.phase, error: errorMessage(e), lastChecked: Date.now() });
      if (manual) toast.error("Couldn't check for updates", { description: errorMessage(e) });
      return;
    }
    set({ lastChecked: Date.now() });
    if (!update) {
      set({ phase: "idle", update: null, installWhenIdle: false });
      if (manual) toast.success("Tubu is up to date");
      return;
    }

    const isNew = before.update?.version !== update.version;
    set({
      update,
      phase: update.ready ? "ready" : "available",
      installWhenIdle: isNew ? false : before.installWhenIdle,
    });
    if (update.ready) return;

    if (update.mode === "manual") {
      if (isNew || manual) {
        toast.info(`Tubu ${update.version} is available`, {
          description: "Download it from the releases page.",
          action: { label: "Open", onClick: () => void api.openUrl(update.releaseUrl) },
          duration: 15_000,
        });
      }
      return;
    }
    if (manual || useApp.getState().settings?.autoUpdateApp) {
      await get().download(manual);
    } else if (isNew) {
      toast.info(`Tubu ${update.version} is available`, {
        action: { label: "Download", onClick: () => void get().download(true) },
        duration: 15_000,
      });
    }
  },

  download: async (manual = false) => {
    const { update, phase } = get();
    if (!update || update.mode === "manual" || phase !== "available") return;
    progressListener ??= events.onAppUpdateProgress((progress) => set({ progress }));
    await progressListener;
    set({ phase: "downloading", progress: null, error: null });
    try {
      await api.downloadAppUpdate();
    } catch (e) {
      set({ phase: "available", error: errorMessage(e) });
      if (manual) toast.error("Couldn't download the update", { description: errorMessage(e) });
      return;
    }
    set({ phase: "ready", update: { ...update, ready: true } });
    toast.success(`Tubu ${update.version} is ready to install`, {
      description: `Restart Tubu to finish updating. ${KEPT_DATA_NOTE}`,
      action: { label: "Restart now", onClick: () => get().restart() },
      duration: 20_000,
    });
  },

  restart: () => {
    if (get().phase !== "ready") return;
    if (unfinishedJobCount() > 0) set({ confirming: true });
    else void get().installNow();
  },

  installNow: async () => {
    if (get().phase !== "ready") return;
    set({ phase: "installing", confirming: false, installWhenIdle: false, error: null });
    try {
      // On success Tubu exits and the new version starts.
      await api.installAppUpdate();
    } catch (e) {
      set({ phase: "ready", error: errorMessage(e) });
      toast.error("Couldn't install the update", { description: errorMessage(e) });
    }
  },

  waitForDownloads: () => {
    set({ installWhenIdle: true, confirming: false });
    toast.info("Tubu will restart to update once all downloads have finished.");
  },

  setConfirming: (confirming) => set({ confirming }),
}));

/** Background checks while the main UI is open, plus the deferred "restart when idle". */
export function useAppUpdates() {
  const enabled = useApp((s) => !!s.settings?.autoUpdateApp && s.info?.debug === false);
  React.useEffect(() => {
    if (!enabled) return;
    const run = () => {
      const { phase, check } = useUpdate.getState();
      if (phase === "idle" || phase === "available") void check();
    };
    const first = window.setTimeout(run, FIRST_CHECK_DELAY);
    const interval = window.setInterval(run, CHECK_INTERVAL);
    return () => {
      window.clearTimeout(first);
      window.clearInterval(interval);
    };
  }, [enabled]);

  const waiting = useUpdate((s) => s.installWhenIdle && s.phase === "ready");
  const unfinished = useApp((s) => s.jobs.filter((j) => !isFinished(j)).length);
  React.useEffect(() => {
    if (waiting && unfinished === 0) void useUpdate.getState().installNow();
  }, [waiting, unfinished]);
}
