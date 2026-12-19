import * as React from "react";
import { toast } from "sonner";
import { Copy, Lock, Pencil, Plus, Star, Trash2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Badge } from "@/components/ui/badge";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/misc";
import { Tooltip } from "@/components/ui/tooltip";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { PageHeader } from "@/components/common";
import { OptionsEditor } from "@/features/options/OptionsEditor";
import { api, errorMessage } from "@/lib/ipc";
import { AUDIO_FORMAT_LABELS, defaultOptions, heightLabel } from "@/lib/options";
import type { DownloadOptions, Preset } from "@/lib/types";
import { useApp } from "@/store/app";
import { cn } from "@/lib/utils";

function describe(o: DownloadOptions): string[] {
  const chips: string[] = [];
  if (o.mode === "audioOnly") {
    chips.push(o.audioFormat === "best" ? "No re-encoding" : AUDIO_FORMAT_LABELS[o.audioFormat]);
  } else {
    chips.push(o.container.toUpperCase());
    chips.push(o.maxHeight ? `≤ ${heightLabel(o.maxHeight)}` : "Best quality");
    if (o.videoCodec !== "any")
      chips.push(o.videoCodec === "h264" ? "H.264" : o.videoCodec.toUpperCase());
    if (o.preferHdr) chips.push("HDR");
    if (o.mode === "videoOnly") chips.push("No audio");
  }
  if (o.mode !== "videoOnly") {
    chips.push(
      o.audio.kind === "all"
        ? o.mode === "audioOnly"
          ? "Original language"
          : "All audio tracks"
        : o.audio.kind === "languages"
          ? `Audio: ${o.audio.languages.join(", ") || "—"}`
          : "Original audio",
    );
  }
  if (o.mode !== "audioOnly") {
    chips.push(
      o.subtitles.kind === "all"
        ? "All subtitles"
        : o.subtitles.kind === "languages"
          ? `Subs: ${o.subtitles.languages.join(", ") || "—"}`
          : "No subtitles",
    );
  }
  if (o.embedThumbnail) chips.push("Cover art");
  return [...new Set(chips)];
}

interface Draft {
  id: string | null;
  name: string;
  description: string;
  options: DownloadOptions;
}

