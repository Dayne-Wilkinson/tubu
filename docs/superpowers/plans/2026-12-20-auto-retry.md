# Automatic Retries Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Retry failed downloads automatically from the back of the queue in a slower mode, back the whole queue off when YouTube rate-limits, and ship it as Tubu 0.3.0.

**Architecture:** A new pure-logic module `src-tauri/src/retry.rs` classifies failures, plans retries, and holds the queue-wide `Backoff` state and scheduling helpers. `queue.rs` uses it to requeue failed jobs (`queue_seq` + `retry_at`), run them with slow-mode yt-dlp arguments (`args.rs`), and emit backoff state to the UI. The React UI shows retry badges, countdowns, a rate-limit banner, and a Settings stepper.

**Tech Stack:** Rust (Tauri 2, tokio, serde), React 19 + TypeScript, zustand, vitest.

## Global Constraints

- Spec: `docs/superpowers/specs/2026-12-20-auto-retry-design.md`.
- Setting `autoRetries`: default 2, clamped to 0..=5.
- Retry delay: 30s x 4^retries_done, capped at 600s. Rate-limit cooldown: 120s x 2^(strikes-1), capped at 900s. Recover after 3 non-skipped successes while slow.
- Slow-mode yt-dlp args (exact): `-N 1 --http-chunk-size 10M --retries 20 --fragment-retries 20 --retry-sleep exp=1:30 --retry-sleep fragment:exp=1:30 --sleep-requests 1`, and no aria2c.
- Event name `queue://backoff`; command name `queue_backoff`; serialized backoff shape `{ cooldownUntil: number | null, slow: boolean }`.
- Don't run `cargo fmt`. The Rust code isn't rustfmt-formatted, so it would reformat unrelated lines; match the surrounding style by hand. Run `npx prettier --write` only on the TypeScript files you touch.
- New version: `0.3.0`.
- Shell is PowerShell on Windows. Rust commands run from `src-tauri`.

## File Structure

| File | Change | Responsibility |
|---|---|---|
| `src-tauri/src/retry.rs` | Create | Failure classification, retry plan, `Backoff`, `pick_ready`, `next_wake` (pure, unit-tested) |
| `src-tauri/src/lib.rs` | Modify | Register `retry` module and `queue_backoff` command |
| `src-tauri/src/settings.rs` | Modify | `auto_retries` setting |
| `src-tauri/src/args.rs` | Modify | `ArgsContext.slow` and slow-mode arguments |
| `src-tauri/tests/live.rs` | Modify | Add `slow: false` to its `ArgsContext` |
| `src-tauri/src/queue.rs` | Modify | Job retry fields, ordered/delayed scheduling, failure handling, backoff, temp-folder prep |
| `src-tauri/src/commands.rs` | Modify | `queue_backoff` command |
| `src/lib/types.ts` | Modify | `FailureKind`, new `Job` fields, `Settings.autoRetries`, `Backoff` |
| `src/lib/ipc.ts` | Modify | `api.queueBackoff`, `events.onBackoff` |
| `src/store/app.ts` | Modify | `backoff` state |
| `src/lib/retry.ts` + `retry.test.ts` | Create | UI text helpers for retries and backoff |
| `src/features/settings/SettingsScreen.tsx` | Modify | "Automatic retries" stepper |
| `src/features/downloads/DownloadsScreen.tsx` | Modify | Retry badge, countdown, banner, queue-order sort |
| `README.md` | Modify | Mention `retry.rs` in the project layout |
| `package.json`, `package-lock.json`, `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock`, `src-tauri/tauri.conf.json` | Modify | Version 0.3.0 |

---

### Task 1: Failure classification and retry plan

**Files:**
- Create: `src-tauri/src/retry.rs`
- Modify: `src-tauri/src/lib.rs:1-13` (module list)

**Interfaces:**
- Produces: `pub enum FailureKind { RateLimited, Network, PostProcess, Permanent, Local, Unknown }` (Serialize, camelCase, Copy, Eq); `pub fn classify(message: &str) -> FailureKind`; `pub struct RetryPlan { pub delay: i64, pub slow: bool, pub clean: bool, pub limit: u32 }`; `pub fn plan_retry(kind: FailureKind, retries_done: u32, max_retries: u32) -> Option<RetryPlan>`.

- [ ] **Step 1: Register the module and write failing tests**

In `src-tauri/src/lib.rs`, add `pub mod retry;` between `pub mod recommend;` and `pub mod settings;`:

```rust
pub mod recommend;
pub mod retry;
pub mod settings;
```

Create `src-tauri/src/retry.rs` with only the tests for now:

```rust
//! Works out why a download failed, whether retrying could help, and how the queue
//! backs off while YouTube is rate-limiting.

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
```

- [ ] **Step 2: Run the tests to confirm they fail**

Run (in `src-tauri`): `cargo test --lib retry::`
Expected: compile errors such as `cannot find function 'classify' in this scope` and `cannot find type 'FailureKind'`.

- [ ] **Step 3: Implement classification and the retry plan**

Insert this between the module doc comment and `#[cfg(test)]` in `src-tauri/src/retry.rs`:

```rust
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

```

- [ ] **Step 4: Run the tests to confirm they pass**

Run: `cargo test --lib retry::`
Expected: `test result: ok. 5 passed`.

- [ ] **Step 5: Commit**

```powershell
git add src-tauri/src/retry.rs src-tauri/src/lib.rs
git commit -m "Classify download failures and plan automatic retries"
```

---

### Task 2: Queue backoff and scheduling helpers

