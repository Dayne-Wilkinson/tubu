import * as React from "react";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { Switch } from "@/components/ui/switch";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/misc";
import {
  AUDIO_FORMAT_LABELS,
  CODEC_LABELS,
  CONTAINER_LABELS,
  HEIGHTS,
  MODE_LABELS,
  heightLabel,
} from "@/lib/options";
import type { DownloadOptions, TrackSelectionKind } from "@/lib/types";
import { cn } from "@/lib/utils";

export function SelectField<T extends string>({
  label,
  value,
  onChange,
  options,
  className,
  disabled,
}: {
  label: string;
  value: T;
  onChange: (v: T) => void;
  options: { value: T; label: string }[];
  className?: string;
  disabled?: boolean;
}) {
  return (
    <div className={cn("flex flex-col gap-1.5", className)}>
      <Label className="text-xs text-muted-foreground">{label}</Label>
      <Select value={value} onValueChange={(v) => onChange(v as T)} disabled={disabled}>
        <SelectTrigger>
          <SelectValue />
        </SelectTrigger>
        <SelectContent>
          {options.map((o) => (
            <SelectItem key={o.value} value={o.value}>
              {o.label}
            </SelectItem>
          ))}
        </SelectContent>
      </Select>
    </div>
  );
}

function SwitchRow({
  label,
  hint,
  checked,
  onChange,
  disabled,
}: {
  label: string;
  hint?: string;
  checked: boolean;
  onChange: (v: boolean) => void;
  disabled?: boolean;
}) {
  const id = React.useId();
  return (
    <div className={cn("flex items-center justify-between gap-3 py-1.5", disabled && "opacity-50")}>
      <label htmlFor={id} className="min-w-0 cursor-pointer">
        <div className="text-sm">{label}</div>
        {hint && <div className="text-xs text-muted-foreground">{hint}</div>}
      </label>
      <Switch id={id} checked={checked} onCheckedChange={onChange} disabled={disabled} />
    </div>
  );
}

function LanguagesInput({
  value,
  onChange,
  placeholder,
}: {
  value: string[];
  onChange: (langs: string[]) => void;
  placeholder: string;
}) {
  const [text, setText] = React.useState(value.join(", "));
  React.useEffect(() => setText(value.join(", ")), [value]);
  return (
    <Input
      value={text}
      placeholder={placeholder}
      spellCheck={false}
      onChange={(e) => setText(e.target.value)}
      onBlur={() =>
        onChange(
          text
            .split(/[,\s]+/)
            .map((s) => s.trim())
            .filter(Boolean),
        )
      }
      className="mt-2 h-8 font-mono text-xs"
    />
  );
}

const QUALITY_OPTIONS = [
  { value: "best", label: "Best available" },
  ...HEIGHTS.map((h) => ({ value: String(h), label: `Up to ${heightLabel(h)}` })),
];

