import * as React from "react";
import { Captions, Check, Film, Music } from "lucide-react";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { formatBytes } from "@/lib/format";
import { automaticCaptionLabel, languageName, trackLanguage } from "@/lib/options";
import type { AudioFormat, DownloadOptions, Plan, SubtitleTrack, VideoInfo } from "@/lib/types";
import { cn } from "@/lib/utils";

function sizeText(size: number | null, approx: boolean) {
  if (!size) return "—";
  return `${approx ? "~" : ""}${formatBytes(size)}`;
}

function audioLabel(a: AudioFormat) {
  const parts = [a.codec.toUpperCase()];
  if (a.abr) parts.push(`${Math.round(a.abr)} kbps`);
  if (a.channels && a.channels > 2) parts.push(`${a.channels}ch`);
  if (a.drc) parts.push("DRC");
  parts.push(sizeText(a.filesize, a.filesizeApprox));
  return parts.join(" · ");
}

export function CheckMark({ checked }: { checked: boolean }) {
  return (
    <span
      className={cn(
        "flex size-4 shrink-0 items-center justify-center rounded-[4px] border shadow-xs transition-colors",
        checked ? "border-primary bg-primary text-primary-foreground" : "border-input",
      )}
    >
      {checked && <Check className="size-3" strokeWidth={3} />}
    </span>
  );
}

function Radio({ checked }: { checked: boolean }) {
  return (
    <span
      className={cn(
        "flex size-4 shrink-0 items-center justify-center rounded-full border",
        checked ? "border-primary" : "border-input",
      )}
    >
      {checked && <span className="size-2 rounded-full bg-primary" />}
    </span>
  );
}

function QualityTab({
  video,
  plan,
  options,
  onChange,
}: {
  video: VideoInfo;
  plan: Plan | null;
  options: DownloadOptions;
  onChange: (o: DownloadOptions) => void;
}) {
  const selected = options.videoFormatId;
  const [showHls, setShowHls] = React.useState(false);
  const isHls = (f: VideoInfo["videoFormats"][number]) => f.protocol.includes("m3u8");
  const hasDirect = new Set(video.videoFormats.filter((f) => !isHls(f)).map((f) => f.height));
  const redundant = video.videoFormats.filter(
    (f) => isHls(f) && hasDirect.has(f.height) && f.id !== selected,
  );
  const formats = showHls
    ? video.videoFormats
    : video.videoFormats.filter((f) => !redundant.includes(f));
  const row = (id: string | null, content: React.ReactNode) => (
    <button
      key={id ?? "auto"}
      onClick={() => onChange({ ...options, videoFormatId: id })}
      className={cn(
        "grid w-full cursor-pointer grid-cols-[1.25rem_minmax(0,1.6fr)_0.8fr_0.8fr_0.8fr_0.6fr] items-center gap-3 rounded-md px-3 py-2 text-left text-sm transition-colors",
        selected === id ? "bg-primary/10" : "hover:bg-accent/50",
      )}
    >
      <Radio checked={selected === id} />
      {content}
    </button>
  );

  return (
    <div className="space-y-0.5">
      <div className="grid grid-cols-[1.25rem_minmax(0,1.6fr)_0.8fr_0.8fr_0.8fr_0.6fr] gap-3 px-3 pb-1 text-[11px] font-medium tracking-wide text-muted-foreground uppercase">
        <span />
        <span>Quality</span>
        <span>Codec</span>
        <span>Bitrate</span>
        <span>Size</span>
        <span>Type</span>
      </div>
      {row(
        null,
        <>
          <span className="font-medium">
            Automatic <span className="text-muted-foreground">(recommended)</span>
          </span>
          <span className="col-span-4 truncate text-muted-foreground">
            {plan?.video
              ? `${plan.video.label} ${plan.video.codec}`
              : "Best match for your options"}
          </span>
        </>,
      )}
      {formats.map((f) =>
        row(
          f.id,
          <>
            <span className="flex items-center gap-2 truncate">
              <span className="font-medium">{f.label}</span>
              {f.hdr && <Badge variant="warning">HDR</Badge>}
              {f.hasAudio && <Badge variant="secondary">+audio</Badge>}
            </span>
            <span className="text-muted-foreground">{f.codec}</span>
            <span className="font-mono text-xs text-muted-foreground">
              {f.tbr ? `${(f.tbr / 1000).toFixed(1)} Mb/s` : "—"}
            </span>
            <span className="font-mono text-xs text-muted-foreground">
              {sizeText(f.filesize, f.filesizeApprox)}
            </span>
            <span className="text-xs text-muted-foreground">
              {isHls(f) ? "HLS" : f.ext.toUpperCase()}
            </span>
          </>,
        ),
      )}
      {redundant.length > 0 && (
        <Button variant="ghost" size="sm" className="mt-1" onClick={() => setShowHls((v) => !v)}>
          {showHls ? "Hide" : "Show"} {redundant.length} streaming (HLS) duplicates
        </Button>
      )}
    </div>
  );
}