**Files:**
- Modify: `src-tauri/src/retry.rs`

**Interfaces:**
- Consumes: Task 1's `retry.rs`.
- Produces:
  - `pub struct Backoff { pub cooldown_until: Option<i64>, pub slow: bool, /* private: strikes, successes */ }`, deriving `Debug, Clone, Default, PartialEq, Eq, Serialize` (camelCase, private fields skipped).
  - `Backoff::on_rate_limited(&mut self, now: i64)`, `Backoff::on_success(&mut self)`, `Backoff::cooling(&self, now: i64) -> bool`, `Backoff::limit(&self, max: usize, now: i64) -> usize`.
  - `pub struct Waiting { pub id: u64, pub seq: u64, pub retry_at: Option<i64> }`.
  - `pub fn pick_ready(waiting: &[Waiting], now: i64, running: usize, limit: usize) -> Vec<u64>`.
  - `pub fn next_wake(waiting: &[Waiting], cooldown_until: Option<i64>, now: i64) -> Option<i64>` (seconds from now).

- [ ] **Step 1: Write failing tests**

Append inside the `mod tests` block in `src-tauri/src/retry.rs`:

```rust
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
        b.on_success();
        b.on_success();
        b.on_rate_limited(500);
        b.on_success();
        b.on_success();
        assert!(b.slow);
        b.on_success();
        assert_eq!(b, Backoff::default());
    }

    #[test]
    fn success_without_backoff_changes_nothing() {
        let mut b = Backoff::default();
        b.on_success();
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
```

- [ ] **Step 2: Run the tests to confirm they fail**

Run: `cargo test --lib retry::`
Expected: compile errors `cannot find type 'Backoff'`, `cannot find struct 'Waiting'`, `cannot find function 'pick_ready'`.

- [ ] **Step 3: Implement**

In `src-tauri/src/retry.rs`, add these constants below `MAX_RETRY_DELAY`:

```rust
/// Seconds the queue stops starting downloads after a rate limit; doubles on each repeat.
const BASE_COOLDOWN: i64 = 120;
const MAX_COOLDOWN: i64 = 900;
/// Successful downloads in slow mode before the queue returns to full speed.
const RECOVER_AFTER: u32 = 3;
```

Then add this code after `plan_retry` and before `#[cfg(test)]`:

```rust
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

    pub fn on_success(&mut self) {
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

```

- [ ] **Step 4: Run the tests to confirm they pass**

Run: `cargo test --lib retry::`
Expected: `test result: ok. 11 passed`.

- [ ] **Step 5: Commit**

```powershell
git add src-tauri/src/retry.rs
git commit -m "Add rate-limit backoff and retry scheduling helpers"
```

---

### Task 3: "Automatic retries" setting

**Files:**
- Modify: `src-tauri/src/settings.rs`
- Modify: `src/lib/types.ts` (`Settings` interface)
- Modify: `src/features/settings/SettingsScreen.tsx` (Downloads section)

**Interfaces:**
- Produces: `Settings.auto_retries: u32` (Rust) / `Settings.autoRetries: number` (TS), default 2, clamped 0..=5.

- [ ] **Step 1: Write failing tests**

In `src-tauri/src/settings.rs`, change the two existing tests to:

```rust
    #[test]
    fn missing_fields_take_defaults() {
        let s: Settings = serde_json::from_str(r#"{"maxConcurrent": 5}"#).unwrap();
        assert_eq!(s.max_concurrent, 5);
        assert_eq!(s.fragments, 8);
        assert_eq!(s.auto_retries, 2);
        assert!(s.use_archive);
        assert!(s.auto_update_app);
    }

    #[test]
    fn normalizes_ranges() {
        let s = Settings {
            max_concurrent: 0,
            fragments: 100,
            auto_retries: 9,
            rate_limit: Some("  ".into()),
            ..Default::default()
        }
        .normalized();
        assert_eq!(s.max_concurrent, 1);
        assert_eq!(s.fragments, 32);
        assert_eq!(s.auto_retries, 5);
        assert_eq!(s.rate_limit, None);
    }
```

- [ ] **Step 2: Run the tests to confirm they fail**

Run: `cargo test --lib settings::`
Expected: compile error `no field 'auto_retries' on type 'Settings'`.

- [ ] **Step 3: Implement the backend setting**

In the `Settings` struct, after `pub rate_limit: Option<String>,`:

```rust
    /// Automatic retries for a failed download, run from the back of the queue.
    pub auto_retries: u32,
```

In `Default for Settings`, after `rate_limit: None,`:

```rust
            auto_retries: 2,
```

In `normalized`, after the `aria2_connections` clamp:

```rust
        self.auto_retries = self.auto_retries.min(5);
```

- [ ] **Step 4: Run the tests to confirm they pass**

Run: `cargo test --lib settings::`
Expected: `test result: ok. 2 passed`.

- [ ] **Step 5: Add the setting to the UI**

In `src/lib/types.ts`, in `interface Settings`, after `rateLimit: string | null;`:

```ts
  autoRetries: number;
```

In `src/features/settings/SettingsScreen.tsx`, insert this `FieldRow` after the "Speed limit" `FieldRow` (before `</Section>` closing the Downloads section):

```tsx
        <FieldRow
          label="Automatic retries"
          hint="Failed downloads go to the back of the queue and retry in a slower, safer mode"
        >
          <Stepper
            value={settings.autoRetries}
            min={0}
            max={5}
            onChange={(autoRetries) => set({ autoRetries })}
          />
        </FieldRow>
```

- [ ] **Step 6: Typecheck and lint**

