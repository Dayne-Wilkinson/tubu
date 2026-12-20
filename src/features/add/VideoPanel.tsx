import * as React from "react";
import { AnimatePresence, motion } from "motion/react";
import { toast } from "sonner";
import {
  AlertTriangle,
  Calendar,
  Captions,
  ChevronDown,
  Download,
  Eye,
  Film,
  HardDrive,
  ListVideo,
  Loader2,
  Music,
  RotateCcw,
  SlidersHorizontal,
  Sparkles,
  User,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import { Badge } from "@/components/ui/badge";
import { Label } from "@/components/ui/misc";
import { FolderField, Thumb } from "@/components/common";
import { OptionsEditor } from "@/features/options/OptionsEditor";
import { CUSTOM_PRESET, PresetPicker, SavePresetButton } from "@/features/options/PresetPicker";
import { TrackEditor } from "./TrackEditor";
import { api, errorMessage } from "@/lib/ipc";
import { formatBytes, formatCount, formatDuration, formatUploadDate } from "@/lib/format";
import { automaticCaptionLabel, genericOptions, hasOverrides, languageName, trackLanguage } from "@/lib/options";
import type { DownloadOptions, Plan, VideoInfo } from "@/lib/types";
import { useApp } from "@/store/app";
import { cn } from "@/lib/utils";

/** Re-plans on the backend whenever options change (debounced). */
export function usePlan(
  url: string,
  options: DownloadOptions,
  initial: Plan | null,
  initialError: string | null,
) {
  const [plan, setPlan] = React.useState(initial);
  const [error, setError] = React.useState(initialError);
  const [planning, setPlanning] = React.useState(false);
  const first = React.useRef(true);

  React.useEffect(() => {
    if (first.current) {
      first.current = false;
      return;
    }
    let cancelled = false;
    setPlanning(true);
    const t = setTimeout(async () => {
      try {
        const p = await api.planVideo(url, options);
        if (!cancelled) {
          setPlan(p);
          setError(null);
        }
      } catch (e) {
        if (!cancelled) setError(errorMessage(e));
      } finally {
        if (!cancelled) setPlanning(false);
      }
    }, 150);
    return () => {
      cancelled = true;
      clearTimeout(t);
    };
  }, [url, options]);

  return { plan, error, planning };
}

function StreamLine({
  icon: Icon,
  children,
  meta,
}: {
  icon: React.ComponentType<{ className?: string }>;
  children: React.ReactNode;
  meta?: React.ReactNode;
}) {
  return (
    <div className="flex items-center gap-3 py-1.5 text-sm">
      <Icon className="size-4 shrink-0 text-muted-foreground" />
      <span className="min-w-0 flex-1 truncate">{children}</span>
      {meta && <span className="shrink-0 font-mono text-xs text-muted-foreground">{meta}</span>}
    </div>
  );
}

export function PlanSummary({ plan, video }: { plan: Plan; video: VideoInfo }) {
  const subs = [...plan.subtitleLangs, ...plan.autoSubtitleLangs];
  const autoSet = new Set(plan.autoSubtitleLangs);
  return (
    <div className="divide-y divide-border/60">
      {plan.video && (
        <StreamLine
          icon={Film}
          meta={plan.video.filesize ? formatBytes(plan.video.filesize) : undefined}
        >
          <span className="font-medium">{plan.video.label}</span>{" "}
          <span className="text-muted-foreground">
            {plan.video.codec}
            {plan.video.hdr ? " · HDR" : ""}
            {plan.video.hasAudio ? " · includes audio" : ""}
          </span>
        </StreamLine>
      )}
      {plan.audio.map((a) => {
        const track = video.audioTracks.find((t) => t.key === a.trackKey);
        return (
          <StreamLine
            key={a.id}
            icon={Music}
            meta={a.filesize ? formatBytes(a.filesize) : undefined}
          >
            <span className="font-medium">{trackLanguage(a.language, video)}</span>{" "}
            <span className="text-muted-foreground">
              {a.codec.toUpperCase()}
              {a.abr ? ` · ${Math.round(a.abr)} kbps` : ""}
              {track?.isOriginal ? " · original" : ""}
              {track?.isDescriptive ? " · audio description" : ""}
            </span>
          </StreamLine>
        );
      })}
      {subs.length > 0 && (
        <StreamLine icon={Captions}>
          <span className="flex flex-wrap gap-1">
            {subs.slice(0, 12).map((l) => {
              const autoTrack = video.autoCaptions.find((s) => s.lang === l);
              const kind = autoTrack ? automaticCaptionLabel(autoTrack) : autoSet.has(l) ? "auto" : null;
              return (
                <Badge key={l} variant="secondary" className="font-normal">
                  {languageName(l)}
                  {kind ? ` (${kind})` : ""}
                </Badge>
              );
            })}
            {subs.length > 12 && <Badge variant="outline">+{subs.length - 12} more</Badge>}
          </span>
        </StreamLine>
      )}
    </div>
  );
}

export function VideoPanel({
  video,
  initialPlan,
  initialPlanError,
  initialOptions,
  initialPresetId,
  alreadyDownloaded,
  onQueued,
}: {
  video: VideoInfo;
  initialPlan: Plan | null;
  initialPlanError: string | null;
  initialOptions: DownloadOptions;
  initialPresetId: string;
  alreadyDownloaded: boolean;
  onQueued: () => void;
}) {
  const settings = useApp((s) => s.settings);
  const setView = useApp((s) => s.setView);
  const [presetId, setPresetId] = React.useState(initialPresetId);
  const [options, setOptions] = React.useState(initialOptions);
  const [outputDir, setOutputDir] = React.useState(settings?.downloadDir ?? "");
  const [advanced, setAdvanced] = React.useState(false);
  const [queueing, setQueueing] = React.useState(false);
  const { plan, error, planning } = usePlan(video.url, options, initialPlan, initialPlanError);

  const change = (next: DownloadOptions) => {
    setOptions(next);
    setPresetId(CUSTOM_PRESET);
  };

  const enqueue = async () => {
    if (!outputDir.trim()) {
      toast.error("Choose a folder to save to");
      return;
    }
    setQueueing(true);
    try {
      await api.enqueue([
        {
          url: video.url,
          title: video.title,
          thumbnail: video.thumbnail,
          channel: video.channel,
          duration: video.duration,
          outputDir: outputDir.trim(),
          options,
          force: alreadyDownloaded,
        },
      ]);
      toast.success("Added to downloads", {
        description: video.title,
        action: { label: "View", onClick: () => setView("downloads") },
      });
      onQueued();
    } catch (e) {
      toast.error("Couldn't queue the download", { description: errorMessage(e) });
    } finally {
      setQueueing(false);
    }
  };

  const meta = [
    video.channel && { icon: User, text: video.channel },
    video.uploadDate && { icon: Calendar, text: formatUploadDate(video.uploadDate) },
    video.viewCount != null && { icon: Eye, text: `${formatCount(video.viewCount)} views` },
    video.chapterCount > 0 && { icon: ListVideo, text: `${video.chapterCount} chapters` },
  ].filter(Boolean) as { icon: React.ComponentType<{ className?: string }>; text: string }[];

  return (
    <motion.div initial={{ opacity: 0, y: 8 }} animate={{ opacity: 1, y: 0 }} className="space-y-4">
      <div className="overflow-hidden rounded-xl border bg-card/80 backdrop-blur">
        <div className="flex gap-5 p-5">
          <Thumb src={video.thumbnail} duration={video.duration} className="aspect-video w-72" />
          <div className="flex min-w-0 flex-1 flex-col">
            <h2 className="line-clamp-2 text-lg leading-snug font-semibold selectable">
              {video.title}
            </h2>
            <div className="mt-2 flex flex-wrap gap-x-4 gap-y-1 text-xs text-muted-foreground">
              {meta.map(({ icon: Icon, text }) => (
                <span key={text} className="flex items-center gap-1.5">
                  <Icon className="size-3.5" />
                  {text}
                </span>
              ))}
              {video.duration ? (
                <span className="flex items-center gap-1.5">{formatDuration(video.duration)}</span>
              ) : null}
            </div>
            <div className="mt-3 flex flex-wrap gap-1.5">
              <Badge variant="secondary">{video.videoFormats.length} video streams</Badge>
              <Badge variant="secondary">
                {video.audioTracks.length} audio track{video.audioTracks.length === 1 ? "" : "s"}
              </Badge>
              <Badge variant="secondary">
                {video.subtitles.length} subtitles
                {video.autoCaptions.length ? ` + ${video.autoCaptions.length} auto` : ""}
              </Badge>
              {video.liveStatus === "is_live" && <Badge variant="destructive">Live</Badge>}
              {alreadyDownloaded && <Badge variant="warning">Downloaded before</Badge>}
            </div>

            <div className="mt-auto pt-4">
              <div className="flex items-center gap-2 text-xs font-medium tracking-wide text-muted-foreground uppercase">
                <Sparkles className="size-3.5 text-primary" />
                {presetId === CUSTOM_PRESET ? "Your selection" : "Recommended"}
                {planning && <Loader2 className="size-3 animate-spin" />}
              </div>
              {plan ? (
                <div className="mt-1 flex items-baseline gap-3">
                  <span className="text-xl font-semibold tracking-tight">{plan.summary}</span>
                  {plan.estimatedSize ? (
                    <span className="flex items-center gap-1 text-sm text-muted-foreground">
                      <HardDrive className="size-3.5" />~{formatBytes(plan.estimatedSize)}
                    </span>
                  ) : null}
                </div>
              ) : (
                <div className="mt-1 text-sm text-destructive">{error ?? "No plan"}</div>
              )}
            </div>
          </div>
        </div>

        {plan && (
          <div className="border-t bg-background/30 px-5 py-3">
            <PlanSummary plan={plan} video={video} />
            {plan.warnings.length > 0 && (
              <div className="mt-2 space-y-1">
                {plan.warnings.map((w) => (
                  <div key={w} className="flex items-start gap-2 text-xs text-warning">
                    <AlertTriangle className="mt-px size-3.5 shrink-0" />
                    {w}
                  </div>
                ))}
              </div>
            )}
          </div>
        )}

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
            disabled={!plan || queueing}
            onClick={() => void enqueue()}
            className="min-w-40"
          >
            {queueing ? <Loader2 className="animate-spin" /> : <Download />}
            {alreadyDownloaded ? "Download again" : "Download"}
          </Button>
        </div>
      </div>

      <div className="rounded-xl border bg-card/70 backdrop-blur">
        <button
          onClick={() => setAdvanced((v) => !v)}
          className="flex w-full cursor-pointer items-center gap-3 px-5 py-3.5 text-left"
        >
          <SlidersHorizontal className="size-4 text-muted-foreground" />
          <span className="font-medium">Customize</span>
          <span className="text-sm text-muted-foreground">
            Pick exact streams, audio tracks, subtitles, format and extras
          </span>
          {hasOverrides(options) && <Badge className="ml-1">Custom tracks</Badge>}
          <ChevronDown
            className={cn("ml-auto size-4 transition-transform", advanced && "rotate-180")}
          />
        </button>
        <AnimatePresence initial={false}>
          {advanced && (
            <motion.div
              initial={{ height: 0, opacity: 0 }}
              animate={{ height: "auto", opacity: 1 }}
              exit={{ height: 0, opacity: 0 }}
              className="overflow-hidden"
            >
              <div className="space-y-6 border-t p-5">
                <div>
                  <div className="mb-3 flex items-center justify-between">
                    <h3 className="text-sm font-semibold">Streams in this video</h3>
                    {hasOverrides(options) && (
                      <Button
                        variant="ghost"
                        size="sm"
                        onClick={() => change(genericOptions(options))}
                      >
                        <RotateCcw />
                        Back to automatic
                      </Button>
                    )}
                  </div>
                  <TrackEditor
                    video={video}
                    plan={plan}
                    options={options}
                    onChange={change}
                    showTranslatedDefault={settings?.showAutoTranslated}
                  />
                </div>
                <div className="h-px bg-border" />
                <OptionsEditor
                  value={options}
                  onChange={change}
                  showTrackRules={!hasOverrides(options)}
                />
              </div>
            </motion.div>
          )}
        </AnimatePresence>
      </div>
    </motion.div>
  );
}
