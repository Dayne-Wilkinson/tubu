// Mirrors the camelCase serde types in src-tauri/src.

export type Mode = "videoAudio" | "audioOnly" | "videoOnly";
export type Container = "mkv" | "mp4" | "webm";
export type AudioFormatChoice = "best" | "m4a" | "opus" | "mp3" | "flac" | "wav";
export type VideoCodec = "any" | "av1" | "vp9" | "h264";
export type TrackSelectionKind = "all" | "original" | "none" | "languages";
export type AutoSubs = "none" | "original";
export type SubtitleMode = "embed" | "separate" | "both";

export interface TrackSelection {
  kind: TrackSelectionKind;
  languages: string[];
}

export interface DownloadOptions {
  mode: Mode;
  container: Container;
  audioFormat: AudioFormatChoice;
  maxHeight: number | null;
  videoCodec: VideoCodec;
  preferHdr: boolean;
  audio: TrackSelection;
  subtitles: TrackSelection;
  autoSubs: AutoSubs;
  subtitleMode: SubtitleMode;
  embedThumbnail: boolean;
  embedChapters: boolean;
  embedMetadata: boolean;
  writeThumbnail: boolean;
  writeDescription: boolean;
  writeInfoJson: boolean;
  keepUploadMtime: boolean;
  videoFormatId: string | null;
  audioFormatIds: string[] | null;
  subtitleLangs: string[] | null;
  autoSubtitleLangs: string[] | null;
}

export interface Preset {
  id: string;
  name: string;
  description: string;
  builtin: boolean;
  options: DownloadOptions;
}

export interface VideoFormat {
  id: string;
  ext: string;
  codec: string;
  codecRaw: string;
  width: number | null;
  height: number | null;
  fps: number | null;
  tbr: number | null;
  filesize: number | null;
  filesizeApprox: boolean;
  hdr: boolean;
  dynamicRange: string | null;
  hasAudio: boolean;
  protocol: string;
  label: string;
}

export interface AudioFormat {
  id: string;
  ext: string;
  codec: string;
  abr: number | null;
  asr: number | null;
  channels: number | null;
  filesize: number | null;
  filesizeApprox: boolean;
  language: string | null;
  note: string | null;
  drc: boolean;
  trackKey: string;
}

export interface AudioTrack {
  key: string;
  language: string | null;
  note: string | null;
  isOriginal: boolean;
  isDescriptive: boolean;
  isAutoDub: boolean;
  formatIds: string[];
}

export interface SubtitleTrack {
  lang: string;
  name: string | null;
  auto: boolean;
  isOriginal: boolean;
  exts: string[];
}

export interface VideoInfo {
  id: string;
  url: string;
  title: string;
  channel: string | null;
  duration: number | null;
  thumbnail: string | null;
  uploadDate: string | null;
  viewCount: number | null;
  liveStatus: string | null;
  language: string | null;
  videoFormats: VideoFormat[];
  audioFormats: AudioFormat[];
  audioTracks: AudioTrack[];
  subtitles: SubtitleTrack[];
  autoCaptions: SubtitleTrack[];
  chapterCount: number;
}

export interface PlaylistEntry {
  index: number;
  id: string;
  url: string;
  title: string;
  channel: string | null;
  duration: number | null;
  thumbnail: string | null;
  unavailable: boolean;
  alreadyDownloaded: boolean;
}

export interface PlaylistInfo {
  id: string;
  url: string;
  title: string;
  channel: string | null;
  thumbnail: string | null;
  entries: PlaylistEntry[];
}

export interface StreamPlan {
  formatId: string;
  kind: "video" | "audio";
  label: string;
  size: number | null;
}

export interface Plan {
  video: VideoFormat | null;
  audio: AudioFormat[];
  subtitleLangs: string[];
  autoSubtitleLangs: string[];
  formatSpec: string;
  multiAudio: boolean;
  estimatedSize: number | null;
  summary: string;
  warnings: string[];
  streams: StreamPlan[];
}

export type ProbeResponse =
  | {
      kind: "video";
      video: VideoInfo;
      plan: Plan | null;
      planError: string | null;
      alreadyDownloaded: boolean;
    }
  | { kind: "playlist"; playlist: PlaylistInfo };