Run (repo root): `npx prettier --write src/lib/types.ts src/features/settings/SettingsScreen.tsx; npm run typecheck; npm run lint`
Expected: no errors.

- [ ] **Step 7: Commit**

```powershell
git add src-tauri/src/settings.rs src/lib/types.ts src/features/settings/SettingsScreen.tsx
git commit -m "Add the automatic retries setting"
```

---

### Task 4: Slow-mode yt-dlp arguments

**Files:**
- Modify: `src-tauri/src/args.rs`
- Modify: `src-tauri/tests/live.rs:79-90`
- Modify: `src-tauri/src/queue.rs:615-626` (the `ArgsContext` literal in `execute`)

**Interfaces:**
- Produces: `ArgsContext.slow: bool`. When true, `build_args` emits `-N 1`, never adds aria2c, and adds the slow-mode flags from Global Constraints.

- [ ] **Step 1: Write the failing test**

In `src-tauri/src/args.rs` tests, add `slow: false,` as the last field of the `ArgsContext` literal in `fn ctx` (after `print_file: &p.print,`), then add this test after `everything_profile_args`:

```rust
    #[test]
    fn slow_mode_uses_one_gentle_connection() {
        let i = info("video_basic.json");
        let opts = DownloadOptions::default();
        let p = plan(&i, &opts).unwrap();
        let paths = paths();
        let mut c = ctx(&paths, true);
        c.slow = true;
        let args = build_args(&c, &p, &opts);
        assert!(has_pair(&args, "-N", "1"));
        assert!(!args.contains(&"--downloader".to_string()));
        assert!(has_pair(&args, "--http-chunk-size", "10M"));
        assert!(has_pair(&args, "--retries", "20"));
        assert!(has_pair(&args, "--fragment-retries", "20"));
        assert!(has_pair(&args, "--retry-sleep", "exp=1:30"));
        assert!(has_pair(&args, "--retry-sleep", "fragment:exp=1:30"));
        assert!(has_pair(&args, "--sleep-requests", "1"));

        let normal = build_args(&ctx(&paths, false), &p, &opts);
        assert!(has_pair(&normal, "-N", "8"));
        assert!(!normal.contains(&"--http-chunk-size".to_string()));
    }
```

- [ ] **Step 2: Run the test to confirm it fails**

Run: `cargo test --lib args::`
Expected: compile error `struct 'ArgsContext<'_>' has no field named 'slow'`.

- [ ] **Step 3: Implement**

In `ArgsContext`, after `pub print_file: &'a Path,`:

```rust
    /// Gentler settings for retries and while YouTube is rate-limiting: one connection, no aria2c.
    pub slow: bool,
```

In `build_args`, replace:

```rust
    push(&["-N", &ctx.fragments.max(1).to_string()]);
    if let Some(n) = ctx.aria2_connections {
```

with:

```rust
    let fragments = if ctx.slow { 1 } else { ctx.fragments.max(1) };
    push(&["-N", &fragments.to_string()]);
    if ctx.slow {
        push(&[
            "--http-chunk-size",
            "10M",
            "--retries",
            "20",
            "--fragment-retries",
            "20",
            "--retry-sleep",
            "exp=1:30",
            "--retry-sleep",
            "fragment:exp=1:30",
            "--sleep-requests",
            "1",
        ]);
    }
    if let Some(n) = ctx.aria2_connections.filter(|_| !ctx.slow) {
```

In `src-tauri/tests/live.rs`, add `slow: false,` after `print_file: &print_file,` in the `ArgsContext` literal.

In `src-tauri/src/queue.rs` `execute`, add `slow: false,` after `print_file: &print_file,` in the `ArgsContext` literal (Task 6 changes it to the real value).

- [ ] **Step 4: Run the tests to confirm they pass**

Run: `cargo test --lib --tests`
Expected: all tests pass (the `live.rs` tests are `#[ignore]`d and show as ignored).

- [ ] **Step 5: Commit**

```powershell
git add src-tauri/src/args.rs src-tauri/tests/live.rs src-tauri/src/queue.rs
git commit -m "Add slow-mode yt-dlp arguments"
```

---

### Task 5: Queue order and delayed starts

Jobs get a `queue_seq` run order and an optional `retry_at`. The scheduler starts ready jobs in order, respects the backoff limit, and wakes itself when a delay or cooldown ends. Nothing sets `retry_at` or changes the backoff yet; Task 6 does that.

**Files:**
- Modify: `src-tauri/src/queue.rs`

**Interfaces:**
- Consumes: `retry::{Backoff, FailureKind, Waiting, pick_ready, next_wake}` from Tasks 1–2.
- Produces: `Job` fields `queue_seq: u64`, `retries: u32`, `retry_limit: u32`, `slow_mode: bool`, `retry_at: Option<i64>`, `failure: Option<FailureKind>` (serialized camelCase: `queueSeq`, `retries`, `retryLimit`, `slowMode`, `retryAt`, `failure`). `Inner.next_seq: u64`, `Inner.backoff: Backoff`. `Queue::take_seq(&self) -> u64`.

- [ ] **Step 1: Import the retry module**

In `src-tauri/src/queue.rs`, after `use crate::recommend::{self, Plan, StreamPlan};` add:

```rust
use crate::retry::{self, Backoff, FailureKind, Waiting};
```

- [ ] **Step 2: Add the job fields**

In `pub struct Job`, after `pub finished_at: Option<i64>,`:

