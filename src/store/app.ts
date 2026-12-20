import { create } from "zustand";
import { toast } from "sonner";
import { api, errorMessage, events } from "@/lib/ipc";
import type {
  AppInfo,
  Backoff,
  Job,
  Preset,
  Settings,
  ToolId,
  ToolProgress,
  ToolStatus,
} from "@/lib/types";

export type View = "add" | "downloads" | "history" | "presets" | "settings";

interface AppState {
  ready: boolean;
  initError: string | null;
  info: AppInfo | null;
  settings: Settings | null;
  tools: ToolStatus[];
  toolProgress: Partial<Record<ToolId, ToolProgress>>;
  installing: boolean;
  jobs: Job[];
  backoff: Backoff | null;
  presets: Preset[];
  view: View;
  /** URL handed to the Add screen from elsewhere (history re-download, etc.). */
  pendingUrl: string | null;

  init: () => Promise<void>;
  setView: (view: View) => void;
  openUrlInAdd: (url: string) => void;
  consumePendingUrl: () => string | null;
  refreshTools: () => Promise<ToolStatus[]>;
  installMissing: () => Promise<boolean>;
  updateSettings: (patch: Partial<Settings>) => Promise<void>;
  refreshPresets: () => Promise<void>;
}

let initStarted = false;

function upsert(jobs: Job[], job: Job): Job[] {
  const i = jobs.findIndex((j) => j.id === job.id);
  if (i === -1) return [...jobs, job];
  const next = jobs.slice();
  next[i] = job;
  return next;
}

export const useApp = create<AppState>((set, get) => ({
  ready: false,
  initError: null,
  info: null,
  settings: null,
  tools: [],
  toolProgress: {},
  installing: false,
  jobs: [],
  backoff: null,
  presets: [],
  view: "add",
  pendingUrl: null,

  init: async () => {
    if (initStarted) return;
    initStarted = true;
    try {
      await Promise.all([
        events.onJobUpdate((job) => set((s) => ({ jobs: upsert(s.jobs, job) }))),
        events.onJobRemoved((id) => set((s) => ({ jobs: s.jobs.filter((j) => j.id !== id) }))),
        events.onBackoff((backoff) => set({ backoff })),
        events.onToolProgress((p) =>
          set((s) => ({ toolProgress: { ...s.toolProgress, [p.tool]: p } })),
        ),
        events.onToolUpdated((u) => {
          toast.success(`yt-dlp updated to ${u.version}`);
          void get().refreshTools();
        }),
      ]);
      const [info, settings, tools, jobs, presets, backoff] = await Promise.all([
        api.appInfo(),
        api.getSettings(),
        api.toolsStatus(),
        api.listJobs(),
        api.listPresets(),
        api.queueBackoff(),
      ]);
      set({ info, settings, tools, jobs, presets, backoff, ready: true });
    } catch (e) {
      set({ initError: errorMessage(e), ready: true });
    }
  },

  setView: (view) => set({ view }),
  openUrlInAdd: (url) => set({ pendingUrl: url, view: "add" }),
  consumePendingUrl: () => {
    const url = get().pendingUrl;
    if (url) set({ pendingUrl: null });
    return url;
  },

  refreshTools: async () => {
    const tools = await api.toolsStatus();
    set({ tools });
    return tools;
  },

  installMissing: async () => {
    set({ installing: true, toolProgress: {} });
    try {
      const tools = await api.installMissingTools();
      set({ tools });
      return true;
    } catch (e) {
      toast.error("Couldn't install the required tools", { description: errorMessage(e) });
      await get().refreshTools();
      return false;
    } finally {
      set({ installing: false });
    }
  },

  updateSettings: async (patch) => {
    const current = get().settings;
    if (!current) return;
    const optimistic = { ...current, ...patch };
    set({ settings: optimistic });
    try {
      const saved = await api.saveSettings(optimistic);
      set({ settings: saved });
    } catch (e) {
      set({ settings: current });
      toast.error("Couldn't save settings", { description: errorMessage(e) });
    }
  },

  refreshPresets: async () => {
    set({ presets: await api.listPresets() });
  },
}));

export function missingRequiredTools(tools: ToolStatus[]): ToolStatus[] {
  return tools.filter((t) => t.required && !t.installed);
}
