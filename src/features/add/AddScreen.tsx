import * as React from "react";
import { AnimatePresence, motion } from "motion/react";
import { readText } from "@tauri-apps/plugin-clipboard-manager";
import {
  AlertCircle,
  ArrowRight,
  ClipboardPaste,
  Film,
  Layers,
  Link2,
  ListVideo,
  Loader2,
  X,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import { Skeleton } from "@/components/ui/misc";
import { Kbd } from "@/components/ui/misc";
import { VideoPanel } from "./VideoPanel";
import { PlaylistPanel } from "@/features/playlist/PlaylistPanel";
import { api, errorMessage } from "@/lib/ipc";
import { classifyUrl } from "@/lib/format";
import { defaultOptions } from "@/lib/options";
import type { DownloadOptions, ProbeResponse } from "@/lib/types";
import { useApp } from "@/store/app";
import { cn } from "@/lib/utils";

interface Probed {
  url: string;
  response: ProbeResponse;
  options: DownloadOptions;
  presetId: string;
  key: number;
}

function LoadingCard() {
  return (
    <div className="rounded-xl border bg-card/70 p-5">
      <div className="flex gap-5">
        <Skeleton className="aspect-video w-72" />
        <div className="flex-1 space-y-3">
          <Skeleton className="h-6 w-3/4" />
          <Skeleton className="h-4 w-1/2" />
          <div className="flex gap-2 pt-2">
            <Skeleton className="h-5 w-24" />
            <Skeleton className="h-5 w-24" />
            <Skeleton className="h-5 w-24" />
          </div>
          <Skeleton className="mt-6 h-7 w-2/3" />
        </div>
      </div>
    </div>
  );
}

function Feature({
  icon: Icon,
  title,
  text,
}: {
  icon: React.ComponentType<{ className?: string }>;
  title: string;
  text: string;
}) {
  return (
    <div className="rounded-xl border bg-card/50 p-4">
      <Icon className="size-5 text-primary" />
      <div className="mt-3 text-sm font-medium">{title}</div>
      <div className="mt-1 text-xs leading-relaxed text-muted-foreground">{text}</div>
    </div>
  );
}

export function AddScreen() {
  const settings = useApp((s) => s.settings);
  const presets = useApp((s) => s.presets);
  const pendingUrl = useApp((s) => s.pendingUrl);
  const consumePendingUrl = useApp((s) => s.consumePendingUrl);
  const view = useApp((s) => s.view);

  const [url, setUrl] = React.useState("");
  const [loading, setLoading] = React.useState(false);
  const [error, setError] = React.useState<string | null>(null);
  const [probed, setProbed] = React.useState<Probed | null>(null);
  const [clipboardUrl, setClipboardUrl] = React.useState<string | null>(null);
  const [dragging, setDragging] = React.useState(false);
  const inputRef = React.useRef<HTMLInputElement>(null);
  const requestId = React.useRef(0);

  const kind = classifyUrl(url);

  const fetchUrl = React.useCallback(
    async (raw: string, playlist?: boolean) => {
      const k = classifyUrl(raw);
      if (k.kind === "invalid") {
        setError("That doesn't look like a link.");
        return;
      }
      const presetId = settings?.defaultPreset ?? "builtin:everything";
      const options = presets.find((p) => p.id === presetId)?.options ?? defaultOptions();
      const id = ++requestId.current;
      setUrl(k.url);
      setError(null);
      setLoading(true);
      setProbed(null);
      try {
        const wantPlaylist =
          playlist ?? (k.kind === "playlist" ? true : k.kind === "both" ? false : undefined);
        const response = await api.probeUrl(k.url, options, wantPlaylist);
        if (id !== requestId.current) return;
        setProbed({ url: k.url, response, options, presetId, key: id });
      } catch (e) {
        if (id === requestId.current) setError(errorMessage(e));
      } finally {
        if (id === requestId.current) setLoading(false);
      }
    },
    [settings?.defaultPreset, presets],
  );

  React.useEffect(() => {
    if (!pendingUrl) return;
    const next = consumePendingUrl();
    if (next) void fetchUrl(next);
  }, [pendingUrl, consumePendingUrl, fetchUrl]);

  // Offer the clipboard link whenever the screen is shown with nothing loaded.
  React.useEffect(() => {
    if (view !== "add" || probed || loading || url) return;
    let cancelled = false;
    readText()
      .then((text) => {
        if (cancelled) return;
        const k = classifyUrl(text ?? "");
        setClipboardUrl(
          k.kind === "video" || k.kind === "playlist" || k.kind === "both" ? k.url : null,
        );
      })
      .catch(() => setClipboardUrl(null));
    return () => {
      cancelled = true;
    };
  }, [view, probed, loading, url]);

  const reset = () => {
    requestId.current++;
    setProbed(null);
    setUrl("");
    setError(null);
    setLoading(false);
    inputRef.current?.focus();
  };

  const pasteAndGo = async () => {
    try {
      const text = (await readText()) ?? "";
      if (text.trim()) void fetchUrl(text.trim());
    } catch {
      inputRef.current?.focus();
    }
  };

  const onDrop = (e: React.DragEvent) => {
    e.preventDefault();
    setDragging(false);
    const text = e.dataTransfer.getData("text/uri-list") || e.dataTransfer.getData("text/plain");
    const first = text.split(/\r?\n/).find((l) => l && !l.startsWith("#"));
    if (first) void fetchUrl(first.trim());
  };

  return (
    <div
      onDragOver={(e) => {
        e.preventDefault();
        setDragging(true);
      }}
      onDragLeave={() => setDragging(false)}
      onDrop={onDrop}
      className="space-y-5"
    >
      <div>
        <h1 className="text-2xl font-semibold tracking-tight">New download</h1>
        <p className="mt-1 text-sm text-muted-foreground">
          Paste a YouTube video, playlist or channel link. Tubu picks the best quality and keeps
          every audio track and subtitle by default.
        </p>
      </div>

      <form
        onSubmit={(e) => {
          e.preventDefault();
          void fetchUrl(url);
        }}
        className={cn(
          "flex items-center gap-2 rounded-2xl border bg-card/80 p-2 shadow-lg shadow-black/5 backdrop-blur transition-all focus-within:border-primary/50 focus-within:ring-4 focus-within:ring-primary/10",
          dragging && "border-primary ring-4 ring-primary/20",
        )}
      >
        <Link2 className="ml-3 size-5 shrink-0 text-muted-foreground" />
        <input
          ref={inputRef}
          autoFocus
          value={url}
          onChange={(e) => {
            setUrl(e.target.value);
            setError(null);
          }}
          onPaste={(e) => {
            const text = e.clipboardData.getData("text").trim();
            if (classifyUrl(text).kind !== "invalid" && !url) {
              e.preventDefault();
              void fetchUrl(text);
            }
          }}
          placeholder="https://www.youtube.com/watch?v=…"
          spellCheck={false}
          className="h-11 min-w-0 flex-1 bg-transparent text-base outline-none placeholder:text-muted-foreground/60"
        />
        {url && !loading && (
          <Button type="button" variant="ghost" size="icon-sm" onClick={reset}>
            <X />
          </Button>
        )}
        {!url && (
          <Button type="button" variant="outline" onClick={() => void pasteAndGo()}>
            <ClipboardPaste />
            Paste
          </Button>
        )}
        <Button
          type="submit"
          variant="brand"
          size="lg"
          disabled={loading || kind.kind === "invalid"}
        >
          {loading ? <Loader2 className="animate-spin" /> : <ArrowRight />}
          {loading ? "Fetching" : "Fetch"}
        </Button>
      </form>

      {kind.kind === "both" && !loading && (
        <div className="flex items-center gap-2 text-sm">
          <span className="text-muted-foreground">This link is a video inside a playlist:</span>
          <Button
            variant={probed?.response.kind === "video" ? "secondary" : "outline"}
            size="sm"
            onClick={() => void fetchUrl(url, false)}
          >
            <Film />
            Just this video
          </Button>
          <Button
            variant={probed?.response.kind === "playlist" ? "secondary" : "outline"}
            size="sm"
            onClick={() => void fetchUrl(url, true)}
          >
            <ListVideo />
            Whole playlist
          </Button>
        </div>
      )}

      <AnimatePresence mode="wait">
        {error && (
          <motion.div
            key="error"
            initial={{ opacity: 0, y: -4 }}
            animate={{ opacity: 1, y: 0 }}
            exit={{ opacity: 0 }}
            className="flex items-start gap-3 rounded-xl border border-destructive/30 bg-destructive/10 p-4 text-sm"
          >
            <AlertCircle className="mt-0.5 size-4 shrink-0 text-destructive" />
            <div className="min-w-0 flex-1 break-words selectable">{error}</div>
            <Button variant="outline" size="sm" onClick={() => void fetchUrl(url)}>
              Try again
            </Button>
          </motion.div>
        )}
      </AnimatePresence>

      {loading && <LoadingCard />}

      {probed?.response.kind === "video" && (
        <VideoPanel
          key={probed.key}
          video={probed.response.video}
          initialPlan={probed.response.plan}
          initialPlanError={probed.response.planError}
          initialOptions={probed.options}
          initialPresetId={probed.presetId}
          alreadyDownloaded={probed.response.alreadyDownloaded}
          onQueued={reset}
        />
      )}
      {probed?.response.kind === "playlist" && (
        <PlaylistPanel
          key={probed.key}
          playlist={probed.response.playlist}
          initialOptions={probed.options}
          initialPresetId={probed.presetId}
          onQueued={reset}
        />
      )}

      {!probed && !loading && !error && (
        <div className="space-y-5 pt-2">
          {clipboardUrl && !url && (
            <motion.button
              initial={{ opacity: 0, y: 4 }}
              animate={{ opacity: 1, y: 0 }}
              onClick={() => void fetchUrl(clipboardUrl)}
              className="flex w-full cursor-pointer items-center gap-3 rounded-xl border border-primary/30 bg-primary/5 px-4 py-3 text-left transition-colors hover:bg-primary/10"
            >
              <ClipboardPaste className="size-4 shrink-0 text-primary" />
              <span className="text-sm">Link on your clipboard:</span>
              <span className="min-w-0 flex-1 truncate font-mono text-xs text-muted-foreground">
                {clipboardUrl}
              </span>
              <span className="text-sm font-medium text-primary">Fetch</span>
            </motion.button>
          )}
          <div className="grid grid-cols-3 gap-3">
            <Feature
              icon={Film}
              title="Everything in one file"
              text="Best video, every audio language, all subtitles, chapters and cover art, merged into a single MKV."
            />
            <Feature
              icon={ListVideo}
              title="Whole playlists"
              text="Paste a playlist or channel to pick videos and save them into one folder, numbered in order."
            />
            <Feature
              icon={Layers}
              title="Presets"
              text="Switch to MP4 for compatibility or MP3 for audio, or save your own presets."
            />
          </div>
          <p className="text-center text-xs text-muted-foreground">
            Tip: press <Kbd>Ctrl</Kbd> + <Kbd>V</Kbd> anywhere in Tubu to start a download, or drop
            a link here.
          </p>
        </div>
      )}
    </div>
  );
}