```rust
    /// Run order among queued jobs; an automatic retry gets a new, higher number.
    pub queue_seq: u64,
    /// Automatic retries used so far.
    pub retries: u32,
    pub retry_limit: u32,
    pub slow_mode: bool,
    /// Epoch seconds before which an automatic retry won't start.
    pub retry_at: Option<i64>,
    pub failure: Option<FailureKind>,
```

Change `fn new(id: u64, n: NewJob) -> Self` to `fn new(id: u64, seq: u64, n: NewJob) -> Self`, and after `finished_at: None,` in its body add:

```rust
            queue_seq: seq,
            retries: 0,
            retry_limit: 0,
            slow_mode: false,
            retry_at: None,
            failure: None,
```

In `reset_for_run`, after `self.finished_at = None;` add:

```rust
        self.retry_at = None;
```

- [ ] **Step 3: Add the sequence counter and backoff state**

In `struct Inner`, after `next_id: u64,`:

```rust
    next_seq: u64,
    backoff: Backoff,
```

In `Queue::new`, change the `Inner` literal to:

```rust
            inner: Mutex::new(Inner {
                next_id: 1,
                next_seq: 1,
                ..Default::default()
            }),
```

and replace the scheduler loop:

```rust
        tauri::async_runtime::spawn(async move {
            loop {
                runner.schedule();
                runner.wake.notified().await;
            }
        });
```

with:

```rust
        tauri::async_runtime::spawn(async move {
            loop {
                match runner.schedule() {
                    Some(wait) => {
                        let _ = tokio::time::timeout(wait, runner.wake.notified()).await;
                    }
                    None => runner.wake.notified().await,
                }
            }
        });
```

After the `wake_signal` method, add:

```rust
    fn take_seq(&self) -> u64 {
        let mut inner = self.inner.lock().unwrap();
        let seq = inner.next_seq;
        inner.next_seq += 1;
        seq
    }
```

- [ ] **Step 4: Number new jobs**

In `add`, replace:

```rust
                    let id = inner.next_id;
                    inner.next_id += 1;
                    let job = Job::new(id, n);
```

with:

```rust
                    let id = inner.next_id;
                    inner.next_id += 1;
                    let seq = inner.next_seq;
                    inner.next_seq += 1;
                    let job = Job::new(id, seq, n);
```

- [ ] **Step 5: Send manual retries to the back of the queue**

Replace `resume` with:

```rust
    pub fn resume(&self, id: u64) {
        let seq = self.take_seq();
        self.update(id, |j| {
            if matches!(j.status, JobStatus::Paused | JobStatus::Failed | JobStatus::Cancelled) {
                let keep = j.status == JobStatus::Paused;
                if !keep {
                    j.queue_seq = seq;
                    j.retries = 0;
                    j.retry_limit = 0;
                    j.slow_mode = false;
                    j.failure = None;
                }
                j.reset_for_run(keep);
            }
        });
        self.wake.notify_one();
    }
```

- [ ] **Step 6: Schedule in queue order with delays and backoff**

Replace the whole `schedule` method with:

```rust
    /// Starts whatever can run now and returns how long until a delayed retry or cooldown ends.
    fn schedule(self: &Arc<Self>) -> Option<Duration> {
        let max = self.store.settings().map(|s| s.max_concurrent).unwrap_or(3) as usize;
        let now = util::now_secs();
        let (to_start, wake_in) = {
            let mut inner = self.inner.lock().unwrap();
            let waiting: Vec<Waiting> = inner
                .jobs
                .iter()
                .filter(|j| j.status == JobStatus::Queued)
                .map(|j| Waiting { id: j.id, seq: j.queue_seq, retry_at: j.retry_at })
                .collect();
            let limit = inner.backoff.limit(max, now);
            let starts = retry::pick_ready(&waiting, now, inner.controls.len(), limit);
            for &id in &starts {
                inner.controls.insert(
                    id,
                    Control {
                        pid: None,
                        stop: None,
                        remove_after: false,
                        wake: Arc::new(Notify::new()),
                    },
                );
                if let Some(j) = inner.jobs.iter_mut().find(|j| j.id == id) {
                    j.status = JobStatus::Probing;
                    j.stage = "Fetching video info".into();
                    j.started_at = Some(now);
                    j.retry_at = None;
                }
            }
            (starts, retry::next_wake(&waiting, inner.backoff.cooldown_until, now))
        };
        for id in to_start {
            let q = self.clone();
            tauri::async_runtime::spawn(async move { q.run_job(id).await });
        }
        wake_in.map(|secs| Duration::from_secs(secs.max(1) as u64))
    }
```

- [ ] **Step 7: Build and test**

Run: `cargo test --lib --tests`
Expected: all tests pass and no warnings about unused imports or fields. (`Backoff` is used by `Inner`; `FailureKind` by `Job`.)

- [ ] **Step 8: Commit**

```powershell
git add src-tauri/src/queue.rs
git commit -m "Run queued jobs in queue order and support delayed starts"
```

---

### Task 6: Automatic retries, slow mode and backoff in the queue

**Files:**
- Modify: `src-tauri/src/queue.rs`
- Modify: `src-tauri/src/commands.rs`
- Modify: `src-tauri/src/lib.rs` (invoke handler list)
- Modify: `README.md` (project layout)

**Interfaces:**
- Consumes: `retry::{classify, plan_retry, Backoff}`, `ArgsContext.slow`, `Settings.auto_retries`, Task 5's job fields and `take_seq`.
- Produces: `Queue::backoff(&self) -> Backoff`; event `queue://backoff` with payload `Backoff`; command `queue_backoff` returning `Backoff`; free fn `prepare_temp_dir(dir: &Path, aria2: bool) -> std::io::Result<()>`.

