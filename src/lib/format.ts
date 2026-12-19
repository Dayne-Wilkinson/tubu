const UNITS = ["B", "KB", "MB", "GB", "TB"];

export function formatBytes(bytes: number | null | undefined, digits = 1): string {
  if (bytes == null || !Number.isFinite(bytes) || bytes < 0) return "—";
  if (bytes < 1024) return `${Math.round(bytes)} B`;
  let value = bytes;
  let unit = 0;
  while (value >= 1024 && unit < UNITS.length - 1) {
    value /= 1024;
    unit++;
  }
  return `${value.toFixed(value >= 100 ? 0 : digits)} ${UNITS[unit]}`;
}

export function formatSpeed(bytesPerSec: number | null | undefined): string {
  if (bytesPerSec == null || !Number.isFinite(bytesPerSec) || bytesPerSec <= 0) return "—";
  return `${formatBytes(bytesPerSec)}/s`;
}

export function formatDuration(seconds: number | null | undefined): string {
  if (seconds == null || !Number.isFinite(seconds) || seconds < 0) return "—";
  const s = Math.floor(seconds % 60);
  const m = Math.floor((seconds / 60) % 60);
  const h = Math.floor(seconds / 3600);
  const pad = (n: number) => n.toString().padStart(2, "0");
  return h > 0 ? `${h}:${pad(m)}:${pad(s)}` : `${m}:${pad(s)}`;
}

export function formatEta(seconds: number | null | undefined): string {
  if (seconds == null || !Number.isFinite(seconds) || seconds < 0) return "—";
  if (seconds < 60) return `${Math.ceil(seconds)}s`;
  const m = Math.floor(seconds / 60);
  if (m < 60) return `${m}m ${Math.floor(seconds % 60)}s`;
  const h = Math.floor(m / 60);
  return `${h}h ${m % 60}m`;
}

export function formatDate(epochSeconds: number | null | undefined): string {
  if (!epochSeconds) return "—";
  return new Date(epochSeconds * 1000).toLocaleString(undefined, {
    dateStyle: "medium",
    timeStyle: "short",
  });
}

/** yt-dlp upload_date is YYYYMMDD. */
export function formatUploadDate(value: string | null | undefined): string {
  if (!value || value.length !== 8) return "";
  const d = new Date(`${value.slice(0, 4)}-${value.slice(4, 6)}-${value.slice(6, 8)}T00:00:00`);
  return d.toLocaleDateString(undefined, { dateStyle: "medium" });
}

export function formatCount(n: number | null | undefined): string {
  if (n == null) return "";
  return new Intl.NumberFormat(undefined, { notation: "compact" }).format(n);
}

export type UrlKind =
  | { kind: "invalid" }
  | { kind: "video"; url: string }
  | { kind: "playlist"; url: string }
  | { kind: "both"; url: string }
  | { kind: "other"; url: string };

/** Classifies a pasted URL. "both" means a watch URL that also carries a playlist id. */
export function classifyUrl(input: string): UrlKind {
  const text = input.trim();
  if (!text) return { kind: "invalid" };
  let url: URL;
  try {
    url = new URL(/^https?:\/\//i.test(text) ? text : `https://${text}`);
  } catch {
    return { kind: "invalid" };
  }
  if (!url.hostname.includes(".")) return { kind: "invalid" };
  const host = url.hostname.replace(/^www\.|^m\.|^music\./, "");
  const href = url.toString();
  if (host === "youtu.be") {
    return url.searchParams.get("list")
      ? { kind: "both", url: href }
      : { kind: "video", url: href };
  }
  if (host === "youtube.com" || host === "youtube-nocookie.com") {
    const hasVideo = url.searchParams.has("v") || /^\/(shorts|live|embed|v)\//.test(url.pathname);
    const hasList = url.searchParams.has("list");
    if (hasVideo && hasList) return { kind: "both", url: href };
    if (hasVideo) return { kind: "video", url: href };
    return { kind: "playlist", url: href };
  }
  return { kind: "other", url: href };
}