export function OptionsEditor({
  value,
  onChange,
  showTrackRules = true,
}: {
  value: DownloadOptions;
  onChange: (next: DownloadOptions) => void;
  /** Hide the generic audio/subtitle rules when a specific video's tracks are picked explicitly. */
  showTrackRules?: boolean;
}) {
  const set = <K extends keyof DownloadOptions>(key: K, v: DownloadOptions[K]) =>
    onChange({ ...value, [key]: v });
  const audioOnly = value.mode === "audioOnly";
  const videoOnly = value.mode === "videoOnly";

  return (
    <div className="grid gap-6 md:grid-cols-2">
      <div className="space-y-4">
        <h3 className="text-xs font-semibold tracking-wider text-muted-foreground uppercase">
          Format
        </h3>
        <div className="grid grid-cols-2 gap-3">
          <SelectField
            label="Download"
            value={value.mode}
            onChange={(v) => set("mode", v)}
            options={Object.entries(MODE_LABELS).map(([v, l]) => ({
              value: v as DownloadOptions["mode"],
              label: l,
            }))}
          />
          {audioOnly ? (
            <SelectField
              label="Audio format"
              value={value.audioFormat}
              onChange={(v) => set("audioFormat", v)}
              options={Object.entries(AUDIO_FORMAT_LABELS).map(([v, l]) => ({
                value: v as DownloadOptions["audioFormat"],
                label: l,
              }))}
            />
          ) : (
            <SelectField
              label="Container"
              value={value.container}
              onChange={(v) => set("container", v)}
              options={Object.entries(CONTAINER_LABELS).map(([v, l]) => ({
                value: v as DownloadOptions["container"],
                label: l,
              }))}
            />
          )}
          {!audioOnly && (
            <>
              <SelectField
                label="Max quality"
                value={value.maxHeight ? String(value.maxHeight) : "best"}
                onChange={(v) => set("maxHeight", v === "best" ? null : Number(v))}
                options={QUALITY_OPTIONS}
              />
              <SelectField
                label="Video codec"
                value={value.videoCodec}
                onChange={(v) => set("videoCodec", v)}
                options={Object.entries(CODEC_LABELS).map(([v, l]) => ({
                  value: v as DownloadOptions["videoCodec"],
                  label: l,
                }))}
              />
            </>
          )}
        </div>
        {!audioOnly && (
          <SwitchRow
            label="Prefer HDR"
            hint="Pick HDR streams when the video has them"
            checked={value.preferHdr}
            onChange={(v) => set("preferHdr", v)}
          />
        )}

        {showTrackRules && (
          <>
            <h3 className="pt-2 text-xs font-semibold tracking-wider text-muted-foreground uppercase">
              Tracks
            </h3>
            {!videoOnly && (
              <div>
                <SelectField
                  label="Audio tracks"
                  value={value.audio.kind === "none" ? "all" : value.audio.kind}
                  onChange={(kind: TrackSelectionKind) => set("audio", { ...value.audio, kind })}
                  options={[
                    { value: "all", label: audioOnly ? "Original language" : "All audio tracks" },
                    { value: "original", label: "Original language only" },
                    { value: "languages", label: "Specific languages…" },
                  ]}
                />
                {value.audio.kind === "languages" && (
                  <LanguagesInput
                    value={value.audio.languages}
                    placeholder="e.g. en, ja"
                    onChange={(languages) => set("audio", { ...value.audio, languages })}
                  />
                )}
              </div>
            )}
            {!audioOnly && (
              <div className="grid grid-cols-2 gap-3">
                <div className="col-span-2">
                  <SelectField
                    label="Subtitles"
                    value={value.subtitles.kind === "original" ? "none" : value.subtitles.kind}
                    onChange={(kind: TrackSelectionKind) =>
                      set("subtitles", { ...value.subtitles, kind })
                    }
                    options={[
                      { value: "all", label: "All subtitles" },
                      { value: "languages", label: "Specific languages…" },
                      { value: "none", label: "No subtitles" },
                    ]}
                  />
                  {value.subtitles.kind === "languages" && (
                    <LanguagesInput
                      value={value.subtitles.languages}
                      placeholder="e.g. en, es"
                      onChange={(languages) => set("subtitles", { ...value.subtitles, languages })}
                    />
                  )}
                </div>
                <SelectField
                  label="Auto-generated captions"
                  value={value.autoSubs}
                  onChange={(v) => set("autoSubs", v)}
                  options={[
                    { value: "original", label: "Original language" },
                    { value: "none", label: "Don't include" },
                  ]}
                />
                <SelectField
                  label="Subtitle files"
                  value={value.subtitleMode}
                  onChange={(v) => set("subtitleMode", v)}
                  options={[
                    { value: "embed", label: "Embed in video" },
                    { value: "separate", label: "Separate files" },
                    { value: "both", label: "Embed + files" },
                  ]}
                />
              </div>
            )}
          </>
        )}
        {!showTrackRules && !audioOnly && (
          <SelectField
            label="Subtitle files"
            value={value.subtitleMode}
            onChange={(v) => set("subtitleMode", v)}
            options={[
              { value: "embed", label: "Embed in video" },
              { value: "separate", label: "Separate files" },
              { value: "both", label: "Embed + files" },
            ]}
          />
        )}
      </div>

      <div className="space-y-1">
        <h3 className="mb-3 text-xs font-semibold tracking-wider text-muted-foreground uppercase">
          Extras
        </h3>
        <SwitchRow
          label="Embed thumbnail"
          hint="Cover art inside the file"
          checked={value.embedThumbnail}
          onChange={(v) => set("embedThumbnail", v)}
        />
        <SwitchRow
          label="Embed chapters"
          checked={value.embedChapters}
          onChange={(v) => set("embedChapters", v)}
          disabled={audioOnly && value.audioFormat === "mp3"}
        />
        <SwitchRow
          label="Embed metadata"
          hint="Title, channel, date, description"
          checked={value.embedMetadata}
          onChange={(v) => set("embedMetadata", v)}
        />
        <div className="my-2 h-px bg-border" />
        <SwitchRow
          label="Save thumbnail file"
          checked={value.writeThumbnail}
          onChange={(v) => set("writeThumbnail", v)}
        />
        <SwitchRow
          label="Save description file"
          checked={value.writeDescription}
          onChange={(v) => set("writeDescription", v)}
        />
        <SwitchRow
          label="Save info JSON"
          hint="Full yt-dlp metadata"
          checked={value.writeInfoJson}
          onChange={(v) => set("writeInfoJson", v)}
        />
        <SwitchRow
          label="Use upload date as file date"
          checked={value.keepUploadMtime}
          onChange={(v) => set("keepUploadMtime", v)}
        />
      </div>
    </div>
  );
}