- [ ] **Step 1: Write the failing temp-folder test**

In the `tests` module at the bottom of `src-tauri/src/queue.rs`, add:

```rust
    #[test]
    fn switching_away_from_aria2_clears_partials() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("job-1");
        prepare_temp_dir(&dir, true).unwrap();
        std::fs::write(dir.join("a.f401.mp4"), b"partial").unwrap();
        prepare_temp_dir(&dir, true).unwrap();
        assert!(dir.join("a.f401.mp4").exists());

        prepare_temp_dir(&dir, false).unwrap();
        assert!(dir.is_dir());
        assert!(!dir.join("a.f401.mp4").exists());

        std::fs::write(dir.join("a.f401.mp4.part"), b"partial").unwrap();
        prepare_temp_dir(&dir, false).unwrap();
        assert!(dir.join("a.f401.mp4.part").exists());
    }
```

- [ ] **Step 2: Run it to confirm it fails**

Run: `cargo test --lib queue::`
Expected: compile error `cannot find function 'prepare_temp_dir'`.

- [ ] **Step 3: Implement `prepare_temp_dir`**

In `src-tauri/src/queue.rs`, add a constant after `THROTTLE_AFTER`:

```rust
const ARIA2_MARKER: &str = ".aria2-used";
```

Add this function directly above `#[derive(Debug, Clone, PartialEq)] pub struct Snapshot`:

```rust
/// aria2c and yt-dlp's own downloader leave incompatible partial files, so a run that
/// stops using aria2c starts from an empty temp folder.
fn prepare_temp_dir(dir: &Path, aria2: bool) -> std::io::Result<()> {
    let marker = dir.join(ARIA2_MARKER);
    if !aria2 && marker.exists() {
        std::fs::remove_dir_all(dir)?;
    }
    std::fs::create_dir_all(dir)?;
    if aria2 {
        std::fs::write(&marker, b"")?;
    }
    Ok(())
}
```

Run: `cargo test --lib queue::`
Expected: all `queue::` tests pass.

- [ ] **Step 4: Use slow mode and the temp-folder prep in `execute`**

In `execute`, replace:

```rust
        let temp_dir = self.paths.job_temp_dir(id);
        std::fs::create_dir_all(&temp_dir)?;
        let print_file = temp_dir.join("filepath.txt");
```

with:

```rust
        let temp_dir = self.paths.job_temp_dir(id);
        let print_file = temp_dir.join("filepath.txt");
```

Replace:

```rust
        let mut aria2 = (settings.use_aria2 && self.tools.locate(ToolId::Aria2).is_some()).then_some(settings.aria2_connections);
```

with:

```rust
        let slow = job.slow_mode || self.inner.lock().unwrap().backoff.slow;
        let mut aria2 =
            (!slow && settings.use_aria2 && self.tools.locate(ToolId::Aria2).is_some()).then_some(settings.aria2_connections);
```

In the `self.update(id, |j| { ... })` at the top of the `for _attempt in 0..3` loop, after `j.stage = "Starting download".into();` add:

```rust
                j.slow_mode = slow;
```

Replace:

```rust
            let _ = std::fs::remove_file(&print_file);
```

with:

```rust
            prepare_temp_dir(&temp_dir, aria2.is_some())?;
            let _ = std::fs::remove_file(&print_file);
```

In the `ArgsContext` literal, change `slow: false,` to `slow,`.

- [ ] **Step 5: Clear the old error on success**

In `finish_success`, inside `self.update(id, |j| { ... })`, after `j.throttled = false;` add:

```rust
            j.error = None;
            j.failure = None;
```

- [ ] **Step 6: Add backoff accessors**

After `take_seq`, add:

```rust
    pub fn backoff(&self) -> Backoff {
        self.inner.lock().unwrap().backoff.clone()
    }

    fn update_backoff(&self, f: impl FnOnce(&mut Backoff)) {
        let changed = {
            let mut inner = self.inner.lock().unwrap();
            let before = inner.backoff.clone();
            f(&mut inner.backoff);
            (inner.backoff != before).then(|| inner.backoff.clone())
        };
        if let Some(b) = changed {
            let _ = self.app.emit("queue://backoff", &b);
        }
    }
```

- [ ] **Step 7: Requeue retryable failures**

In `run_job`, replace these two match arms:

```rust
            (None, Ok(())) => {}
            (None, Err(e)) => {
                let msg = format!("{e:#}");
                log::warn!("job {id} failed: {msg}");
                self.update(id, |j| {
                    j.status = JobStatus::Failed;
                    j.stage = "Failed".into();
                    j.error = Some(msg);
                    j.speed = None;
                    j.eta = None;
                    j.finished_at = Some(now);
                });
            }
```

with:

```rust
            (None, Ok(())) => {
                if self.list().iter().any(|j| j.id == id && j.status == JobStatus::Completed && !j.skipped) {
                    self.update_backoff(Backoff::on_success);
                }
            }
            (None, Err(e)) => self.handle_failure(id, format!("{e:#}"), now),
```

Add this method right after `run_job`:

