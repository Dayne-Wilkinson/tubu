import * as React from "react";
import { Loader2, RotateCcw } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Skeleton } from "@/components/ui/misc";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { OptionsEditor } from "@/features/options/OptionsEditor";
import { TrackEditor } from "@/features/add/TrackEditor";
import { PlanSummary, usePlan } from "@/features/add/VideoPanel";
import { api, errorMessage } from "@/lib/ipc";
import { formatBytes } from "@/lib/format";
import { hasOverrides } from "@/lib/options";
import type { DownloadOptions, PlaylistEntry, ProbeResponse } from "@/lib/types";

type VideoProbe = Extract<ProbeResponse, { kind: "video" }>;

function Editor({
  probe,
  initial,
  onCancel,
  onSave,
}: {
  probe: VideoProbe;
  initial: DownloadOptions;
  onCancel: () => void;
  onSave: (o: DownloadOptions) => void;
}) {
  const [options, setOptions] = React.useState(initial);
  const { plan, error, planning } = usePlan(probe.video.url, options, probe.plan, probe.planError);
  return (
    <>
      <div className="rounded-lg border bg-background/40 px-4 py-3">
        <div className="mb-1 flex items-center gap-2 text-sm font-semibold">
          {plan?.summary ?? error}
          {plan?.estimatedSize ? (
            <span className="font-normal text-muted-foreground">
              ~{formatBytes(plan.estimatedSize)}
            </span>
          ) : null}
          {planning && <Loader2 className="size-3.5 animate-spin text-muted-foreground" />}
        </div>
        {plan && <PlanSummary plan={plan} video={probe.video} />}
      </div>
      <TrackEditor video={probe.video} plan={plan} options={options} onChange={setOptions} />
      <div className="h-px bg-border" />
      <OptionsEditor
        value={options}
        onChange={setOptions}
        showTrackRules={!hasOverrides(options)}
      />
      <DialogFooter>
        <Button variant="outline" onClick={onCancel}>
          Cancel
        </Button>
        <Button variant="brand" disabled={!plan} onClick={() => onSave(options)}>
          Use for this video
        </Button>
      </DialogFooter>
    </>
  );
}

export function CustomizeDialog({
  entry,
  baseOptions,
  current,
  onClose,
  onSave,
}: {
  entry: PlaylistEntry | null;
  baseOptions: DownloadOptions;
  current: DownloadOptions | undefined;
  onClose: () => void;
  onSave: (id: string, options: DownloadOptions | null) => void;
}) {
  const [probe, setProbe] = React.useState<VideoProbe | null>(null);
  const [error, setError] = React.useState<string | null>(null);

  React.useEffect(() => {
    if (!entry) return;
    let cancelled = false;
    setProbe(null);
    setError(null);
    api
      .probeUrl(entry.url, current ?? baseOptions, false)
      .then((r) => {
        if (cancelled) return;
        if (r.kind === "video") setProbe(r);
        else setError("This entry is a playlist, not a single video.");
      })
      .catch((e) => !cancelled && setError(errorMessage(e)));
    return () => {
      cancelled = true;
    };
  }, [entry, baseOptions, current]);

  return (
    <Dialog open={entry != null} onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="max-w-4xl">
        <DialogHeader>
          <DialogTitle className="line-clamp-1 pr-6">{entry?.title}</DialogTitle>
          <DialogDescription>
            Choose the exact streams for this video. Other videos keep the playlist options.
            {current && (
              <Button
                variant="link"
                size="sm"
                className="h-auto px-2"
                onClick={() => entry && onSave(entry.id, null)}
              >
                <RotateCcw />
                Reset to playlist options
              </Button>
            )}
          </DialogDescription>
        </DialogHeader>
        {error ? (
          <p className="text-sm text-destructive">{error}</p>
        ) : probe && entry ? (
          <Editor
            key={entry.id}
            probe={probe}
            initial={current ?? baseOptions}
            onCancel={onClose}
            onSave={(o) => onSave(entry.id, o)}
          />
        ) : (
          <div className="space-y-3">
            <Skeleton className="h-20" />
            <Skeleton className="h-9 w-72" />
            <Skeleton className="h-48" />
          </div>
        )}
      </DialogContent>
    </Dialog>
  );
}
