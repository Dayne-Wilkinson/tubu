import * as React from "react";
import { AnimatePresence, motion } from "motion/react";
import { toast } from "sonner";
import {
  ChevronDown,
  Download,
  FolderTree,
  ListChecks,
  Loader2,
  Search,
  SlidersHorizontal,
  User,
  Wand2,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import { Badge } from "@/components/ui/badge";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/misc";
import { Tooltip } from "@/components/ui/tooltip";
import { FolderField, Thumb } from "@/components/common";
import { OptionsEditor } from "@/features/options/OptionsEditor";
import { CUSTOM_PRESET, PresetPicker, SavePresetButton } from "@/features/options/PresetPicker";
import { CheckMark } from "@/features/add/TrackEditor";
import { CustomizeDialog } from "./CustomizeDialog";
import { api, errorMessage } from "@/lib/ipc";
import { formatDuration } from "@/lib/format";
import type { DownloadOptions, NewJob, PlaylistEntry, PlaylistInfo } from "@/lib/types";
import { useApp } from "@/store/app";
import { cn } from "@/lib/utils";

function joinPath(dir: string, name: string) {
  const sep = dir.includes("\\") ? "\\" : "/";
  return dir.replace(/[\\/]+$/, "") + sep + name;
}

/** Mirrors the backend's folder-name sanitising closely enough for a preview. */
function safeFolder(name: string) {
  const cleaned = Array.from(name, (c) =>
    c.charCodeAt(0) < 32 || '<>:"/\\|?*'.includes(c) ? "_" : c,
  );
  return cleaned.join("").trim().slice(0, 120) || "Playlist";
}

export function PlaylistPanel({
  playlist,
  initialOptions,
  initialPresetId,
  onQueued,
}: {
  playlist: PlaylistInfo;
  initialOptions: DownloadOptions;
  initialPresetId: string;
  onQueued: () => void;
}) {
  const settings = useApp((s) => s.settings);
  const setView = useApp((s) => s.setView);
  const entries = playlist.entries;

  const [selected, setSelected] = React.useState<Set<string>>(
    () =>
      new Set(
        entries
          .filter((e) => !e.unavailable && !(settings?.useArchive && e.alreadyDownloaded))
          .map((e) => e.id),
      ),
  );
  const [filter, setFilter] = React.useState("");
  const [presetId, setPresetId] = React.useState(initialPresetId);
  const [options, setOptions] = React.useState(initialOptions);
  const [outputDir, setOutputDir] = React.useState(settings?.downloadDir ?? "");
  const [showOptions, setShowOptions] = React.useState(false);
  const [overrides, setOverrides] = React.useState<Record<string, DownloadOptions>>({});
  const [customizing, setCustomizing] = React.useState<PlaylistEntry | null>(null);
  const [queueing, setQueueing] = React.useState(false);
  const lastClicked = React.useRef<number | null>(null);

  const visible = React.useMemo(() => {
    const q = filter.trim().toLowerCase();
    if (!q) return entries;
    return entries.filter(
      (e) => e.title.toLowerCase().includes(q) || e.channel?.toLowerCase().includes(q),
    );
  }, [entries, filter]);

  const available = entries.filter((e) => !e.unavailable);
  const downloadedCount = entries.filter((e) => e.alreadyDownloaded).length;
  const totalDuration = entries
    .filter((e) => selected.has(e.id))
    .reduce((s, e) => s + (e.duration ?? 0), 0);

  const toggle = (entry: PlaylistEntry, i: number, shift: boolean) => {
    setSelected((prev) => {
      const next = new Set(prev);
      const on = !prev.has(entry.id);
      if (shift && lastClicked.current != null) {
        const [a, b] = [lastClicked.current, i].sort((x, y) => x - y);
        for (const e of visible.slice(a, b + 1)) {
          if (e.unavailable) continue;
          if (on) next.add(e.id);
          else next.delete(e.id);
        }
      } else if (on) next.add(entry.id);
      else next.delete(entry.id);
      return next;
    });
    lastClicked.current = i;
  };

  const selectWhere = (pred: (e: PlaylistEntry) => boolean) =>
    setSelected(new Set(entries.filter((e) => !e.unavailable && pred(e)).map((e) => e.id)));

  const subfolder = settings?.playlistSubfolder ?? true;
  const destination =
    subfolder && outputDir ? joinPath(outputDir, safeFolder(playlist.title)) : outputDir;

  const enqueue = async () => {
    if (!outputDir.trim()) {
      toast.error("Choose a folder to save to");
      return;
    }
    const chosen = entries.filter((e) => selected.has(e.id));
    if (chosen.length === 0) return;
    setQueueing(true);
    try {
      const jobs: NewJob[] = chosen.map((e) => ({
        url: e.url,
        title: e.title,
        thumbnail: e.thumbnail,
        channel: e.channel,
        duration: e.duration,
        outputDir: outputDir.trim(),
        options: overrides[e.id] ?? options,
        playlist: {
          id: playlist.id || null,
          title: playlist.title,
          index: e.index,
          total: entries.length,
        },
        force: e.alreadyDownloaded,
      }));
      await api.enqueue(jobs);
      toast.success(`Queued ${jobs.length} video${jobs.length === 1 ? "" : "s"}`, {
        description: playlist.title,
        action: { label: "View", onClick: () => setView("downloads") },
      });
      onQueued();
    } catch (e) {
      toast.error("Couldn't queue the playlist", { description: errorMessage(e) });
    } finally {
      setQueueing(false);
    }
  };

  return (
    <motion.div initial={{ opacity: 0, y: 8 }} animate={{ opacity: 1, y: 0 }} className="space-y-4">
      <div className="overflow-hidden rounded-xl border bg-card/80 backdrop-blur">
        <div className="flex gap-5 p-5">
          <Thumb src={playlist.thumbnail ?? entries[0]?.thumbnail} className="aspect-video w-56" />
          <div className="flex min-w-0 flex-1 flex-col">
            <Badge variant="secondary" className="w-fit">
              Playlist
            </Badge>
            <h2 className="mt-2 line-clamp-2 text-lg leading-snug font-semibold selectable">
              {playlist.title}
            </h2>
            <div className="mt-1.5 flex flex-wrap gap-x-4 gap-y-1 text-xs text-muted-foreground">
              {playlist.channel && (
                <span className="flex items-center gap-1.5">
                  <User className="size-3.5" />
                  {playlist.channel}
                </span>
              )}
              <span>{entries.length} videos</span>
              {entries.length !== available.length && (
                <span>{entries.length - available.length} unavailable</span>
              )}
              {downloadedCount > 0 && <span>{downloadedCount} downloaded before</span>}
            </div>
            <div className="mt-auto flex items-center gap-2 pt-3 text-xs text-muted-foreground">
              <FolderTree className="size-3.5 shrink-0" />
              <span className="truncate font-mono">{destination || "Choose a folder"}</span>
            </div>
          </div>
        </div>

        <div className="grid grid-cols-[minmax(0,14rem)_minmax(0,1fr)_auto] items-end gap-3 border-t p-5">
          <div className="space-y-1.5">
            <Label className="text-xs text-muted-foreground">Preset</Label>
            <div className="flex gap-2">
              <PresetPicker
                value={presetId}
                onChange={(p) => {
                  setPresetId(p.id);
                  setOptions(p.options);
                }}
              />
              {presetId === CUSTOM_PRESET && (
                <SavePresetButton options={options} onSaved={(p) => setPresetId(p.id)} />
              )}
            </div>
          </div>
          <div className="space-y-1.5">
            <Label className="text-xs text-muted-foreground">Save to</Label>
            <FolderField value={outputDir} onChange={setOutputDir} />
          </div>
          <Button
            variant="brand"
            size="lg"
            disabled={selected.size === 0 || queueing}
            onClick={() => void enqueue()}
            className="min-w-44"
          >
            {queueing ? <Loader2 className="animate-spin" /> : <Download />}
            Download {selected.size}
          </Button>
        </div>
      </div>

      <div className="rounded-xl border bg-card/70 backdrop-blur">
        <button
          onClick={() => setShowOptions((v) => !v)}
          className="flex w-full cursor-pointer items-center gap-3 px-5 py-3.5 text-left"
        >
          <SlidersHorizontal className="size-4 text-muted-foreground" />
          <span className="font-medium">Options for every video</span>
          <span className="text-sm text-muted-foreground">Format, quality, tracks and extras</span>
          <ChevronDown
            className={cn("ml-auto size-4 transition-transform", showOptions && "rotate-180")}
          />
        </button>
        <AnimatePresence initial={false}>
          {showOptions && (
            <motion.div
              initial={{ height: 0, opacity: 0 }}
              animate={{ height: "auto", opacity: 1 }}
              exit={{ height: 0, opacity: 0 }}
              className="overflow-hidden"
            >
              <div className="border-t p-5">
                <OptionsEditor
                  value={options}
                  onChange={(o) => {
                    setOptions(o);
                    setPresetId(CUSTOM_PRESET);
                  }}
                />
              </div>
            </motion.div>
          )}
        </AnimatePresence>
      </div>

      <div className="rounded-xl border bg-card/70 backdrop-blur">
        <div className="flex items-center gap-2 border-b px-4 py-3">
          <div className="relative max-w-xs flex-1">
            <Search className="absolute top-1/2 left-2.5 size-4 -translate-y-1/2 text-muted-foreground" />
            <Input
              value={filter}
              onChange={(e) => setFilter(e.target.value)}
              placeholder="Filter videos"
              className="h-8 pl-8"
            />
          </div>
          <div className="ml-auto flex items-center gap-1">
            <span className="mr-2 text-xs text-muted-foreground">
              {selected.size} of {available.length} selected
              {totalDuration > 0 && ` · ${formatDuration(totalDuration)}`}
            </span>
            <Button variant="ghost" size="sm" onClick={() => selectWhere(() => true)}>
              <ListChecks />
              All
            </Button>
            {downloadedCount > 0 && (
              <Button
                variant="ghost"
                size="sm"
                onClick={() => selectWhere((e) => !e.alreadyDownloaded)}
              >
                New only
              </Button>
            )}
            <Button variant="ghost" size="sm" onClick={() => setSelected(new Set())}>
              None
            </Button>
          </div>
        </div>
        <div className="divide-y divide-border/60">
          {visible.map((e, i) => {
            const on = selected.has(e.id);
            const custom = overrides[e.id] != null;
            return (
              <div
                key={`${e.id}-${e.index}`}
                onClick={(ev) => !e.unavailable && toggle(e, i, ev.shiftKey)}
                className={cn(
                  "group flex items-center gap-3 px-4 py-2 transition-colors",
                  e.unavailable ? "opacity-40" : "cursor-pointer hover:bg-accent/40",
                  on && "bg-primary/5",
                )}
              >
                <CheckMark checked={on} />
                <span className="w-8 shrink-0 text-right font-mono text-xs text-muted-foreground">
                  {e.index}
                </span>
                <Thumb
                  src={e.thumbnail}
                  duration={e.duration}
                  className="aspect-video w-24"
                  rounded="rounded-md"
                />
                <div className="min-w-0 flex-1">
                  <div className="truncate text-sm font-medium">{e.title}</div>
                  <div className="flex items-center gap-2 text-xs text-muted-foreground">
                    {e.channel && <span className="truncate">{e.channel}</span>}
                  </div>
                </div>
                <div className="flex shrink-0 items-center gap-1.5">
                  {e.unavailable && <Badge variant="destructive">Unavailable</Badge>}
                  {e.alreadyDownloaded && <Badge variant="warning">Downloaded</Badge>}
                  {custom && <Badge>Customized</Badge>}
                  {!e.unavailable && (
                    <Tooltip content="Pick exact streams for this video">
                      <Button
                        variant="ghost"
                        size="icon-sm"
                        className={cn(!custom && "opacity-0 group-hover:opacity-100")}
                        onClick={(ev) => {
                          ev.stopPropagation();
                          setCustomizing(e);
                        }}
                      >
                        <Wand2 />
                      </Button>
                    </Tooltip>
                  )}
                </div>
              </div>
            );
          })}
          {visible.length === 0 && (
            <div className="p-8 text-center text-sm text-muted-foreground">No videos match.</div>
          )}
        </div>
      </div>

      <CustomizeDialog
        entry={customizing}
        baseOptions={options}
        current={customizing ? overrides[customizing.id] : undefined}
        onClose={() => setCustomizing(null)}
        onSave={(id, o) => {
          setOverrides((prev) => {
            const next = { ...prev };
            if (o) next[id] = o;
            else delete next[id];
            return next;
          });
          if (o) setSelected((prev) => new Set(prev).add(id));
          setCustomizing(null);
        }}
      />
    </motion.div>
  );
}
