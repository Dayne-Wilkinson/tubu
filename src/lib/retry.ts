import { formatEta } from "./format";
import type { Backoff, Job } from "./types";

/** Badge text for a job Tubu has retried automatically. */
export function retryLabel(
  job: Pick<Job, "status" | "retries" | "retryLimit" | "slowMode">,
): string | null {
  if (job.retries === 0 || job.status === "completed" || job.status === "cancelled") return null;
  if (job.status === "failed")
    return `Gave up after ${job.retries} ${job.retries === 1 ? "retry" : "retries"}`;
  return `Retry ${job.retries} of ${job.retryLimit}${job.slowMode ? " · slower mode" : ""}`;
}

/** Detail text for a job waiting to be retried, or null when it isn't waiting. */
export function retryWaitText(job: Pick<Job, "status" | "retryAt">, now: number): string | null {
  if (job.status !== "queued" || job.retryAt == null) return null;
  const wait = job.retryAt - now;
  return wait > 0 ? `Retrying in ${formatEta(wait)}` : "Waiting for a free slot";
}

/** Banner text while the queue is backing off from rate limits, or null when it isn't. */
export function backoffMessage(backoff: Backoff | null, now: number): string | null {
  if (!backoff?.slow) return null;
  const wait = (backoff.cooldownUntil ?? 0) - now;
  if (wait > 0)
    return `YouTube is rate-limiting downloads. Resuming in ${formatEta(wait)}, then one at a time in slower mode.`;
  return "YouTube was rate-limiting downloads, so they run one at a time in slower mode until a few succeed.";
}