function AudioTab({
  video,
  plan,
  options,
  onChange,
}: {
  video: VideoInfo;
  plan: Plan | null;
  options: DownloadOptions;
  onChange: (o: DownloadOptions) => void;
}) {
  const single = options.mode === "audioOnly";
  const chosen = options.audioFormatIds ?? plan?.audio.map((a) => a.id) ?? [];
  const byTrack = React.useMemo(() => {
    const map = new Map<string, AudioFormat[]>();
    for (const f of video.audioFormats) {
      const list = map.get(f.trackKey) ?? [];
      list.push(f);
      map.set(f.trackKey, list);
    }
    return map;
  }, [video.audioFormats]);

  const formatFor = (key: string) => {
    const formats = byTrack.get(key) ?? [];
    return formats.find((f) => chosen.includes(f.id)) ?? formats.find((f) => !f.drc) ?? formats[0];
  };

  const setTrack = (key: string, on: boolean, formatId?: string) => {
    const formats = byTrack.get(key) ?? [];
    const without = chosen.filter((id) => !formats.some((f) => f.id === id));
    const pick = formatId ?? formatFor(key)?.id;
    let next = on && pick ? [...without, pick] : without;
    if (single) next = on && pick ? [pick] : [];
    onChange({ ...options, audioFormatIds: next });
  };

  if (video.audioTracks.length === 0) {
    return (
      <p className="p-3 text-sm text-muted-foreground">This video has no separate audio streams.</p>
    );
  }

  return (
    <div className="space-y-1.5">
      {video.audioTracks.map((t) => {
        const formats = byTrack.get(t.key) ?? [];
        const current = formatFor(t.key);
        const on = formats.some((f) => chosen.includes(f.id));
        return (
          <div
            key={t.key}
            className={cn(
              "flex items-center gap-3 rounded-lg border px-3 py-2.5 transition-colors",
              on ? "border-primary/40 bg-primary/5" : "bg-background/30",
            )}
          >
            <button className="cursor-pointer" onClick={() => setTrack(t.key, !on)}>
              {single ? <Radio checked={on} /> : <CheckMark checked={on} />}
            </button>
            <div className="min-w-0 flex-1">
              <div className="flex flex-wrap items-center gap-1.5 text-sm font-medium">
                {trackLanguage(t.language, video)}
                {t.isOriginal && <Badge>Original</Badge>}
                {t.isDescriptive && <Badge variant="secondary">Audio description</Badge>}
                {t.isAutoDub && <Badge variant="outline">Auto-dubbed</Badge>}
              </div>
              {t.note && <div className="truncate text-xs text-muted-foreground">{t.note}</div>}
            </div>
            {formats.length > 0 && current && (
              <Select value={current.id} onValueChange={(id) => setTrack(t.key, true, id)}>
                <SelectTrigger className="h-8 w-64 text-xs">
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  {formats.map((f) => (
                    <SelectItem key={f.id} value={f.id} className="text-xs">
                      {audioLabel(f)}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            )}
          </div>
        );
      })}
    </div>
  );
}

function SubChip({
  track,
  on,
  onToggle,
}: {
  track: SubtitleTrack;
  on: boolean;
  onToggle: () => void;
}) {
  return (
    <button
      onClick={onToggle}
      className={cn(
        "flex cursor-pointer items-center gap-2 rounded-md border px-2.5 py-1.5 text-left text-sm transition-colors",
        on ? "border-primary/40 bg-primary/10" : "hover:bg-accent/50",
      )}
    >
      <CheckMark checked={on} />
      <span className="truncate">{track.name || languageName(track.lang)}</span>
      {automaticCaptionLabel(track) === "machine translation" && (
        <span className="text-[10px] text-muted-foreground">Machine translation</span>
      )}
      <span className="font-mono text-[10px] text-muted-foreground">{track.lang}</span>
    </button>
  );
}

function SubtitlesTab({
  video,
  plan,
  options,
  onChange,
  showTranslatedDefault,
}: {
  video: VideoInfo;
  plan: Plan | null;
  options: DownloadOptions;
  onChange: (o: DownloadOptions) => void;
  showTranslatedDefault: boolean;
}) {
  const [showTranslated, setShowTranslated] = React.useState(showTranslatedDefault);
  const manual = options.subtitleLangs ?? plan?.subtitleLangs ?? [];
  const auto = options.autoSubtitleLangs ?? plan?.autoSubtitleLangs ?? [];
  const origAuto = video.autoCaptions.filter((s) => s.isOriginal || auto.includes(s.lang));
  const translated = video.autoCaptions.filter((s) => !origAuto.includes(s));

  const toggle = (list: string[], lang: string) =>
    list.includes(lang) ? list.filter((l) => l !== lang) : [...list, lang];

  return (
    <div className="space-y-5">
      <div>
        <div className="mb-2 flex items-center justify-between">
          <h4 className="text-sm font-medium">
            Subtitles <span className="text-muted-foreground">({video.subtitles.length})</span>
          </h4>
          {video.subtitles.length > 0 && (
            <div className="flex gap-1">
              <Button
                variant="ghost"
                size="sm"
                onClick={() =>
                  onChange({ ...options, subtitleLangs: video.subtitles.map((s) => s.lang) })
                }
              >
                All
              </Button>
              <Button
                variant="ghost"
                size="sm"
                onClick={() => onChange({ ...options, subtitleLangs: [] })}
              >
                None
              </Button>
            </div>
          )}
        </div>
        {video.subtitles.length === 0 ? (
          <p className="text-sm text-muted-foreground">No uploaded subtitles.</p>
        ) : (
          <div className="grid grid-cols-2 gap-1.5 lg:grid-cols-3">
            {video.subtitles.map((s) => (
              <SubChip
                key={s.lang}
                track={s}
                on={manual.includes(s.lang)}
                onToggle={() => onChange({ ...options, subtitleLangs: toggle(manual, s.lang) })}
              />
            ))}
          </div>
        )}
      </div>

      <div>
        <div className="mb-2 flex items-center justify-between">
          <h4 className="text-sm font-medium">Auto-generated captions</h4>
          {translated.length > 0 && (
            <Button variant="ghost" size="sm" onClick={() => setShowTranslated((v) => !v)}>
              {showTranslated ? "Hide" : "Show"} {translated.length} auto-translated
            </Button>
          )}
        </div>
        {video.autoCaptions.length === 0 ? (
          <p className="text-sm text-muted-foreground">No automatic captions.</p>
        ) : (
          <div className="grid grid-cols-2 gap-1.5 lg:grid-cols-3">
            {[...origAuto, ...(showTranslated ? translated : [])].map((s) => (
              <SubChip
                key={s.lang}
                track={s}
                on={auto.includes(s.lang)}
                onToggle={() => onChange({ ...options, autoSubtitleLangs: toggle(auto, s.lang) })}
              />
            ))}
          </div>
        )}
      </div>
    </div>
  );
}

export function TrackEditor({
  video,
  plan,
  options,
  onChange,
  showTranslatedDefault = false,
}: {
  video: VideoInfo;
  plan: Plan | null;
  options: DownloadOptions;
  onChange: (o: DownloadOptions) => void;
  showTranslatedDefault?: boolean;
}) {
  const audioOnly = options.mode === "audioOnly";
  const videoOnly = options.mode === "videoOnly";
  const [tab, setTab] = React.useState(audioOnly ? "audio" : "quality");
  React.useEffect(() => {
    if (audioOnly && (tab === "quality" || tab === "subtitles")) setTab("audio");
    if (videoOnly && tab === "audio") setTab("quality");
  }, [audioOnly, videoOnly, tab]);

  const subCount = video.subtitles.length + video.autoCaptions.length;

  return (
    <Tabs value={tab} onValueChange={setTab}>
      <TabsList>
        {!audioOnly && (
          <TabsTrigger value="quality">
            <Film className="size-3.5" />
            Quality
            <span className="text-muted-foreground">{video.videoFormats.length}</span>
          </TabsTrigger>
        )}
        {!videoOnly && (
          <TabsTrigger value="audio">
            <Music className="size-3.5" />
            Audio
            <span className="text-muted-foreground">{video.audioTracks.length}</span>
          </TabsTrigger>
        )}
        {!audioOnly && (
          <TabsTrigger value="subtitles">
            <Captions className="size-3.5" />
            Subtitles
            <span className="text-muted-foreground">{subCount}</span>
          </TabsTrigger>
        )}
      </TabsList>
      <div className="mt-3 max-h-96 overflow-y-auto pr-1 scrollbar-thin">
        <TabsContent value="quality">
          <QualityTab video={video} plan={plan} options={options} onChange={onChange} />
        </TabsContent>
        <TabsContent value="audio">
          <AudioTab video={video} plan={plan} options={options} onChange={onChange} />
        </TabsContent>
        <TabsContent value="subtitles">
          <SubtitlesTab
            video={video}
            plan={plan}
            options={options}
            onChange={onChange}
            showTranslatedDefault={showTranslatedDefault}
          />
        </TabsContent>
      </div>
    </Tabs>
  );
}
