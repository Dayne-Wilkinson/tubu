//! Works out why a download failed, whether retrying could help, and how the queue
//! backs off while YouTube is rate-limiting.

use serde::Serialize;

const FIRST_RETRY_DELAY: i64 = 30;
const MAX_RETRY_DELAY: i64 = 600;
/// Seconds the queue stops starting downloads after a rate limit; doubles on each repeat.
const BASE_COOLDOWN: i64 = 120;
const MAX_COOLDOWN: i64 = 900;
/// Successful downloads in slow mode before the queue returns to full speed.
const RECOVER_AFTER: u32 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum FailureKind {
    RateLimited,
    Network,
    PostProcess,
    Permanent,
    Local,
    Unknown,
}

const LOCAL: &[&str] = &[
    "no space left",
    "errno 28",
    "disk full",
    "permission denied",
    "errno 13",
    "access is denied",
    "read-only file system",
    "can't create",
    "couldn't start yt-dlp",
    "is not installed",
];

// "confirm your age" must be checked before RATE_LIMITED's "not a bot": both start "Sign in to confirm".
const PERMANENT: &[&str] = &[
    "video unavailable",
    "private video",
    "this video is private",
    "members-only",
    "join this channel",
    "not available in your country",
    "geo restrict",
    "unsupported url",
    "copyright",
    "removed by the uploader",
    "has been terminated",
    "this live event will begin",
    "premieres in",
    "confirm your age",
    "requested format is not available",
    "not a valid url",
];

const RATE_LIMITED: &[&str] = &["http error 429", "too many requests", "not a bot", "rate-limit", "rate limit"];

const POST_PROCESS: &[&str] = &["postprocessing", "conversion failed", "error opening output", "merging of formats"];

const NETWORK: &[&str] = &[
    "timed out",
    "timeout",
    "connection reset",
    "connection aborted",
    "connection refused",
    "remote end closed",
    "incompleteread",
    "incomplete read",
    "giving up after",
    "unable to continue",
    "fragment",
    "unable to download video data",
    "http error 5",
    "http error 403",
    "name resolution",
    "getaddrinfo",
    "network is unreachable",
    "ssl",
    "eof occurred",
    "aria2c",
    "did not get any data",
];

