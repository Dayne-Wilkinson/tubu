//! Works out why a download failed, whether retrying could help, and how the queue
//! backs off while YouTube is rate-limiting.

use serde::Serialize;

const FIRST_RETRY_DELAY: i64 = 30;
const MAX_RETRY_DELAY: i64 = 600;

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
}
