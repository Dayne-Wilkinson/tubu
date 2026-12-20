# Automatic retries for failed downloads

**Status:** approved design, 2026-12-20
**Release:** ships as Tubu 0.3.0

## Problem

Downloads fail with HTTP 429 / "Sign in to confirm you're not a bot", network or fragment errors, and aria2c errors. Today a failed job stays failed until the user clicks Retry. Default settings open a lot of connections to YouTube at once (3 jobs x 16 aria2c connections or 8 fragments), which is the likely trigger for rate limits and dropped connections.

What already exists, and stays:

- `Queue::execute` retries up to 3 times inside one run: it drops aria2c when the error mentions aria2c, and re-probes once on 403 / "expired" / "Requested format is not available". These immediate fixes don't count as automatic retries.
- Manual Retry and "Retry failed" call `Queue::resume`.
- The "Throttled" badge (under 150 KB/s for 8s) is display-only.

## Goals

- Retry failed downloads automatically, at the end of the queue, up to a user-set number of times.
- Work out why a download failed and only retry when it might help.
- Retry in a slower, gentler mode.
- When YouTube rate-limits, slow the whole queue down, not just the job that failed.

Non-goals: per-failure-kind settings, persisting the queue across restarts, auto-updating yt-dlp on extractor errors.

## Failure classes

A new `src-tauri/src/retry.rs` classifies the final error message (the `format!("{e:#}")` string `run_job` already builds) by case-insensitive substring. Checks run in this order and the first match wins:

| Kind | Matches (lowercased) | Retry? |
|---|---|---|
| `Local` | no space left, errno 28, disk full, permission denied, errno 13, access is denied, read-only file system, can't create, couldn't start yt-dlp, is not installed | No |
| `Permanent` | video unavailable, private video, this video is private, members-only, join this channel, not available in your country, geo restrict, unsupported url, copyright, removed by the uploader, has been terminated, this live event will begin, premieres in, confirm your age, requested format is not available, not a valid url | No |
| `RateLimited` | http error 429, too many requests, not a bot, rate-limit, rate limit | Yes, slow mode, plus queue backoff |
| `PostProcess` | postprocessing, conversion failed, error opening output, merging of formats | Once, from a clean temp folder, normal speed |
| `Network` | timed out, timeout, connection reset, connection aborted, connection refused, remote end closed, incompleteread, incomplete read, giving up after, unable to continue, fragment, unable to download video data, http error 5, http error 403, name resolution, getaddrinfo, network is unreachable, ssl, eof occurred, aria2c, did not get any data | Yes, slow mode |
| `Unknown` | anything else | Yes, slow mode |

"Confirm your age" is checked (as `Permanent`) before "not a bot" (as `RateLimited`) because both start with "Sign in to confirm".

## Retry policy

`plan_retry(kind, retries_done, max_retries) -> Option<RetryPlan>`:

- `Permanent` and `Local` never retry.
- `PostProcess` allows `min(1, max_retries)` retries, with `clean = true` and `slow = false`.
- All other kinds allow `max_retries` retries, with `slow = true`.
- Delay before the retry can start: 30s x 4^retries_done, capped at 600s (30s, 2m, 8m, 10m, 10m).
- Returns `None` once `retries_done >= limit`.

When a retry is planned, the job:

- goes back to `Queued`, with stage "Waiting to retry (N of L)";
- gets a new `queue_seq` (end of the queue) and `retry_at = now + delay`;
- keeps its error message and records `failure = kind`, `retries = N`, `retry_limit = L`, `slow_mode = true` if the plan says so;
- has its cached probe invalidated, so the retry fetches fresh stream links;
- has its temp folder deleted first if `clean`.

When no retry is planned, the job fails as today and also records `failure = kind`.

Manual Retry of a failed or cancelled job resets `retries`, `slow_mode` and `failure` and puts the job at the end of the queue. Resuming a paused job keeps its place and its retry state, and clears `retry_at`.