```rust
    fn handle_failure(&self, id: u64, msg: String, now: i64) {
        log::warn!("job {id} failed: {msg}");
        let kind = retry::classify(&msg);
        if kind == FailureKind::RateLimited {
            self.update_backoff(|b| b.on_rate_limited(now));
        }
        let max = self.store.settings().map(|s| s.auto_retries).unwrap_or(0);
        let Some(job) = self.list().into_iter().find(|j| j.id == id) else {
            return;
        };
        match retry::plan_retry(kind, job.retries, max) {
            Some(plan) => {
                if plan.clean {
                    let _ = std::fs::remove_dir_all(self.paths.job_temp_dir(id));
                }
                self.probes.invalidate(&job.url);
                let seq = self.take_seq();
                let attempt = job.retries + 1;
                self.log(
                    id,
                    format!("Failed ({kind:?}); retrying automatically in {}s ({attempt} of {})", plan.delay, plan.limit),
                );
                self.update(id, |j| {
                    j.status = JobStatus::Queued;
                    j.stage = format!("Waiting to retry ({attempt} of {})", plan.limit);
                    j.error = Some(msg);
                    j.failure = Some(kind);
                    j.retries = attempt;
                    j.retry_limit = plan.limit;
                    j.slow_mode |= plan.slow;
                    j.retry_at = Some(now + plan.delay);
                    j.queue_seq = seq;
                    j.speed = None;
                    j.eta = None;
                    j.throttled = false;
                });
            }
            None => {
                self.update(id, |j| {
                    j.status = JobStatus::Failed;
                    j.stage = "Failed".into();
                    j.error = Some(msg);
                    j.failure = Some(kind);
                    j.speed = None;
                    j.eta = None;
                    j.finished_at = Some(now);
                });
            }
        }
    }
```

- [ ] **Step 8: Expose the backoff state to the UI**

In `src-tauri/src/commands.rs`, after `use crate::recommend::{self, Plan};` add:

```rust
use crate::retry::Backoff;
```

After the `job_log` command, add:

```rust
#[tauri::command]
pub fn queue_backoff(state: State<'_, AppState>) -> Backoff {
    state.queue.backoff()
}
```

In `src-tauri/src/lib.rs`, in `tauri::generate_handler![...]`, after `commands::job_log,` add:

```rust
            commands::queue_backoff,
```

In `README.md`, under "Project layout", after the `queue.rs`, `progress.rs` line, add:

```markdown
  - `retry.rs`: failure classification, automatic retries and rate-limit backoff.
```

- [ ] **Step 9: Build and test**

Run: `cargo test --lib --tests`
Expected: all tests pass, no warnings.

- [ ] **Step 10: Commit**

```powershell
git add src-tauri/src/queue.rs src-tauri/src/commands.rs src-tauri/src/lib.rs README.md
git commit -m "Retry failed downloads automatically and back off on rate limits"
```

---

### Task 7: Frontend types, state and retry text helpers

**Files:**
- Modify: `src/lib/types.ts`
- Modify: `src/lib/ipc.ts`
- Modify: `src/store/app.ts`
- Create: `src/lib/retry.ts`
- Test: `src/lib/retry.test.ts`

**Interfaces:**
- Consumes: Task 5/6 serialized fields and the `queue_backoff` command / `queue://backoff` event.
- Produces:
  - `type FailureKind`, `interface Backoff { cooldownUntil: number | null; slow: boolean }`, and the new `Job` fields.
  - `api.queueBackoff(): Promise<Backoff>` and `events.onBackoff(cb)`.
  - `useApp` state `backoff: Backoff | null`.
  - `retryLabel(job): string | null`, `retryWaitText(job, now): string | null`, `backoffMessage(backoff, now): string | null`.

- [ ] **Step 1: Add the types**

In `src/lib/types.ts`, after the `JobStatus` type, add:

```ts
export type FailureKind =
  | "rateLimited"
  | "network"
  | "postProcess"
  | "permanent"
  | "local"
  | "unknown";
```

In `interface Job`, after `finishedAt: number | null;`, add:

```ts
  /** Run order among queued jobs; automatic retries move to the back. */
  queueSeq: number;
  retries: number;
  retryLimit: number;
  slowMode: boolean;
  /** Epoch seconds before which an automatic retry won't start. */
  retryAt: number | null;
  failure: FailureKind | null;
```

After `interface Job`, add:

```ts
export interface Backoff {
  /** Epoch seconds until which no new downloads start. */
  cooldownUntil: number | null;
  /** One download at a time, in slow mode, until a few succeed. */
  slow: boolean;
}
```

- [ ] **Step 2: Write the failing helper tests**

Create `src/lib/retry.test.ts`:

