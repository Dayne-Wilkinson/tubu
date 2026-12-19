import * as React from "react";
import { toast } from "sonner";
import { BookmarkPlus } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/misc";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Tooltip } from "@/components/ui/tooltip";
import { api, errorMessage } from "@/lib/ipc";
import { genericOptions } from "@/lib/options";
import type { DownloadOptions, Preset } from "@/lib/types";
import { useApp } from "@/store/app";

export const CUSTOM_PRESET = "custom";

export function usePresetOptions(): (id: string) => DownloadOptions | null {
  const presets = useApp((s) => s.presets);
  return React.useCallback(
    (id: string) => presets.find((p) => p.id === id)?.options ?? null,
    [presets],
  );
}

export function PresetPicker({
  value,
  onChange,
  className,
}: {
  value: string;
  onChange: (preset: Preset) => void;
  className?: string;
}) {
  const presets = useApp((s) => s.presets);
  return (
    <Select
      value={value}
      onValueChange={(id) => {
        const p = presets.find((x) => x.id === id);
        if (p) onChange(p);
      }}
    >
      <SelectTrigger className={className}>
        <SelectValue placeholder="Choose a preset" />
      </SelectTrigger>
      <SelectContent>
        {value === CUSTOM_PRESET && (
          <SelectItem value={CUSTOM_PRESET} disabled>
            Custom
          </SelectItem>
        )}
        {presets.map((p) => (
          <SelectItem key={p.id} value={p.id}>
            {p.name}
          </SelectItem>
        ))}
      </SelectContent>
    </Select>
  );
}

export function SavePresetButton({
  options,
  onSaved,
}: {
  options: DownloadOptions;
  onSaved?: (preset: Preset) => void;
}) {
  const [open, setOpen] = React.useState(false);
  const [name, setName] = React.useState("");
  const [description, setDescription] = React.useState("");
  const [saving, setSaving] = React.useState(false);
  const refreshPresets = useApp((s) => s.refreshPresets);

  const save = async () => {
    if (!name.trim()) return;
    setSaving(true);
    try {
      const preset = await api.savePreset(
        null,
        name.trim(),
        description.trim(),
        genericOptions(options),
      );
      await refreshPresets();
      toast.success(`Saved preset “${preset.name}”`);
      onSaved?.(preset);
      setOpen(false);
      setName("");
      setDescription("");
    } catch (e) {
      toast.error("Couldn't save preset", { description: errorMessage(e) });
    } finally {
      setSaving(false);
    }
  };

  return (
    <>
      <Tooltip content="Save these options as a preset">
        <Button variant="outline" size="icon" onClick={() => setOpen(true)}>
          <BookmarkPlus />
        </Button>
      </Tooltip>
      <Dialog open={open} onOpenChange={setOpen}>
        <DialogContent>
          <DialogHeader>
            <DialogTitle>Save preset</DialogTitle>
            <DialogDescription>
              Saves the format, track rules and extras. Choices made for one specific video (exact
              streams) aren't included.
            </DialogDescription>
          </DialogHeader>
          <div className="space-y-3">
            <div className="space-y-1.5">
              <Label>Name</Label>
              <Input
                autoFocus
                value={name}
                onChange={(e) => setName(e.target.value)}
                onKeyDown={(e) => e.key === "Enter" && void save()}
                placeholder="e.g. 1080p archive"
              />
            </div>
            <div className="space-y-1.5">
              <Label>Description</Label>
              <Input
                value={description}
                onChange={(e) => setDescription(e.target.value)}
                placeholder="Optional"
              />
            </div>
          </div>
          <DialogFooter>
            <Button variant="outline" onClick={() => setOpen(false)}>
              Cancel
            </Button>
            <Button variant="brand" disabled={!name.trim() || saving} onClick={() => void save()}>
              Save preset
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </>
  );
}
