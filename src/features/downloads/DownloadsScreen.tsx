import * as React from "react";
import { AnimatePresence, motion } from "motion/react";
import { toast } from "sonner";
import {
  AlertTriangle,
  CheckCircle2,
  Clock,
  Download,
  ExternalLink,
  FileText,
  FolderOpen,
  Gauge,
  Pause,
  Play,
  RotateCcw,
  Snail,
  Square,
  Trash2,
  X,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import { Badge } from "@/components/ui/badge";
import { Progress } from "@/components/ui/progress";
import { Tooltip } from "@/components/ui/tooltip";
import { EmptyState, PageHeader, Thumb } from "@/components/common";
import { LogDialog } from "./LogDialog";
import { api, errorMessage } from "@/lib/ipc";
import { formatBytes, formatEta, formatSpeed } from "@/lib/format";
import { isActive, isFinished } from "@/lib/options";
import { backoffMessage, retryLabel, retryWaitText } from "@/lib/retry";
import type { Job } from "@/lib/types";
import { useApp } from "@/store/app";
import { cn } from "@/lib/utils";

type Filter = "all" | "active" | "completed" | "failed";

const EMPTY_FILTER_TEXT: Record<Filter, string> = {
  all: "No downloads.",
  active: "Nothing in progress.",
  completed: "No completed downloads yet.",
  failed: "No failed or cancelled downloads.",
};

const ORDER: Record<Job["status"], number> = {
  downloading: 0,
  processing: 0,
  probing: 0,
  queued: 1,
  paused: 2,
  failed: 3,
  completed: 4,
  cancelled: 5,
};

function sortJobs(jobs: Job[]): Job[] {
  return jobs.slice().sort((a, b) => {
    const d = ORDER[a.status] - ORDER[b.status];
    if (d !== 0) return d;
    if (isFinished(a)) return (b.finishedAt ?? 0) - (a.finishedAt ?? 0);
    return a.queueSeq - b.queueSeq;
  });
}

async function run(action: () => Promise<unknown>, failure: string) {
  try {
    await action();
  } catch (e) {
    toast.error(failure, { description: errorMessage(e) });
  }
}

/** Current epoch seconds, ticking once a second while `active`. */
function useNowSecs(active: boolean): number {
  const [now, setNow] = React.useState(() => Math.floor(Date.now() / 1000));
  React.useEffect(() => {
    if (!active) return;
    const tick = () => setNow(Math.floor(Date.now() / 1000));
    tick();
    const timer = window.setInterval(tick, 1000);
    return () => window.clearInterval(timer);
  }, [active]);
  return now;
}

function StatCard({
  icon: Icon,
  label,
  value,
  accent,
}: {
  icon: React.ComponentType<{ className?: string }>;
  label: string;
  value: React.ReactNode;
  accent?: string;
}) {
  return (
    <div className="flex items-center gap-3 rounded-xl border bg-card/70 px-4 py-3 backdrop-blur">
      <div className={cn("flex size-9 items-center justify-center rounded-lg bg-muted", accent)}>
        <Icon className="size-4" />
      </div>
      <div>
        <div className="text-[11px] font-medium tracking-wide text-muted-foreground uppercase">
          {label}
        </div>
        <div className="font-mono text-base font-semibold">{value}</div>
      </div>
    </div>
  );
}

function statusBadge(job: Job) {
  if (job.status === "completed" && job.skipped)
    return <Badge variant="secondary">Already downloaded</Badge>;
  switch (job.status) {
    case "completed":
      return <Badge variant="success">Completed</Badge>;
    case "failed":
      return <Badge variant="destructive">Failed</Badge>;
    case "cancelled":
      return <Badge variant="outline">Cancelled</Badge>;
    case "paused":
      return <Badge variant="warning">Paused</Badge>;
    case "queued":
      return <Badge variant="secondary">{job.retries > 0 ? "Retry queued" : "Queued"}</Badge>;
    default:
      return null;
  }
}

function JobRow({ job, now, onLog }: { job: Job; now: number; onLog: (job: Job) => void }) {
  const active = isActive(job);
  const finished = isFinished(job);
  const processing = job.status === "processing";
  const retry = retryLabel(job);
  const waitText = retryWaitText(job, now);

  const details: React.ReactNode[] = [];
  if (active && job.status === "downloading") {
    details.push(
      <span key="bytes">
        {formatBytes(job.downloaded)}
        {job.total ? ` of ${formatBytes(job.total)}` : ""}
      </span>,
    );
    if (job.speed) details.push(<span key="speed">{formatSpeed(job.speed)}</span>);
    if (job.eta != null) details.push(<span key="eta">{formatEta(job.eta)} left</span>);
    if (job.streamCount > 1 && job.streamIndex > 0)
      details.push(
        <span key="stream">
          Stream {job.streamIndex}/{job.streamCount}
        </span>,
      );
  } else if (job.status === "completed" && !job.skipped) {
    if (job.fileSize) details.push(<span key="size">{formatBytes(job.fileSize)}</span>);
    if (job.summary) details.push(<span key="summary">{job.summary}</span>);
  } else if (!active && job.summary) {
    details.push(<span key="summary">{job.summary}</span>);
  }

  return (
    <motion.div
      layout="position"
      initial={{ opacity: 0, y: 6 }}
      animate={{ opacity: 1, y: 0 }}
      exit={{ opacity: 0, height: 0 }}
      className={cn(
        "group flex gap-4 rounded-xl border bg-card/80 p-3.5 backdrop-blur transition-colors",
        active && "border-primary/25",
        job.status === "failed" && "border-destructive/30",
      )}
    >
      <Thumb src={job.thumbnail} duration={job.duration} className="aspect-video w-36" />
      <div className="flex min-w-0 flex-1 flex-col gap-1.5">
        <div className="flex items-start gap-2">
          <div className="min-w-0 flex-1">
            <div className="truncate font-medium" title={job.title}>
              {job.title}
            </div>
            <div className="flex items-center gap-2 truncate text-xs text-muted-foreground">
              {job.channel && <span className="truncate">{job.channel}</span>}
              {job.playlist && (
                <span className="truncate">
                  {job.channel ? "· " : ""}
                  {job.playlist.index}/{job.playlist.total} in {job.playlist.title}
                </span>
              )}
            </div>
          </div>
          <div className="flex shrink-0 items-center gap-1.5">
            {retry && (
              <Badge variant="outline">
                <RotateCcw />
                {retry}
              </Badge>
            )}
            {job.throttled && (
              <Tooltip content="YouTube is only serving this video at playback speed. Tubu keeps going; it'll just take as long as the video plays.">
                <Badge variant="warning">
                  <Snail />
                  Throttled
                </Badge>
              </Tooltip>
            )}
            {job.warnings.length > 0 && (
              <Tooltip
                content={
                  <ul className="list-disc space-y-1 pl-4">
                    {job.warnings.map((w) => (
                      <li key={w}>{w}</li>
                    ))}
                  </ul>
                }
              >
                <span className="text-warning">
                  <AlertTriangle className="size-4" />
                </span>
              </Tooltip>
            )}
            {statusBadge(job)}
          </div>
        </div>

        {(active || job.status === "paused" || job.status === "queued") && (
          <div className="flex items-center gap-3">
            <Progress
              value={job.progress}
              indeterminate={job.status === "probing"}
              striped={processing}
              className="h-1.5"
              indicatorClassName={job.status === "paused" ? "opacity-50 grayscale" : undefined}
            />
            <span className="w-10 shrink-0 text-right font-mono text-xs text-muted-foreground">
              {job.status === "probing" ? "" : `${Math.floor(job.progress * 100)}%`}
            </span>
          </div>
        )}

        <div className="flex min-h-5 items-center gap-3 text-xs text-muted-foreground">
          {active && <span className="font-medium text-foreground/80">{job.stage}</span>}
          {waitText && <span className="font-medium text-foreground/80">{waitText}</span>}
          {(job.status === "failed" || waitText) && job.error && (
            <span className="line-clamp-2 text-destructive selectable" title={job.error}>
              {job.error}
            </span>
          )}
          {details.length > 0 && (
            <span className="flex flex-wrap items-center gap-x-3 font-mono">{details}</span>
          )}
        </div>
      </div>

      <div className="flex shrink-0 items-center gap-0.5 self-center">
        {job.status === "completed" && job.outputPath && (
          <>
            <Tooltip content="Open file">
              <Button
                variant="ghost"
                size="icon-sm"
                onClick={() => run(() => api.openPath(job.outputPath!), "Couldn't open the file")}
              >
                <ExternalLink />
              </Button>
            </Tooltip>
            <Tooltip content="Show in folder">
              <Button
                variant="ghost"
                size="icon-sm"
                onClick={() =>
                  run(() => api.revealPath(job.outputPath!), "Couldn't open the folder")
                }
              >
                <FolderOpen />
              </Button>
            </Tooltip>
          </>
        )}
        {(active || job.status === "queued") && (
          <Tooltip content="Pause">
            <Button
              variant="ghost"
              size="icon-sm"
              onClick={() => run(() => api.pauseJob(job.id), "Couldn't pause")}
            >
              <Pause />
            </Button>
          </Tooltip>
        )}
        {job.status === "paused" && (
          <Tooltip content="Resume">
            <Button
              variant="ghost"
              size="icon-sm"
              onClick={() => run(() => api.resumeJob(job.id), "Couldn't resume")}
            >
              <Play />
            </Button>
          </Tooltip>
        )}
        {(job.status === "failed" || job.status === "cancelled") && (
          <Tooltip content="Retry">
            <Button
              variant="ghost"
              size="icon-sm"
              onClick={() => run(() => api.resumeJob(job.id), "Couldn't retry")}
            >
              <RotateCcw />
            </Button>
          </Tooltip>
        )}
        <Tooltip content="Log">
          <Button variant="ghost" size="icon-sm" onClick={() => onLog(job)}>
            <FileText />
          </Button>
        </Tooltip>
        {!finished ? (
          <Tooltip content="Cancel">
            <Button
              variant="ghost"
              size="icon-sm"
              className="hover:text-destructive"
              onClick={() => run(() => api.cancelJob(job.id), "Couldn't cancel")}
            >
              <Square />
            </Button>
          </Tooltip>
        ) : (
          <Tooltip content="Remove from list">
            <Button
              variant="ghost"
              size="icon-sm"
              onClick={() => run(() => api.removeJob(job.id), "Couldn't remove")}
            >
              <X />
            </Button>
          </Tooltip>
        )}
      </div>
    </motion.div>
  );
}

export function DownloadsScreen() {
  const jobs = useApp((s) => s.jobs);
  const setView = useApp((s) => s.setView);
  const [filter, setFilter] = React.useState<Filter>("all");
  const [logJob, setLogJob] = React.useState<Job | null>(null);
  const backoff = useApp((s) => s.backoff);
  const counting = !!backoff?.slow || jobs.some((j) => j.status === "queued" && j.retryAt != null);
  const now = useNowSecs(counting);
  const banner = backoffMessage(backoff, now);

  const active = jobs.filter(isActive);
  const queued = jobs.filter((j) => j.status === "queued");
  const paused = jobs.filter((j) => j.status === "paused");
  const completed = jobs.filter((j) => j.status === "completed");
  const failed = jobs.filter((j) => j.status === "failed");
  const speed = active.reduce((s, j) => s + (j.speed ?? 0), 0);
  const remainingBytes = [...active, ...queued].reduce(
    (s, j) => s + Math.max(0, (j.total ?? 0) - j.downloaded),
    0,
  );

  const visible = sortJobs(
    jobs.filter((j) => {
      switch (filter) {
        case "active":
          return !isFinished(j);
        case "completed":
          return j.status === "completed";
        case "failed":
          return j.status === "failed" || j.status === "cancelled";
        default:
          return true;
      }
    }),
  );

  const filters: { id: Filter; label: string; count: number }[] = [
    { id: "all", label: "All", count: jobs.length },
    { id: "active", label: "In progress", count: active.length + queued.length + paused.length },
    { id: "completed", label: "Completed", count: completed.length },
    {
      id: "failed",
      label: "Failed",
      count: failed.length + jobs.filter((j) => j.status === "cancelled").length,
    },
  ];

  return (
    <div>
      <PageHeader
        title="Downloads"
        description={
          active.length > 0
            ? `${active.length} downloading${queued.length ? `, ${queued.length} waiting` : ""}`
            : jobs.length > 0
              ? `${completed.length} completed${failed.length ? `, ${failed.length} failed` : ""}`
              : "Your download queue"
        }
        actions={
          <>
            {(active.length > 0 || queued.length > 0) && (
              <Button
                variant="outline"
                size="sm"
                onClick={() => run(api.pauseAll, "Couldn't pause")}
              >
                <Pause />
                Pause all
              </Button>
            )}
            {paused.length > 0 && (
              <Button
                variant="outline"
                size="sm"
                onClick={() => run(api.resumeAll, "Couldn't resume")}
              >
                <Play />
                Resume all
              </Button>
            )}
            {failed.length > 0 && (
              <Button
                variant="outline"
                size="sm"
                onClick={() =>
                  run(() => Promise.all(failed.map((j) => api.resumeJob(j.id))), "Couldn't retry")
                }
              >
                <RotateCcw />
                Retry failed
              </Button>
            )}
            {jobs.some((j) => j.status === "completed" || j.status === "cancelled") && (
              <Button
                variant="ghost"
                size="sm"
                onClick={() => run(api.clearFinished, "Couldn't clear")}
              >
                <Trash2 />
                Clear finished
              </Button>
            )}
          </>
        }
      />

      {jobs.length === 0 ? (
        <EmptyState
          icon={Download}
          title="Nothing downloading"
          description="Paste a YouTube link to get started. Downloads run in the background while you add more."
        >
          <Button variant="brand" onClick={() => setView("add")}>
            New download
          </Button>
        </EmptyState>
      ) : (
        <>
          {banner && (
            <div className="mb-4 flex items-center gap-2 rounded-xl border border-warning/30 bg-warning/10 px-4 py-2.5 text-sm">
              <Snail className="size-4 shrink-0 text-warning" />
              {banner}
            </div>
          )}
          <div className="mb-5 grid grid-cols-4 gap-3">
            <StatCard icon={Gauge} label="Speed" value={formatSpeed(speed)} accent="text-primary" />
            <StatCard
              icon={Clock}
              label="Remaining"
              value={speed > 0 && remainingBytes > 0 ? formatEta(remainingBytes / speed) : "—"}
            />
            <StatCard
              icon={CheckCircle2}
              label="Completed"
              value={completed.length}
              accent="text-success"
            />
            <StatCard
              icon={AlertTriangle}
              label="Failed"
              value={failed.length}
              accent={failed.length ? "text-destructive" : undefined}
            />
          </div>

          <div className="mb-3 flex gap-1 rounded-lg border bg-card/50 p-1">
            {filters.map((f) => (
              <button
                key={f.id}
                onClick={() => setFilter(f.id)}
                className={cn(
                  "flex flex-1 cursor-pointer items-center justify-center gap-2 rounded-md px-3 py-1.5 text-sm font-medium transition-colors",
                  filter === f.id
                    ? "bg-background text-foreground shadow-sm"
                    : "text-muted-foreground hover:text-foreground",
                )}
              >
                {f.label}
                <span className="text-xs text-muted-foreground">{f.count}</span>
              </button>
            ))}
          </div>

          <div className="space-y-2">
            <AnimatePresence initial={false}>
              {visible.map((j) => (
                <JobRow key={j.id} job={j} now={now} onLog={setLogJob} />
              ))}
            </AnimatePresence>
            {visible.length === 0 && (
              <div className="py-12 text-center text-sm text-muted-foreground">
                {EMPTY_FILTER_TEXT[filter]}
              </div>
            )}
          </div>
        </>
      )}

      <LogDialog job={logJob} onClose={() => setLogJob(null)} />
    </div>
  );
}