```ts
import { describe, expect, it } from "vitest";
import { backoffMessage, retryLabel, retryWaitText } from "./retry";

describe("retryLabel", () => {
  it("is empty until a job has been retried", () => {
    expect(
      retryLabel({ status: "downloading", retries: 0, retryLimit: 0, slowMode: false }),
    ).toBeNull();
  });

  it("counts retries and flags slow mode", () => {
    expect(retryLabel({ status: "downloading", retries: 1, retryLimit: 2, slowMode: true })).toBe(
      "Retry 1 of 2 · slower mode",
    );
    expect(retryLabel({ status: "queued", retries: 1, retryLimit: 1, slowMode: false })).toBe(
      "Retry 1 of 1",
    );
  });

  it("says when Tubu gave up", () => {
    expect(retryLabel({ status: "failed", retries: 2, retryLimit: 2, slowMode: true })).toBe(
      "Gave up after 2 retries",
    );
    expect(retryLabel({ status: "failed", retries: 1, retryLimit: 1, slowMode: false })).toBe(
      "Gave up after 1 retry",
    );
  });

  it("disappears once the download completes", () => {
    expect(
      retryLabel({ status: "completed", retries: 1, retryLimit: 2, slowMode: true }),
    ).toBeNull();
  });
});

describe("retryWaitText", () => {
  it("counts down to the retry", () => {
    expect(retryWaitText({ status: "queued", retryAt: 1090 }, 1000)).toBe("Retrying in 1m 30s");
  });

  it("waits for a slot once the delay has passed", () => {
    expect(retryWaitText({ status: "queued", retryAt: 1000 }, 1000)).toBe(
      "Waiting for a free slot",
    );
  });

  it("is empty for jobs that aren't waiting to retry", () => {
    expect(retryWaitText({ status: "queued", retryAt: null }, 1000)).toBeNull();
    expect(retryWaitText({ status: "downloading", retryAt: 1090 }, 1000)).toBeNull();
  });
});

describe("backoffMessage", () => {
  it("is empty when the queue runs normally", () => {
    expect(backoffMessage(null, 0)).toBeNull();
    expect(backoffMessage({ cooldownUntil: null, slow: false }, 0)).toBeNull();
  });

  it("counts down the cooldown", () => {
    expect(backoffMessage({ cooldownUntil: 1105, slow: true }, 1000)).toBe(
      "YouTube is rate-limiting downloads. Resuming in 1m 45s, then one at a time in slower mode.",
    );
  });

  it("explains slow mode after the cooldown", () => {
    expect(backoffMessage({ cooldownUntil: 900, slow: true }, 1000)).toBe(
      "YouTube was rate-limiting downloads, so they run one at a time in slower mode until a few succeed.",
    );
  });
});
```

- [ ] **Step 3: Run the tests to confirm they fail**

Run: `npx vitest run src/lib/retry.test.ts`
Expected: FAIL with `Failed to resolve import "./retry"`.

- [ ] **Step 4: Implement the helpers**

Create `src/lib/retry.ts`:

```ts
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
```

- [ ] **Step 5: Run the tests to confirm they pass**

Run: `npx vitest run src/lib/retry.test.ts`
Expected: `10 passed`.

- [ ] **Step 6: Wire up IPC and the store**

In `src/lib/ipc.ts`, add `Backoff,` to the type import list (alphabetically after `AppUpdateProgress,`). In `api`, after `jobLog: ...,` add:

```ts
  queueBackoff: () => invoke<Backoff>("queue_backoff"),
```

In `events`, after `onJobRemoved`, add:

```ts
  onBackoff: (cb: (b: Backoff) => void): Promise<UnlistenFn> =>
    listen<Backoff>("queue://backoff", (e) => cb(e.payload)),
```

In `src/store/app.ts`:

- Change the type import to `import type { AppInfo, Backoff, Job, Preset, Settings, ToolId, ToolProgress, ToolStatus } from "@/lib/types";`.
- In `interface AppState`, after `jobs: Job[];` add `backoff: Backoff | null;`.
- In the initial state, after `jobs: [],` add `backoff: null,`.
- In `init`'s first `Promise.all`, after the `events.onJobRemoved(...)` line, add `events.onBackoff((backoff) => set({ backoff })),`.
- Replace the second `Promise.all` and the `set` call after it with:

```ts
      const [info, settings, tools, jobs, presets, backoff] = await Promise.all([
        api.appInfo(),
        api.getSettings(),
        api.toolsStatus(),
        api.listJobs(),
        api.listPresets(),
        api.queueBackoff(),
      ]);
      set({ info, settings, tools, jobs, presets, backoff, ready: true });
```

- [ ] **Step 7: Format, typecheck, lint, test**

Run: `npx prettier --write src/lib/types.ts src/lib/ipc.ts src/store/app.ts src/lib/retry.ts src/lib/retry.test.ts; npm run typecheck; npm run lint; npm test`
Expected: no errors; all vitest suites pass.

- [ ] **Step 8: Commit**

```powershell
git add src/lib/types.ts src/lib/ipc.ts src/store/app.ts src/lib/retry.ts src/lib/retry.test.ts
git commit -m "Add retry state and text helpers to the frontend"
```

---

### Task 8: Downloads screen

**Files:**
- Modify: `src/features/downloads/DownloadsScreen.tsx`

**Interfaces:**
- Consumes: `retryLabel`, `retryWaitText`, `backoffMessage` (Task 7), `useApp` `backoff` state, `Job.queueSeq`/`retryAt`/`retries`.

- [ ] **Step 1: Imports and the ticking clock**

Add this import after the `@/lib/options` import:

```ts
import { backoffMessage, retryLabel, retryWaitText } from "@/lib/retry";
```

Add this hook after the `run` helper:

```tsx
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
```

- [ ] **Step 2: Sort by queue order**

In `sortJobs`, replace `return a.id - b.id;` with:

```ts
    return a.queueSeq - b.queueSeq;
```

- [ ] **Step 3: Status badge for a queued retry**

In `statusBadge`, replace:

```tsx
    case "queued":
      return <Badge variant="secondary">Queued</Badge>;
```

with:

```tsx
    case "queued":
      return <Badge variant="secondary">{job.retries > 0 ? "Retry queued" : "Queued"}</Badge>;
```

- [ ] **Step 4: Retry badge, countdown and error in `JobRow`**

Change the signature to:

```tsx
function JobRow({ job, now, onLog }: { job: Job; now: number; onLog: (job: Job) => void }) {
```

After `const processing = job.status === "processing";` add:

```tsx
  const retry = retryLabel(job);
  const waitText = retryWaitText(job, now);
```

In the header badges (`<div className="flex shrink-0 items-center gap-1.5">`), insert before `{job.throttled && (`:

```tsx
            {retry && (
              <Badge variant="outline">
                <RotateCcw />
                {retry}
              </Badge>
            )}
```

