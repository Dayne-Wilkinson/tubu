import type { ReactNode } from "react";
import { ArrowUpCircle, ExternalLink, Loader2, RefreshCw } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Progress } from "@/components/ui/progress";
import { Switch } from "@/components/ui/switch";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { FieldRow } from "@/components/common";
import { api } from "@/lib/ipc";
import { formatBytes, formatDate } from "@/lib/format";
import type { AppUpdateProgress } from "@/lib/types";
import { useApp } from "@/store/app";
import { KEPT_DATA_NOTE, unfinishedJobCount, useUpdate, type UpdateState } from "@/store/update";

function fraction(progress: AppUpdateProgress | null): number {
  return progress?.total ? Math.min(progress.downloaded / progress.total, 1) : 0;
}

function progressLabel(progress: AppUpdateProgress | null): string {
  if (!progress) return "Starting…";
  if (!progress.total) return formatBytes(progress.downloaded);
  return `${Math.round(fraction(progress) * 100)}% of ${formatBytes(progress.total)}`;
}

/** Compact status card at the bottom of the sidebar; hidden when there's nothing to say. */
export function UpdateSidebarCard() {
  const phase = useUpdate((s) => s.phase);
  const update = useUpdate((s) => s.update);
  const progress = useUpdate((s) => s.progress);
  const installWhenIdle = useUpdate((s) => s.installWhenIdle);
  const restart = useUpdate((s) => s.restart);
  const download = useUpdate((s) => s.download);

  if (!update) return null;

  if (phase === "downloading") {
    return (
      <div className="rounded-lg border bg-card/60 p-3 text-xs">
        <div className="flex items-center justify-between gap-2">
          <span className="font-medium">Downloading Tubu {update.version}</span>
          <span className="font-mono text-muted-foreground">
            {progress?.total ? `${Math.round(fraction(progress) * 100)}%` : ""}
          </span>
        </div>
        <Progress
          value={fraction(progress)}
          indeterminate={!progress?.total}
          className="mt-2 h-1"
        />
      </div>
    );
  }

  if (phase === "ready" || phase === "installing") {
    return (
      <div className="rounded-lg border border-primary/40 bg-primary/10 p-3 text-xs">
        <div className="flex items-center gap-1.5 font-medium">
          <ArrowUpCircle className="size-3.5 text-primary" />
          Tubu {update.version} is ready
        </div>
        <p className="mt-1 text-muted-foreground">
          {installWhenIdle ? "Installs when downloads finish." : "Restart to finish updating."}
        </p>
        <Button
          size="sm"
          className="mt-2 w-full"
          disabled={phase === "installing"}
          onClick={restart}
        >
          {phase === "installing" ? <Loader2 className="animate-spin" /> : <RefreshCw />}
          {phase === "installing" ? "Updating…" : "Restart to update"}
        </Button>
      </div>
    );
  }

  if (phase === "available") {
    const manual = update.mode === "manual";
    return (
      <div className="rounded-lg border bg-card/60 p-3 text-xs">
        <div className="flex items-center gap-1.5 font-medium">
          <ArrowUpCircle className="size-3.5 text-primary" />
          Tubu {update.version} is available
        </div>
        <Button
          size="sm"
          variant="outline"
          className="mt-2 w-full"
          onClick={() => (manual ? void api.openUrl(update.releaseUrl) : void download(true))}
        >
          {manual ? <ExternalLink /> : <ArrowUpCircle />}
          {manual ? "Get it" : "Download update"}
        </Button>
      </div>
    );
  }

  return null;
}

