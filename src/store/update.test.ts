import { beforeEach, describe, expect, it, vi } from "vitest";
import type { AppUpdate, Job, Settings } from "@/lib/types";

const api = vi.hoisted(() => ({
  checkAppUpdate: vi.fn(),
  downloadAppUpdate: vi.fn(),
  installAppUpdate: vi.fn(),
  openUrl: vi.fn(),
}));

vi.mock("@/lib/ipc", () => ({
  api,
  events: { onAppUpdateProgress: vi.fn(() => Promise.resolve(() => {})) },
  errorMessage: (e: unknown) => String(e),
}));
vi.mock("sonner", () => ({
  toast: { success: vi.fn(), info: vi.fn(), error: vi.fn() },
}));

const { useApp } = await import("@/store/app");
const { useUpdate } = await import("@/store/update");

const initial = useUpdate.getState();

function update(patch: Partial<AppUpdate> = {}): AppUpdate {
  return {
    version: "0.2.0",
    currentVersion: "0.1.0",
    mode: "installer",
    releaseUrl: "https://github.com/Dayne-Wilkinson/tubu/releases/tag/v0.2.0",
    ready: false,
    ...patch,
  };
}

function setAutoUpdate(autoUpdateApp: boolean) {
  useApp.setState({ settings: { autoUpdateApp } as Settings });
}

function setJobs(statuses: Job["status"][]) {
  useApp.setState({ jobs: statuses.map((status, id) => ({ id, status }) as Job) });
}

beforeEach(() => {
  vi.clearAllMocks();
  useUpdate.setState(initial, true);
  setAutoUpdate(true);
  setJobs([]);
  api.downloadAppUpdate.mockResolvedValue(undefined);
  api.installAppUpdate.mockResolvedValue(undefined);
});

describe("app update store", () => {
  it("stays idle when there is no update", async () => {
    api.checkAppUpdate.mockResolvedValue(null);
    await useUpdate.getState().check();
    expect(useUpdate.getState().phase).toBe("idle");
    expect(useUpdate.getState().lastChecked).not.toBeNull();
    expect(api.downloadAppUpdate).not.toHaveBeenCalled();
  });

  it("downloads in the background when automatic updates are on", async () => {
    api.checkAppUpdate.mockResolvedValue(update());
    await useUpdate.getState().check();
    expect(api.downloadAppUpdate).toHaveBeenCalledOnce();
    expect(useUpdate.getState().phase).toBe("ready");
    expect(useUpdate.getState().update?.ready).toBe(true);
  });

  it("only announces the update when automatic updates are off", async () => {
    setAutoUpdate(false);
    api.checkAppUpdate.mockResolvedValue(update());
    await useUpdate.getState().check();
    expect(api.downloadAppUpdate).not.toHaveBeenCalled();
    expect(useUpdate.getState().phase).toBe("available");
  });

  it("never downloads for copies that can't update themselves", async () => {
    api.checkAppUpdate.mockResolvedValue(update({ mode: "manual" }));
    await useUpdate.getState().check(true);
    expect(api.downloadAppUpdate).not.toHaveBeenCalled();
    expect(useUpdate.getState().phase).toBe("available");
  });

  it("keeps the previous state when a check fails", async () => {
    api.checkAppUpdate.mockResolvedValue(update());
    await useUpdate.getState().check();
    api.checkAppUpdate.mockRejectedValue("offline");
    await useUpdate.getState().check();
    expect(useUpdate.getState().phase).toBe("ready");
    expect(useUpdate.getState().error).toBe("offline");
  });

  it("returns to available when the download fails", async () => {
    api.checkAppUpdate.mockResolvedValue(update());
    api.downloadAppUpdate.mockRejectedValue("connection reset");
    await useUpdate.getState().check();
    expect(useUpdate.getState().phase).toBe("available");
    expect(useUpdate.getState().error).toBe("connection reset");
  });

  it("asks before restarting while downloads are unfinished", async () => {
    api.checkAppUpdate.mockResolvedValue(update());
    await useUpdate.getState().check();
    setJobs(["downloading", "paused", "completed"]);
    useUpdate.getState().restart();
    expect(useUpdate.getState().confirming).toBe(true);
    expect(api.installAppUpdate).not.toHaveBeenCalled();
  });

  it("installs straight away when nothing is downloading", async () => {
    api.checkAppUpdate.mockResolvedValue(update());
    await useUpdate.getState().check();
    setJobs(["completed", "failed", "cancelled"]);
    useUpdate.getState().restart();
    await vi.waitFor(() => expect(api.installAppUpdate).toHaveBeenCalledOnce());
  });

  it("stays ready to retry when installing fails", async () => {
    api.checkAppUpdate.mockResolvedValue(update());
    api.installAppUpdate.mockRejectedValue("access denied");
    await useUpdate.getState().check();
    await useUpdate.getState().installNow();
    expect(useUpdate.getState().phase).toBe("ready");
    expect(useUpdate.getState().error).toBe("access denied");
  });

  it("forgets a deferred install when a different version appears", async () => {
    api.checkAppUpdate.mockResolvedValue(update());
    await useUpdate.getState().check();
    useUpdate.getState().waitForDownloads();
    expect(useUpdate.getState().installWhenIdle).toBe(true);
    setAutoUpdate(false);
    api.checkAppUpdate.mockResolvedValue(update({ version: "0.3.0" }));
    await useUpdate.getState().check();
    expect(useUpdate.getState().installWhenIdle).toBe(false);
  });
});