export function PresetsScreen() {
  const presets = useApp((s) => s.presets);
  const settings = useApp((s) => s.settings);
  const updateSettings = useApp((s) => s.updateSettings);
  const refreshPresets = useApp((s) => s.refreshPresets);
  const [draft, setDraft] = React.useState<Draft | null>(null);
  const [saving, setSaving] = React.useState(false);

  const save = async () => {
    if (!draft || !draft.name.trim()) return;
    setSaving(true);
    try {
      await api.savePreset(draft.id, draft.name.trim(), draft.description.trim(), draft.options);
      await refreshPresets();
      setDraft(null);
      toast.success("Preset saved");
    } catch (e) {
      toast.error("Couldn't save preset", { description: errorMessage(e) });
    } finally {
      setSaving(false);
    }
  };

  const remove = async (p: Preset) => {
    try {
      await api.deletePreset(p.id);
      await refreshPresets();
      if (settings?.defaultPreset === p.id) {
        await updateSettings({ defaultPreset: "builtin:everything" });
      }
    } catch (e) {
      toast.error("Couldn't delete preset", { description: errorMessage(e) });
    }
  };

  return (
    <div>
      <PageHeader
        title="Presets"
        description="Reusable download settings. The default preset is used whenever you paste a new link."
        actions={
          <Button
            variant="brand"
            onClick={() =>
              setDraft({ id: null, name: "", description: "", options: defaultOptions() })
            }
          >
            <Plus />
            New preset
          </Button>
        }
      />

      <div className="grid grid-cols-2 gap-3">
        {presets.map((p) => {
          const isDefault = settings?.defaultPreset === p.id;
          return (
            <div
              key={p.id}
              className={cn(
                "group flex flex-col rounded-xl border bg-card/80 p-4 backdrop-blur transition-colors",
                isDefault && "border-primary/40 ring-1 ring-primary/20",
              )}
            >
              <div className="flex items-start gap-2">
                <div className="min-w-0 flex-1">
                  <div className="flex items-center gap-2">
                    <span className="truncate font-semibold">{p.name}</span>
                    {p.builtin && (
                      <Tooltip content="Built in. Duplicate it to make changes.">
                        <Lock className="size-3.5 text-muted-foreground" />
                      </Tooltip>
                    )}
                    {isDefault && (
                      <Badge>
                        <Star className="fill-current" />
                        Default
                      </Badge>
                    )}
                  </div>
                  {p.description && (
                    <p className="mt-1 line-clamp-2 text-xs text-muted-foreground">
                      {p.description}
                    </p>
                  )}
                </div>
              </div>
              <div className="mt-3 flex flex-wrap gap-1">
                {describe(p.options).map((c) => (
                  <Badge key={c} variant="secondary" className="font-normal">
                    {c}
                  </Badge>
                ))}
              </div>
              <div className="mt-4 flex items-center gap-1 border-t pt-3">
                {!isDefault && (
                  <Button
                    variant="ghost"
                    size="sm"
                    onClick={() => void updateSettings({ defaultPreset: p.id })}
                  >
                    <Star />
                    Make default
                  </Button>
                )}
                <div className="ml-auto flex gap-0.5">
                  <Tooltip content="Duplicate">
                    <Button
                      variant="ghost"
                      size="icon-sm"
                      onClick={() =>
                        setDraft({
                          id: null,
                          name: `${p.name} (copy)`,
                          description: p.description,
                          options: p.options,
                        })
                      }
                    >
                      <Copy />
                    </Button>
                  </Tooltip>
                  {!p.builtin && (
                    <>
                      <Tooltip content="Edit">
                        <Button
                          variant="ghost"
                          size="icon-sm"
                          onClick={() =>
                            setDraft({
                              id: p.id,
                              name: p.name,
                              description: p.description,
                              options: p.options,
                            })
                          }
                        >
                          <Pencil />
                        </Button>
                      </Tooltip>
                      <Tooltip content="Delete">
                        <Button
                          variant="ghost"
                          size="icon-sm"
                          className="hover:text-destructive"
                          onClick={() => void remove(p)}
                        >
                          <Trash2 />
                        </Button>
                      </Tooltip>
                    </>
                  )}
                </div>
              </div>
            </div>
          );
        })}
      </div>

      <Dialog open={draft != null} onOpenChange={(o) => !o && setDraft(null)}>
        <DialogContent className="max-w-3xl">
          <DialogHeader>
            <DialogTitle>{draft?.id ? "Edit preset" : "New preset"}</DialogTitle>
            <DialogDescription>
              These options apply to any video. You can still fine-tune individual downloads.
            </DialogDescription>
          </DialogHeader>
          {draft && (
            <div className="space-y-5">
              <div className="grid grid-cols-2 gap-3">
                <div className="space-y-1.5">
                  <Label>Name</Label>
                  <Input
                    autoFocus
                    value={draft.name}
                    onChange={(e) => setDraft({ ...draft, name: e.target.value })}
                    placeholder="e.g. 1080p archive"
                  />
                </div>
                <div className="space-y-1.5">
                  <Label>Description</Label>
                  <Input
                    value={draft.description}
                    onChange={(e) => setDraft({ ...draft, description: e.target.value })}
                    placeholder="Optional"
                  />
                </div>
              </div>
              <div className="h-px bg-border" />
              <OptionsEditor
                value={draft.options}
                onChange={(options) => setDraft({ ...draft, options })}
              />
            </div>
          )}
          <DialogFooter>
            <Button variant="outline" onClick={() => setDraft(null)}>
              Cancel
            </Button>
            <Button
              variant="brand"
              disabled={!draft?.name.trim() || saving}
              onClick={() => void save()}
            >
              Save preset
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </div>
  );
}
