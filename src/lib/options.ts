import type { DownloadOptions, Job, JobStatus } from "./types";

export function defaultOptions(): DownloadOptions {
  return {
    mode: "videoAudio",
    container: "mkv",
    audioFormat: "best",
    maxHeight: null,
    videoCodec: "any",
    preferHdr: false,
    audio: { kind: "all", languages: [] },
    subtitles: { kind: "all", languages: [] },
    autoSubs: "original",
    subtitleMode: "embed",
    embedThumbnail: true,
    embedChapters: true,
    embedMetadata: true,
    writeThumbnail: false,
    writeDescription: false,
    writeInfoJson: false,
    keepUploadMtime: false,
    videoFormatId: null,
    audioFormatIds: null,
    subtitleLangs: null,
    autoSubtitleLangs: null,
  };
}

/** Drops the per-video track overrides so options can apply to any video. */
export function genericOptions(o: DownloadOptions): DownloadOptions {
  return {
    ...o,
    videoFormatId: null,
    audioFormatIds: null,
    subtitleLangs: null,
    autoSubtitleLangs: null,
  };
}

export function hasOverrides(o: DownloadOptions): boolean {
  return (
    o.videoFormatId != null ||
    o.audioFormatIds != null ||
    o.subtitleLangs != null ||
    o.autoSubtitleLangs != null
  );
}

export const MODE_LABELS: Record<DownloadOptions["mode"], string> = {
  videoAudio: "Video + audio",
  audioOnly: "Audio only",
  videoOnly: "Video only (no audio)",
};

export const CONTAINER_LABELS: Record<DownloadOptions["container"], string> = {
  mkv: "MKV (recommended)",
  mp4: "MP4 (most compatible)",
  webm: "WebM",
};

export const AUDIO_FORMAT_LABELS: Record<DownloadOptions["audioFormat"], string> = {
  best: "Original (no re-encode)",
  m4a: "M4A (AAC)",
  opus: "Opus",
  mp3: "MP3",
  flac: "FLAC (lossless container)",
  wav: "WAV",
};

export const CODEC_LABELS: Record<DownloadOptions["videoCodec"], string> = {
  any: "Best available",
  av1: "Prefer AV1",
  vp9: "Prefer VP9",
  h264: "Prefer H.264 (compatible)",
};

export const HEIGHTS = [4320, 2160, 1440, 1080, 720, 480, 360, 240, 144];

export function heightLabel(h: number): string {
  if (h >= 4320) return "8K (4320p)";
  if (h >= 2160) return "4K (2160p)";
  if (h >= 1440) return "1440p";
  return `${h}p`;
}

const displayNames = (() => {
  try {
    return new Intl.DisplayNames(undefined, { type: "language" });
  } catch {
    return null;
  }
})();

/** Label for an automatic caption. Uploaded subtitles have no automatic label. */
export function automaticCaptionLabel(track: { auto: boolean; isOriginal: boolean }): string | null {
  if (!track.auto) return null;
  return track.isOriginal ? "auto" : "machine translation";
}

/** "en-US" → "English (United States)"; falls back to the raw code. */
export function languageName(code: string | null | undefined): string {
  if (!code || code === "und") return "Unknown language";
  const clean = code.replace(/-orig$/, "").replace(/_/g, "-");
  try {
    return displayNames?.of(clean) ?? code;
  } catch {
    return code;
  }
}

/** Name for an audio track, using the video's language when a lone track is untagged. */
export function trackLanguage(
  language: string | null,
  video: { language: string | null; audioTracks: unknown[] },
): string {
  if (language && language !== "und") return languageName(language);
  if (video.audioTracks.length <= 1) return video.language ? languageName(video.language) : "Audio";
  return "Unknown language";
}

export const ACTIVE_STATUSES: JobStatus[] = ["probing", "downloading", "processing"];

export function isActive(job: Pick<Job, "status">): boolean {
  return ACTIVE_STATUSES.includes(job.status);
}

export function isFinished(job: Pick<Job, "status">): boolean {
  return job.status === "completed" || job.status === "failed" || job.status === "cancelled";
}

export const STATUS_LABELS: Record<JobStatus, string> = {
  queued: "Queued",
  probing: "Preparing",
  downloading: "Downloading",
  processing: "Processing",
  paused: "Paused",
  completed: "Completed",
  failed: "Failed",
  cancelled: "Cancelled",
};