export type JobStatus =
  | "queued"
  | "probing"
  | "downloading"
  | "processing"
  | "paused"
  | "completed"
  | "failed"
  | "cancelled";

export type FailureKind =
  "rateLimited" | "network" | "postProcess" | "permanent" | "local" | "unknown";

export interface PlaylistRef {
  id: string | null;
  title: string;
  index: number;
  total: number;
}

export interface NewJob {
  url: string;
  title?: string | null;
  thumbnail?: string | null;
  channel?: string | null;
  duration?: number | null;
  outputDir: string;
  options: DownloadOptions;
  playlist?: PlaylistRef | null;
  force?: boolean;
}

export interface Job {
  id: number;
  url: string;
  videoId: string | null;
  title: string;
  thumbnail: string | null;
  channel: string | null;
  duration: number | null;
  outputDir: string;
  playlist: PlaylistRef | null;
  options: DownloadOptions;
  force: boolean;
  status: JobStatus;
  stage: string;
  progress: number;
  downloaded: number;
  total: number | null;
  speed: number | null;
  eta: number | null;
  streamIndex: number;
  streamCount: number;
  streamLabel: string | null;
  throttled: boolean;
  skipped: boolean;
  error: string | null;
  warnings: string[];
  summary: string | null;
  outputPath: string | null;
  fileSize: number | null;
  createdAt: number;
  startedAt: number | null;
  finishedAt: number | null;
  /** Run order among queued jobs; automatic retries move to the back. */
  queueSeq: number;
  retries: number;
  retryLimit: number;
  slowMode: boolean;
  /** Epoch seconds before which an automatic retry won't start. */
  retryAt: number | null;
  failure: FailureKind | null;
}

export interface Backoff {
  /** Epoch seconds until which no new downloads start. */
  cooldownUntil: number | null;
  /** One download at a time, in slow mode, until a few succeed. */
  slow: boolean;
}

export interface HistoryEntry {
  id: number;
  videoId: string;
  url: string;
  title: string;
  channel: string | null;
  thumbnail: string | null;
  path: string | null;
  size: number | null;
  summary: string | null;
  playlist: string | null;
  completedAt: number;
}

export type ToolId = "yt-dlp" | "ffmpeg" | "deno" | "aria2";

export interface ToolStatus {
  id: ToolId;
  name: string;
  description: string;
  required: boolean;
  installed: boolean;
  path: string | null;
  version: string | null;
  managed: boolean;
  overridden: boolean;
  autoInstall: boolean;
}

export interface ToolProgress {
  tool: ToolId;
  phase: "downloading" | "verifying" | "extracting" | "done" | "error";
  downloaded: number;
  total: number | null;
  message: string | null;
}

export interface UpdateInfo {
  current: string | null;
  latest: string;
  updateAvailable: boolean;
  managed: boolean;
}

export interface Settings {
  downloadDir: string | null;
  maxConcurrent: number;
  fragments: number;
  useAria2: boolean;
  aria2Connections: number;
  rateLimit: string | null;
  autoRetries: number;
  theme: "dark" | "light" | "system" | string;
  autoUpdateYtdlp: boolean;
  lastUpdateCheck: number | null;
  autoUpdateApp: boolean;
  filenameTemplate: string;
  playlistSubfolder: boolean;
  playlistNumbering: boolean;
  useArchive: boolean;
  defaultPreset: string;
  showAutoTranslated: boolean;
  toolOverrides: Record<string, string>;
}

export interface AppInfo {
  version: string;
  portable: boolean;
  dataDir: string;
  toolsDir: string;
  logDir: string;
  defaultDownloadDir: string;
  os: string;
  arch: string;
  /** Development build: Tubu doesn't check for or install its own updates. */
  debug: boolean;
}

/** How this copy of Tubu applies an update. "manual" means download it from the releases page. */
export type AppUpdateMode = "installer" | "portable" | "manual";

export interface AppUpdate {
  version: string;
  currentVersion: string;
  mode: AppUpdateMode;
  releaseUrl: string;
  /** Downloaded and waiting for a restart. */
  ready: boolean;
}

export interface AppUpdateProgress {
  downloaded: number;
  total: number | null;
}