In the detail line, replace:

```tsx
          {active && <span className="font-medium text-foreground/80">{job.stage}</span>}
          {job.status === "failed" && job.error && (
```

with:

```tsx
          {active && <span className="font-medium text-foreground/80">{job.stage}</span>}
          {waitText && <span className="font-medium text-foreground/80">{waitText}</span>}
          {(job.status === "failed" || waitText) && job.error && (
```

- [ ] **Step 5: Banner and clock in `DownloadsScreen`**

After `const [logJob, setLogJob] = React.useState<Job | null>(null);` add:

```tsx
  const backoff = useApp((s) => s.backoff);
  const counting =
    !!backoff?.slow || jobs.some((j) => j.status === "queued" && j.retryAt != null);
  const now = useNowSecs(counting);
  const banner = backoffMessage(backoff, now);
```

Directly after the `<>` that opens the non-empty branch (before `<div className="mb-5 grid grid-cols-4 gap-3">`), add:

```tsx
          {banner && (
            <div className="mb-4 flex items-center gap-2 rounded-xl border border-warning/30 bg-warning/10 px-4 py-2.5 text-sm">
              <Snail className="size-4 shrink-0 text-warning" />
              {banner}
            </div>
          )}
```

Change the row render to pass the clock:

```tsx
                <JobRow key={j.id} job={j} now={now} onLog={setLogJob} />
```

- [ ] **Step 6: Format, typecheck, lint, test, build**

Run: `npx prettier --write src/features/downloads/DownloadsScreen.tsx; npm run typecheck; npm run lint; npm test; npm run build`
Expected: no errors.

- [ ] **Step 7: Commit**

```powershell
git add src/features/downloads/DownloadsScreen.tsx
git commit -m "Show automatic retries and rate-limit backoff on the Downloads screen"
```

---

### Task 9: Full verification and manual check

**Files:** none (fix-ups only if something fails)

- [ ] **Step 1: Run every CI check locally**

Run (repo root): `npm run lint; npm run typecheck; npm test; npm run build`
Run (in `src-tauri`): `cargo test --lib --tests`
Expected: all succeed. `live.rs` tests show as ignored.

- [ ] **Step 2: Manual check in the dev app**

Run: `npm run tauri dev`

1. Settings: "Automatic retries" shows 2. Change it to 3, restart the app, and confirm it's still 3. Set it back to 2.
2. Start a long download (a 4K video of 20+ minutes). While it downloads, turn off the network adapter (Wi-Fi off) until yt-dlp gives up. The card should change to "Retry queued", show a "Retry 1 of 2 · slower mode" badge, count down "Retrying in 29s"…, and show the previous error.
3. Turn the network back on. When the retry starts, open the job's Log: the newest `$ yt-dlp` line contains `-N 1`, `--http-chunk-size 10M` and no `--downloader aria2c`. The download completes and the badge disappears.
4. Paste an unavailable video (for example a private video URL). It fails once with no retry badge.
5. Click Retry on a failed job: it moves to the end of the queued jobs and its retry badge is gone.

The rate-limit banner can't be triggered on demand; it's covered by the `retry::` unit tests.

- [ ] **Step 3: Commit any fixes**

If steps 1–2 needed fixes, commit them with a message describing the fix.

---

### Task 10: Release 0.3.0

**Files:**
- Modify: `package.json`, `package-lock.json`, `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock`, `src-tauri/tauri.conf.json`

- [ ] **Step 1: Bump the version**

Run (repo root): `npm version 0.3.0 --no-git-tag-version`
This updates `package.json` and both version fields in `package-lock.json`.

In `src-tauri/Cargo.toml`, change `version = "0.2.0"` to `version = "0.3.0"`.
In `src-tauri/tauri.conf.json`, change `"version": "0.2.0"` to `"version": "0.3.0"`.

Run (in `src-tauri`): `cargo check`
This updates the `tubu` entry in `Cargo.lock`.

- [ ] **Step 2: Verify the diff**

Run: `git diff --stat`
Expected: exactly the five files above, matching the 0.2.0 release commit (`git show --stat f40bbaa`): 6 insertions and 6 deletions.

- [ ] **Step 3: Commit**

```powershell
git add package.json package-lock.json src-tauri/Cargo.toml src-tauri/Cargo.lock src-tauri/tauri.conf.json
git commit -m "Release 0.3.0"
```

- [ ] **Step 4: Push and tag (ask the user first)**

These steps publish to GitHub. Confirm with the user before running them.

```powershell
git push origin main
git tag v0.3.0
git push origin v0.3.0
```

- [ ] **Step 5: Wait for the build**

Run: `gh run list --workflow Build --limit 3`, then `gh run watch <run-id>` for the `v0.3.0` run.
Expected: "Lint & test" and all three builds succeed.

Run: `gh release view v0.3.0 --json isDraft,assets --jq '.isDraft, .assets[].name'`
Expected: `true`, and the assets include `latest.json`, `latest-portable.json`, `Tubu_0.3.0_x64_portable.zip` and the installers. If `latest.json` is missing, the `TAURI_SIGNING_PRIVATE_KEY` secret isn't set; stop and tell the user, because installed copies won't update without it.

- [ ] **Step 6: Publish the release (ask the user first)**

Installed copies check `releases/latest`, which ignores drafts. Publishing is what delivers the update.

Run: `gh release edit v0.3.0 --draft=false --latest`

Verify: `(Invoke-RestMethod https://github.com/Dayne-Wilkinson/tubu/releases/latest/download/latest.json).version`
Expected: `0.3.0`.