## Queue order and timing

- Each job gets `queue_seq` from a counter when it's added. The scheduler starts ready queued jobs in `queue_seq` order. A queued job is ready when `retry_at` is unset or has passed.
- The scheduler loop wakes on the existing `Notify`, or after a timeout equal to the soonest future `retry_at` / cooldown end, so delayed jobs start without another event.
- The Downloads screen sorts unfinished jobs by `queueSeq`, so the list order matches the run order.

## Queue-wide backoff

A `Backoff` state lives in the queue's `Inner`:

- **On a rate-limit failure:** slow mode turns on and the success streak resets. If no cooldown is running, the strike count goes up by one and a cooldown starts: 120s x 2^(strikes-1), capped at 900s (2, 4, 8, 15 minutes). A rate limit that arrives during a cooldown doesn't add a strike, so several jobs failing together count once.
- **Concurrency limit:** 0 during a cooldown, 1 while slow, otherwise `max_concurrent`. Downloads already running are left alone.
- **While slow:** every job that starts runs in slow mode.
- **On a non-skipped successful download while slow:** the success streak goes up. After 3 the backoff resets to normal.
- The state is emitted as `queue://backoff` whenever it changes, and can be read with the `queue_backoff` command. The UI gets `{ cooldownUntil: number | null, slow: boolean }`.

## Slow mode

`ArgsContext` gets `slow: bool`. When it's set, `build_args`:

- uses `-N 1` and never adds the aria2c downloader;
- adds `--http-chunk-size 10M --retries 20 --fragment-retries 20 --retry-sleep exp=1:30 --retry-sleep fragment:exp=1:30 --sleep-requests 1`.

The user's speed limit still applies.

## Partial files

Before each yt-dlp run, the job's temp folder is prepared. If this run uses aria2c, the folder gets a `.aria2-used` marker. If this run doesn't use aria2c but the marker exists, the folder is deleted and recreated first. This also fixes the same mix-up in the existing aria2c fallback. Partials from yt-dlp's own downloader are kept, so large downloads resume.

## Settings

`Settings.auto_retries: u32` (`autoRetries`), default 2, clamped to 0..=5. It goes in the Settings Downloads section as "Automatic retries" with a 0-5 stepper, after "Speed limit". Setting it to 0 turns off automatic retries; rate-limit backoff still applies.

## UI

- **Job card badge:** "Retry N of L", plus " · slower mode" when `slowMode`. A job that failed after retrying shows "Gave up after N retries" instead.
- **Waiting job:** status badge "Retry queued". The detail line shows "Retrying in 1m 30s" (or "Waiting for a free slot" once the delay has passed) next to the previous error.
- **Banner** above the stat cards while backoff is slow:
  - during a cooldown: "YouTube is rate-limiting downloads. Resuming in 1m 45s, then one at a time in slower mode."
  - afterwards: "YouTube was rate-limiting downloads, so they run one at a time in slower mode until a few succeed."
- A once-a-second ticker runs only while something is counting down.

## Release

Bump 0.2.0 to 0.3.0 in `package.json`, `package-lock.json`, `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock` and `src-tauri/tauri.conf.json`. Then tag `v0.3.0` and push. CI builds a draft release; the app's updater reads `releases/latest`, so the draft has to be published before anyone gets the update.

## Testing

- Rust unit tests in `retry.rs`: classification with real yt-dlp error lines, retry plans, backoff transitions, ready-job picking and wake times.
- `args.rs` test for slow-mode arguments; `settings.rs` test for the default and clamping.
- A `queue.rs` test for temp-folder preparation, using `tempfile`.
- Vitest tests for the UI label helpers in `src/lib/retry.ts`.
- The CI checks must pass: `npm run lint`, `npm run typecheck`, `npm test`, `npm run build`, and `cargo test --lib --tests` in `src-tauri`.
