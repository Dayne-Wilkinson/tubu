import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  AppInfo,
  AppUpdate,
  AppUpdateProgress,
  Backoff,
  DownloadOptions,
  HistoryEntry,
  Job,
  NewJob,
  Plan,
  Preset,
  ProbeResponse,
  Settings,
  ToolId,
  ToolProgress,
  ToolStatus,
  UpdateInfo,
} from "./types";

export const api = {
  appInfo: () => invoke<AppInfo>("app_info"),
  getSettings: () => invoke<Settings>("get_settings"),
  saveSettings: (settings: Settings) => invoke<Settings>("save_settings", { settings }),

  toolsStatus: () => invoke<ToolStatus[]>("tools_status"),
  installTool: (id: ToolId) => invoke<ToolStatus>("install_tool", { id }),
  installMissingTools: () => invoke<ToolStatus[]>("install_missing_tools"),
  checkYtdlpUpdate: () => invoke<UpdateInfo>("check_ytdlp_update"),
  updateYtdlp: () => invoke<ToolStatus>("update_ytdlp"),

  probeUrl: (url: string, options: DownloadOptions, playlist?: boolean) =>
    invoke<ProbeResponse>("probe_url", { url, playlist: playlist ?? null, options }),
  planVideo: (url: string, options: DownloadOptions) =>
    invoke<Plan>("plan_video", { url, options }),

  enqueue: (jobs: NewJob[]) => invoke<Job[]>("enqueue", { jobs }),
  listJobs: () => invoke<Job[]>("list_jobs"),
  pauseJob: (id: number) => invoke<void>("pause_job", { id }),
  resumeJob: (id: number) => invoke<void>("resume_job", { id }),
  cancelJob: (id: number) => invoke<void>("cancel_job", { id }),
  removeJob: (id: number) => invoke<void>("remove_job", { id }),
  clearFinished: () => invoke<void>("clear_finished"),
  pauseAll: () => invoke<void>("pause_all"),
  resumeAll: () => invoke<void>("resume_all"),
  jobLog: (id: number) => invoke<string[]>("job_log", { id }),
  queueBackoff: () => invoke<Backoff>("queue_backoff"),

  listPresets: () => invoke<Preset[]>("list_presets"),
  savePreset: (id: string | null, name: string, description: string, options: DownloadOptions) =>
    invoke<Preset>("save_preset", { id, name, description, options }),
  deletePreset: (id: string) => invoke<void>("delete_preset", { id }),

  listHistory: (query?: string, limit?: number, offset?: number) =>
    invoke<HistoryEntry[]>("list_history", {
      query: query || null,
      limit: limit ?? null,
      offset: offset ?? null,
    }),
  deleteHistory: (id: number) => invoke<void>("delete_history", { id }),
  clearHistory: () => invoke<void>("clear_history"),

  pathExists: (path: string) => invoke<boolean>("path_exists", { path }),
  openPath: (path: string) => invoke<void>("open_path", { path }),
  revealPath: (path: string) => invoke<void>("reveal_path", { path }),
  openUrl: (url: string) => invoke<void>("open_url", { url }),

  checkAppUpdate: () => invoke<AppUpdate | null>("app_update_check"),
  downloadAppUpdate: () => invoke<void>("app_update_download"),
  installAppUpdate: () => invoke<void>("app_update_install"),
};

export interface ToolUpdated {
  tool: ToolId;
  version: string;
}

export const events = {
  onJobUpdate: (cb: (job: Job) => void): Promise<UnlistenFn> =>
    listen<Job>("jobs://update", (e) => cb(e.payload)),
  onJobRemoved: (cb: (id: number) => void): Promise<UnlistenFn> =>
    listen<number>("jobs://removed", (e) => cb(e.payload)),
  onBackoff: (cb: (b: Backoff) => void): Promise<UnlistenFn> =>
    listen<Backoff>("queue://backoff", (e) => cb(e.payload)),
  onToolProgress: (cb: (p: ToolProgress) => void): Promise<UnlistenFn> =>
    listen<ToolProgress>("tools://progress", (e) => cb(e.payload)),
  onToolUpdated: (cb: (u: ToolUpdated) => void): Promise<UnlistenFn> =>
    listen<ToolUpdated>("tools://updated", (e) => cb(e.payload)),
  onAppUpdateProgress: (cb: (p: AppUpdateProgress) => void): Promise<UnlistenFn> =>
    listen<AppUpdateProgress>("app-update://progress", (e) => cb(e.payload)),
};

/** Tauri command errors arrive as plain strings. */
export function errorMessage(e: unknown): string {
  if (typeof e === "string") return e;
  if (e instanceof Error) return e.message;
  return String(e);
}