/** Asks before an update restart would stop running or queued downloads. */
export function UpdateRestartDialog() {
  const confirming = useUpdate((s) => s.confirming);
  const setConfirming = useUpdate((s) => s.setConfirming);
  const installNow = useUpdate((s) => s.installNow);
  const waitForDownloads = useUpdate((s) => s.waitForDownloads);
  const version = useUpdate((s) => s.update?.version);
  const count = confirming ? unfinishedJobCount() : 0;

  return (
    <Dialog open={confirming} onOpenChange={setConfirming}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>Update Tubu now?</DialogTitle>
          <DialogDescription>
            {count} download{count === 1 ? " is" : "s are"} not finished. Restarting to install Tubu{" "}
            {version} stops {count === 1 ? "it" : "them"} and discards partial files.{" "}
            {KEPT_DATA_NOTE}
          </DialogDescription>
        </DialogHeader>
        <DialogFooter>
          <Button variant="outline" onClick={() => setConfirming(false)}>
            Not now
          </Button>
          <Button variant="outline" onClick={waitForDownloads}>
            Update when finished
          </Button>
          <Button variant="destructive" onClick={() => void installNow()}>
            Update now
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

function statusText({
  phase,
  update,
  progress,
  error,
  lastChecked,
  installWhenIdle,
}: UpdateState): string {
  const v = update?.version;
  switch (phase) {
    case "checking":
      return "Checking for updates…";
    case "downloading":
      return `Downloading Tubu ${v}: ${progressLabel(progress)}`;
    case "ready":
      return installWhenIdle
        ? `Tubu ${v} will install once downloads finish.`
        : `Tubu ${v} is downloaded. Restart Tubu to install it.`;
    case "installing":
      return `Installing Tubu ${v}…`;
    case "available":
      if (update?.mode === "manual") {
        return `Tubu ${v} is available. This copy can't update itself, so download it from the releases page.`;
      }
      return error
        ? `Tubu ${v} is available, but the download failed: ${error}`
        : `Tubu ${v} is available.`;
    default:
      if (error) return `The last check failed: ${error}`;
      return lastChecked
        ? `Up to date. Last checked ${formatDate(lastChecked / 1000)}.`
        : "Tubu hasn't checked for updates yet.";
  }
}

/** Rows for the Settings "About" section. */
export function UpdateSettingsRows() {
  const info = useApp((s) => s.info);
  const autoUpdateApp = useApp((s) => s.settings?.autoUpdateApp ?? true);
  const updateSettings = useApp((s) => s.updateSettings);
  const state = useUpdate();
  const { phase, update, progress, check, download, restart } = state;

  let action: ReactNode;
  if (phase === "downloading") {
    action = (
      <Progress
        value={fraction(progress)}
        indeterminate={!progress?.total}
        className="h-1.5 w-36"
      />
    );
  } else if (phase === "ready" || phase === "installing") {
    action = (
      <Button size="sm" disabled={phase === "installing"} onClick={restart}>
        {phase === "installing" ? <Loader2 className="animate-spin" /> : <RefreshCw />}
        Restart to update
      </Button>
    );
  } else if (phase === "available" && update?.mode === "manual") {
    action = (
      <Button variant="outline" size="sm" onClick={() => void api.openUrl(update.releaseUrl)}>
        <ExternalLink />
        Releases page
      </Button>
    );
  } else if (phase === "available") {
    action = (
      <Button variant="outline" size="sm" onClick={() => void download(true)}>
        <ArrowUpCircle />
        Download
      </Button>
    );
  } else {
    action = (
      <Button
        variant="outline"
        size="sm"
        disabled={phase === "checking"}
        onClick={() => void check(true)}
      >
        <RefreshCw className={phase === "checking" ? "animate-spin" : undefined} />
        Check now
      </Button>
    );
  }

  return (
    <>
      <FieldRow
        label="Update Tubu automatically"
        hint={
          info?.debug
            ? "Development build: updates aren't checked automatically."
            : `Checks when Tubu starts and downloads new versions in the background. ${KEPT_DATA_NOTE}`
        }
      >
        <Switch
          checked={autoUpdateApp}
          onCheckedChange={(v) => void updateSettings({ autoUpdateApp: v })}
        />
      </FieldRow>
      <FieldRow label="Updates" hint={<span className="selectable">{statusText(state)}</span>}>
        {action}
      </FieldRow>
    </>
  );
}