pub fn classify(message: &str) -> FailureKind {
    let m = message.to_lowercase();
    let has = |patterns: &[&str]| patterns.iter().any(|p| m.contains(p));
    if has(LOCAL) {
        FailureKind::Local
    } else if has(PERMANENT) {
        FailureKind::Permanent
    } else if has(RATE_LIMITED) {
        FailureKind::RateLimited
    } else if has(POST_PROCESS) {
        FailureKind::PostProcess
    } else if has(NETWORK) {
        FailureKind::Network
    } else {
        FailureKind::Unknown
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetryPlan {
    /// Seconds before the job may start again.
    pub delay: i64,
    pub slow: bool,
    /// Delete the job's temp folder before retrying.
    pub clean: bool,
    /// Total automatic retries this kind of failure allows.
    pub limit: u32,
}

pub fn plan_retry(kind: FailureKind, retries_done: u32, max_retries: u32) -> Option<RetryPlan> {
    let (limit, slow, clean) = match kind {
        FailureKind::Permanent | FailureKind::Local => return None,
        FailureKind::PostProcess => (max_retries.min(1), false, true),
        FailureKind::RateLimited | FailureKind::Network | FailureKind::Unknown => (max_retries, true, false),
    };
    if retries_done >= limit {
        return None;
    }
    let delay = (FIRST_RETRY_DELAY * 4i64.pow(retries_done.min(4))).min(MAX_RETRY_DELAY);
    Some(RetryPlan { delay, slow, clean, limit })
}

/// Queue-wide reaction to YouTube rate limits.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Backoff {
    /// Epoch seconds until which no new downloads start.
    pub cooldown_until: Option<i64>,
    /// One download at a time, each in slow mode.
    pub slow: bool,
    #[serde(skip)]
    strikes: u32,
    #[serde(skip)]
    successes: u32,
}

impl Backoff {
    pub fn on_rate_limited(&mut self, now: i64) {
        self.slow = true;
        self.successes = 0;
        if self.cooling(now) {
            return;
        }
        self.strikes += 1;
        let secs = (BASE_COOLDOWN << (self.strikes - 1).min(3)).min(MAX_COOLDOWN);
        self.cooldown_until = Some(now + secs);
    }

    pub fn on_success(&mut self, now: i64) {
        if self.cooling(now) {
            return;
        }
        if !self.slow {
            return;
        }
        self.successes += 1;
        if self.successes >= RECOVER_AFTER {
            *self = Backoff::default();
        }
    }

    pub fn cooling(&self, now: i64) -> bool {
        self.cooldown_until.is_some_and(|t| t > now)
    }

    /// How many downloads may run at once.
    pub fn limit(&self, max: usize, now: i64) -> usize {
        if self.cooling(now) {
            0
        } else if self.slow {
            max.min(1)
        } else {
            max
        }
    }
}

/// A queued job as the scheduler sees it.
#[derive(Debug, Clone, Copy)]
pub struct Waiting {
    pub id: u64,
    pub seq: u64,
    pub retry_at: Option<i64>,
}

/// Queued jobs to start now, in queue order.
pub fn pick_ready(waiting: &[Waiting], now: i64, running: usize, limit: usize) -> Vec<u64> {
    let mut ready: Vec<&Waiting> = waiting.iter().filter(|w| w.retry_at.is_none_or(|t| t <= now)).collect();
    ready.sort_by_key(|w| w.seq);
    ready.into_iter().take(limit.saturating_sub(running)).map(|w| w.id).collect()
}

/// Seconds until a delayed retry or the cooldown ends, so the scheduler can wake itself.
pub fn next_wake(waiting: &[Waiting], cooldown_until: Option<i64>, now: i64) -> Option<i64> {
    if waiting.is_empty() {
        return None;
    }
    waiting
        .iter()
        .filter_map(|w| w.retry_at)
        .chain(cooldown_until)
        .filter(|t| *t > now)
        .min()
        .map(|t| t - now)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_real_errors() {
        let cases = [
            ("unable to download video data: HTTP Error 429: Too Many Requests", FailureKind::RateLimited),
            (
                "Sign in to confirm you’re not a bot. Use --cookies-from-browser or --cookies for the authentication. (YouTube is asking for verification; try again later or update yt-dlp)",
                FailureKind::RateLimited,
            ),
            ("Sign in to confirm your age. This video may be inappropriate for some users.", FailureKind::Permanent),
            ("Video unavailable. This video is private", FailureKind::Permanent),
            (
                "Join this channel to get access to members-only content like this video, and other exclusive perks.",
                FailureKind::Permanent,
            ),
            ("fragment 12 not found, unable to continue", FailureKind::Network),
            ("Got error: The read operation timed out. Giving up after 10 retries", FailureKind::Network),
            ("unable to download video data: <urlopen error [Errno 104] Connection reset by peer>", FailureKind::Network),
            ("aria2c exited with code 1", FailureKind::Network),
            ("Postprocessing: Conversion failed!", FailureKind::PostProcess),
            ("[Errno 28] No space left on device", FailureKind::Local),
            (r"can't create D:\Videos\Mix: Access is denied. (os error 5)", FailureKind::Local),
            ("yt-dlp is not installed. Open Settings > Tools to install it.", FailureKind::Local),
            ("yt-dlp exited with exit code: 1", FailureKind::Unknown),
        ];
        for (msg, kind) in cases {
            assert_eq!(classify(msg), kind, "{msg}");
        }
    }

    #[test]
    fn never_retries_hopeless_failures() {
        assert_eq!(plan_retry(FailureKind::Permanent, 0, 5), None);
        assert_eq!(plan_retry(FailureKind::Local, 0, 5), None);
    }

    #[test]
    fn network_retries_slow_with_growing_delay() {
        assert_eq!(
            plan_retry(FailureKind::Network, 0, 2),
            Some(RetryPlan { delay: 30, slow: true, clean: false, limit: 2 })
        );
        assert_eq!(plan_retry(FailureKind::Network, 1, 2).unwrap().delay, 120);
        assert_eq!(plan_retry(FailureKind::Network, 2, 2), None);
        assert_eq!(plan_retry(FailureKind::Unknown, 4, 5).unwrap().delay, 600);
        assert!(plan_retry(FailureKind::RateLimited, 0, 2).unwrap().slow);
    }

    #[test]
    fn post_processing_retries_once_from_clean() {
        let plan = plan_retry(FailureKind::PostProcess, 0, 3).unwrap();
        assert!(plan.clean && !plan.slow);
        assert_eq!(plan.limit, 1);
        assert_eq!(plan_retry(FailureKind::PostProcess, 1, 3), None);
    }

    #[test]
    fn zero_retries_disables_retrying() {
        assert_eq!(plan_retry(FailureKind::RateLimited, 0, 0), None);
        assert_eq!(plan_retry(FailureKind::PostProcess, 0, 0), None);
    }

    #[test]
    fn rate_limit_starts_cooldown_then_single_slow_slot() {
        let mut b = Backoff::default();
        assert_eq!(b.limit(3, 0), 3);
        b.on_rate_limited(1000);
        assert_eq!(b.cooldown_until, Some(1120));
        assert!(b.slow);
        assert_eq!(b.limit(3, 1100), 0);
        assert_eq!(b.limit(3, 1120), 1);
    }

    #[test]
    fn simultaneous_rate_limits_count_once_and_repeats_double() {
        let mut b = Backoff::default();
        b.on_rate_limited(1000);
        b.on_rate_limited(1010);
        assert_eq!(b.cooldown_until, Some(1120));
        b.on_rate_limited(1200);
        assert_eq!(b.cooldown_until, Some(1440));
        b.on_rate_limited(2000);
        b.on_rate_limited(3000);
        assert_eq!(b.cooldown_until, Some(3900));
    }

    #[test]
    fn recovers_after_three_successes() {
        let mut b = Backoff::default();
        b.on_rate_limited(0);
        b.on_success(120);
        b.on_success(120);
        b.on_rate_limited(500);
        b.on_success(740);
        b.on_success(740);
        assert!(b.slow);
        b.on_success(740);
        assert_eq!(b, Backoff::default());
    }

    #[test]
    fn in_flight_successes_do_not_end_cooldown() {
        let mut b = Backoff::default();
        b.on_rate_limited(1000);
        assert_eq!(b.cooldown_until, Some(1120));
        b.on_success(1050);
        b.on_success(1050);
        b.on_success(1050);
        assert!(b.slow);
        assert_eq!(b.cooldown_until, Some(1120));
        b.on_success(1120);
        b.on_success(1120);
        b.on_success(1120);
        assert_eq!(b, Backoff::default());
    }

    #[test]
    fn success_without_backoff_changes_nothing() {
        let mut b = Backoff::default();
        b.on_success(0);
        assert_eq!(b, Backoff::default());
    }

    #[test]
    fn picks_ready_jobs_in_queue_order() {
        let waiting = [
            Waiting { id: 1, seq: 5, retry_at: None },
            Waiting { id: 2, seq: 2, retry_at: Some(200) },
            Waiting { id: 3, seq: 3, retry_at: None },
            Waiting { id: 4, seq: 9, retry_at: Some(50) },
        ];
        assert_eq!(pick_ready(&waiting, 100, 0, 3), vec![3, 1, 4]);
        assert_eq!(pick_ready(&waiting, 100, 2, 3), vec![3]);
        assert_eq!(pick_ready(&waiting, 100, 4, 3), Vec::<u64>::new());
        assert_eq!(pick_ready(&waiting, 300, 0, 1), vec![2]);
    }

    #[test]
    fn wakes_for_the_soonest_pending_retry_or_cooldown() {
        let waiting = [
            Waiting { id: 1, seq: 1, retry_at: Some(160) },
            Waiting { id: 2, seq: 2, retry_at: Some(90) },
        ];
        assert_eq!(next_wake(&waiting, None, 100), Some(60));
        assert_eq!(next_wake(&waiting, Some(130), 100), Some(30));
        assert_eq!(next_wake(&[], Some(130), 100), None);
        assert_eq!(next_wake(&waiting, None, 200), None);
    }
}
