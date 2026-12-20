//! Download queue: schedules jobs up to the concurrency limit, supervises yt-dlp and
//! streams progress to the UI.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};
use tokio::io::AsyncReadExt;
use tokio::sync::{Notify, mpsc};

use crate::args::{self, ArgsContext, Input};
use crate::options::DownloadOptions;
use crate::paths::{AppPaths, sanitize_component};
use crate::probe::{self, ProbeCache, Probed, VideoInfo};
use crate::progress::{self, LineEvent, parse_line, postprocessor_label};
use crate::recommend::{self, Plan, StreamPlan};
use crate::retry::{self, Backoff, FailureKind, Waiting};
use crate::store::{NewHistory, Store};
use crate::tools::{ToolId, ToolManager};
use crate::util;

const LOG_LINES: usize = 600;
const EMIT_INTERVAL: Duration = Duration::from_millis(250);
const THROTTLE_SPEED: f64 = 150.0 * 1024.0;
const THROTTLE_RECOVER: f64 = 400.0 * 1024.0;
const THROTTLE_AFTER: Duration = Duration::from_secs(8);
const ARIA2_MARKER: &str = ".aria2-used";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum JobStatus {
    Queued,
    Probing,
    Downloading,
    Processing,
    Paused,
    Completed,
    Failed,
    Cancelled,
}

impl JobStatus {
    pub fn is_active(self) -> bool {
        matches!(self, JobStatus::Probing | JobStatus::Downloading | JobStatus::Processing)
    }
    pub fn is_finished(self) -> bool {
        matches!(self, JobStatus::Completed | JobStatus::Failed | JobStatus::Cancelled)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistRef {
    pub id: Option<String>,
    pub title: String,
    pub index: usize,
    pub total: usize,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewJob {
    pub url: String,
    pub title: Option<String>,
    pub thumbnail: Option<String>,
    pub channel: Option<String>,
    pub duration: Option<f64>,
    pub output_dir: String,
    pub options: DownloadOptions,
    pub playlist: Option<PlaylistRef>,
    #[serde(default)]
    pub force: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Job {
    pub id: u64,
    pub url: String,
    pub video_id: Option<String>,
    pub title: String,
    pub thumbnail: Option<String>,
    pub channel: Option<String>,
    pub duration: Option<f64>,
    pub output_dir: String,
    pub playlist: Option<PlaylistRef>,
    pub options: DownloadOptions,
    pub force: bool,
    pub status: JobStatus,
    pub stage: String,
    /// 0..1 across every stream in the job.
    pub progress: f64,
    pub downloaded: u64,
    pub total: Option<u64>,
    pub speed: Option<f64>,
    pub eta: Option<f64>,
    pub stream_index: usize,
    pub stream_count: usize,
    pub stream_label: Option<String>,
    pub throttled: bool,
    pub skipped: bool,
    pub error: Option<String>,
    pub warnings: Vec<String>,
    pub summary: Option<String>,
    pub output_path: Option<String>,
    pub file_size: Option<u64>,
    pub created_at: i64,
    pub started_at: Option<i64>,
    pub finished_at: Option<i64>,
    /// Run order among queued jobs; an automatic retry gets a new, higher number.
    pub queue_seq: u64,
    /// Automatic retries used so far.
    pub retries: u32,
    pub retry_limit: u32,
    pub slow_mode: bool,
    /// Epoch seconds before which an automatic retry won't start.
    pub retry_at: Option<i64>,
    pub failure: Option<FailureKind>,
}

impl Job {
    fn new(id: u64, seq: u64, n: NewJob) -> Self {
        Job {
            id,
            title: n.title.clone().filter(|t| !t.is_empty()).unwrap_or_else(|| n.url.clone()),
            url: n.url,
            video_id: None,
            thumbnail: n.thumbnail,
            channel: n.channel,
            duration: n.duration,
            output_dir: n.output_dir,
            playlist: n.playlist,
            options: n.options,
            force: n.force,
            status: JobStatus::Queued,
            stage: "Queued".into(),
            progress: 0.0,
            downloaded: 0,
            total: None,
            speed: None,
            eta: None,
            stream_index: 0,
            stream_count: 0,
            stream_label: None,
            throttled: false,
            skipped: false,
            error: None,
            warnings: vec![],
            summary: None,
            output_path: None,
            file_size: None,
            created_at: util::now_secs(),
            started_at: None,
            finished_at: None,
            queue_seq: seq,
            retries: 0,
            retry_limit: 0,
            slow_mode: false,
            retry_at: None,
            failure: None,
        }
    }

    fn reset_for_run(&mut self, keep_progress: bool) {
        self.status = JobStatus::Queued;
        self.stage = "Queued".into();
        self.error = None;
        self.speed = None;
        self.eta = None;
        self.throttled = false;
        self.finished_at = None;
        self.retry_at = None;
        if !keep_progress {
            self.progress = 0.0;
            self.downloaded = 0;
            self.stream_index = 0;
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StopReason {
    Pause,
    Cancel,
}

struct Control {
    pid: Option<u32>,
    stop: Option<StopReason>,
    remove_after: bool,
    wake: Arc<Notify>,
}

#[derive(Default)]
struct Inner {
    jobs: Vec<Job>,
    controls: HashMap<u64, Control>,
    logs: HashMap<u64, VecDeque<String>>,
    next_id: u64,
    next_seq: u64,
    backoff: Backoff,
}

pub struct Queue {
    app: AppHandle,
    inner: Mutex<Inner>,
    wake: Notify,
    tools: Arc<ToolManager>,
    store: Arc<Store>,
    probes: Arc<ProbeCache>,
    paths: AppPaths,
}

enum RunResult {
    Ok { skipped: bool, path_hint: Option<String> },
    Failed(String),
    Stopped,
}

impl Queue {
    pub fn new(app: AppHandle, tools: Arc<ToolManager>, store: Arc<Store>, probes: Arc<ProbeCache>, paths: AppPaths) -> Arc<Self> {
        let q = Arc::new(Self {
            app,
            inner: Mutex::new(Inner {
                next_id: 1,
                next_seq: 1,
                ..Default::default()
            }),
            wake: Notify::new(),
            tools,
            store,
            probes,
            paths,
        });
        let runner = q.clone();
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
        q
    }

    fn emit(&self, job: &Job) {
        let _ = self.app.emit("jobs://update", job);
    }

    fn update(&self, id: u64, f: impl FnOnce(&mut Job)) -> Option<Job> {
        let job = {
            let mut inner = self.inner.lock().unwrap();
            let job = inner.jobs.iter_mut().find(|j| j.id == id)?;
            f(job);
            job.clone()
        };
        self.emit(&job);
        Some(job)
    }

    fn log(&self, id: u64, line: String) {
        let mut inner = self.inner.lock().unwrap();
        let log = inner.logs.entry(id).or_default();
        if log.len() >= LOG_LINES {
            log.pop_front();
        }
        log.push_back(line);
    }

    fn stop_requested(&self, id: u64) -> bool {
        self.inner
            .lock()
            .unwrap()
            .controls
            .get(&id)
            .is_some_and(|c| c.stop.is_some())
    }

    fn wake_signal(&self, id: u64) -> Option<Arc<Notify>> {
        self.inner.lock().unwrap().controls.get(&id).map(|c| c.wake.clone())
    }

    fn take_seq(&self) -> u64 {
        let mut inner = self.inner.lock().unwrap();
        let seq = inner.next_seq;
        inner.next_seq += 1;
        seq
    }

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

    // ----- public API -----

    pub fn add(&self, jobs: Vec<NewJob>) -> Vec<Job> {
        let added: Vec<Job> = {
            let mut inner = self.inner.lock().unwrap();
            jobs.into_iter()
                .map(|n| {
                    let id = inner.next_id;
                    inner.next_id += 1;
                    let seq = inner.next_seq;
                    inner.next_seq += 1;
                    let job = Job::new(id, seq, n);
                    inner.jobs.push(job.clone());
                    job
                })
                .collect()
        };
        for j in &added {
            self.emit(j);
        }
        self.wake.notify_one();
        added
    }

    pub fn list(&self) -> Vec<Job> {
        self.inner.lock().unwrap().jobs.clone()
    }

    pub fn logs(&self, id: u64) -> Vec<String> {
        self.inner
            .lock()
            .unwrap()
            .logs
            .get(&id)
            .map(|l| l.iter().cloned().collect())
            .unwrap_or_default()
    }

    fn request_stop(&self, id: u64, reason: StopReason) -> bool {
        let (pid, wake) = {
            let mut inner = self.inner.lock().unwrap();
            let Some(c) = inner.controls.get_mut(&id) else {
                return false;
            };
            c.stop = Some(reason);
            (c.pid, c.wake.clone())
        };
        wake.notify_one();
        if let Some(pid) = pid {
            tauri::async_runtime::spawn(util::kill_tree(pid));
        }
        self.update(id, |j| {
            j.stage = match reason {
                StopReason::Pause => "Pausing…".into(),
                StopReason::Cancel => "Cancelling…".into(),
            }
        });
        true
    }

    pub fn pause(&self, id: u64) {
        if !self.request_stop(id, StopReason::Pause) {
            self.update(id, |j| {
                if j.status == JobStatus::Queued || j.status.is_active() {
                    j.status = JobStatus::Paused;
                    j.stage = "Paused".into();
                }
            });
        }
    }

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

    pub fn cancel(&self, id: u64) {
        if !self.request_stop(id, StopReason::Cancel) {
            let cancelled = self.update(id, |j| {
                if matches!(j.status, JobStatus::Queued | JobStatus::Paused) || j.status.is_active() {
                    j.status = JobStatus::Cancelled;
                    j.stage = "Cancelled".into();
                    j.speed = None;
                    j.finished_at = Some(util::now_secs());
                }
            });
            if cancelled.is_some_and(|j| j.status == JobStatus::Cancelled) {
                let _ = std::fs::remove_dir_all(self.paths.job_temp_dir(id));
            }
        }
    }

    pub fn remove(&self, id: u64) {
        let running = {
            let mut inner = self.inner.lock().unwrap();
            match inner.controls.get_mut(&id) {
                Some(c) => {
                    c.remove_after = true;
                    true
                }
                None => false,
            }
        };
        if running {
            self.request_stop(id, StopReason::Cancel);
            return;
        }
        self.remove_now(id);
    }

    fn remove_now(&self, id: u64) {
        let removed = {
            let mut inner = self.inner.lock().unwrap();
            let before = inner.jobs.len();
            inner.jobs.retain(|j| j.id != id);
            inner.logs.remove(&id);
            inner.jobs.len() != before
        };
        if removed {
            let _ = std::fs::remove_dir_all(self.paths.job_temp_dir(id));
            let _ = self.app.emit("jobs://removed", id);
        }
    }

    pub fn clear_finished(&self) {
        let ids: Vec<u64> = self
            .inner
            .lock()
            .unwrap()
            .jobs
            .iter()
            .filter(|j| matches!(j.status, JobStatus::Completed | JobStatus::Cancelled))
            .map(|j| j.id)
            .collect();
        for id in ids {
            self.remove_now(id);
        }
    }

    pub fn pause_all(&self) {
        let ids: Vec<u64> = self
            .list()
            .into_iter()
            .filter(|j| j.status == JobStatus::Queued || j.status.is_active())
            .map(|j| j.id)
            .collect();
        for id in ids {
            self.pause(id);
        }
    }

    pub fn resume_all(&self) {
        let ids: Vec<u64> = self
            .list()
            .into_iter()
            .filter(|j| j.status == JobStatus::Paused)
            .map(|j| j.id)
            .collect();
        for id in ids {
            self.resume(id);
        }
    }

    /// Kills every running yt-dlp process (used on app exit).
    pub async fn shutdown(&self) {
        let pids: Vec<u32> = {
            let mut inner = self.inner.lock().unwrap();
            inner
                .controls
                .values_mut()
                .filter_map(|c| {
                    c.stop = Some(StopReason::Pause);
                    c.pid
                })
                .collect()
        };
        futures_util::future::join_all(pids.into_iter().map(util::kill_tree)).await;
    }

    pub fn notify_settings_changed(&self) {
        self.wake.notify_one();
    }

    // ----- scheduling -----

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

    async fn run_job(self: Arc<Self>, id: u64) {
        if let Some(j) = self.list().into_iter().find(|j| j.id == id) {
            self.emit(&j);
        }
        let result = self.execute(id).await;
        let control = self.inner.lock().unwrap().controls.remove(&id);
        let stop = control.as_ref().and_then(|c| c.stop);
        let remove_after = control.as_ref().is_some_and(|c| c.remove_after);

        let now = util::now_secs();
        match (stop, result) {
            (Some(StopReason::Pause), _) => {
                self.update(id, |j| {
                    j.status = JobStatus::Paused;
                    j.stage = "Paused".into();
                    j.speed = None;
                    j.eta = None;
                });
            }
            (Some(StopReason::Cancel), _) => {
                let _ = std::fs::remove_dir_all(self.paths.job_temp_dir(id));
                self.update(id, |j| {
                    j.status = JobStatus::Cancelled;
                    j.stage = "Cancelled".into();
                    j.speed = None;
                    j.eta = None;
                    j.finished_at = Some(now);
                });
            }
            (None, Ok(())) => {
                if self.list().iter().any(|j| j.id == id && j.status == JobStatus::Completed && !j.skipped) {
                    self.update_backoff(|b| b.on_success(now));
                }
            }
            (None, Err(e)) => self.handle_failure(id, format!("{e:#}"), now),
        }
        if remove_after {
            self.remove_now(id);
        }
        self.wake.notify_one();
    }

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
        if matches!(job.status, JobStatus::Paused | JobStatus::Cancelled) {
            return;
        }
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
                    if matches!(j.status, JobStatus::Paused | JobStatus::Cancelled) {
                        return;
                    }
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
                    j.progress = 0.0;
                    j.downloaded = 0;
                    j.stream_index = 0;
                    j.stream_label = None;
                });
            }
            None => {
                self.update(id, |j| {
                    if matches!(j.status, JobStatus::Paused | JobStatus::Cancelled) {
                        return;
                    }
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

    async fn probe_cancellable(&self, id: u64, url: &str, fresh: bool) -> Result<Option<Probed>> {
        let Some(wake) = self.wake_signal(id) else {
            return Ok(None);
        };
        tokio::select! {
            r = probe::probe_video(&self.tools, &self.probes, url, fresh) => r.map(Some),
            _ = wake.notified() => Ok(None),
        }
    }

    async fn execute(self: &Arc<Self>, id: u64) -> Result<()> {
        let job = self
            .list()
            .into_iter()
            .find(|j| j.id == id)
            .ok_or_else(|| anyhow!("job disappeared"))?;
        let settings = self.store.settings()?;

        let Some(mut probed) = self.probe_cancellable(id, &job.url, false).await? else {
            return Ok(());
        };
        if self.stop_requested(id) {
            return Ok(());
        }

        let mut output_dir = PathBuf::from(&job.output_dir);
        if let Some(pl) = &job.playlist
            && settings.playlist_subfolder
        {
            output_dir = output_dir.join(sanitize_component(&pl.title));
        }
        std::fs::create_dir_all(&output_dir)
            .map_err(|e| anyhow!("can't create {}: {e}", output_dir.display()))?;
        let temp_dir = self.paths.job_temp_dir(id);
        let print_file = temp_dir.join("filepath.txt");

        let template = match &job.playlist {
            Some(pl) => args::playlist_template(pl.index, pl.total, settings.playlist_numbering, &settings.filename_template),
            None => settings.filename_template.clone(),
        };
        let slow = job.slow_mode || self.inner.lock().unwrap().backoff.slow;
        let mut aria2 =
            (!slow && settings.use_aria2 && self.tools.locate(ToolId::Aria2).is_some()).then_some(settings.aria2_connections);
        let mut refreshed = false;
        let mut extra_warnings: Vec<String> = Vec::new();
        let ffmpeg_dir = self.tools.locate(ToolId::Ffmpeg).and_then(|p| p.parent().map(Path::to_path_buf));
        let archive = (settings.use_archive && !job.force).then(|| self.paths.archive_path.clone());
        let ytdlp = self.tools.require(ToolId::YtDlp)?;

        for _attempt in 0..3 {
            let info = VideoInfo::from_raw(&probed.raw);
            let plan = recommend::plan(&info, &job.options)?;
            self.update(id, |j| {
                j.video_id = Some(info.id.clone()).filter(|s| !s.is_empty());
                j.title = info.title.clone();
                j.thumbnail = info.thumbnail.clone().or(j.thumbnail.take());
                j.channel = info.channel.clone().or(j.channel.take());
                j.duration = info.duration.or(j.duration);
                j.summary = Some(plan.summary.clone());
                j.warnings = plan.warnings.iter().chain(&extra_warnings).cloned().collect();
                j.total = plan.estimated_size;
                j.stream_count = plan.streams.len().max(1);
                j.status = JobStatus::Downloading;
                j.stage = "Starting download".into();
                j.slow_mode = slow;
            });

            prepare_temp_dir(&temp_dir, aria2.is_some())?;
            let _ = std::fs::remove_file(&print_file);
            let input = if probe::info_path_ok(&probed) {
                Input::InfoJson(&probed.info_path)
            } else {
                Input::Url(&job.url)
            };
            let ctx = ArgsContext {
                input,
                output_dir: &output_dir,
                output_template: &template,
                temp_dir: &temp_dir,
                ffmpeg_dir: ffmpeg_dir.as_deref(),
                aria2_connections: aria2,
                fragments: settings.fragments,
                rate_limit: settings.rate_limit.as_deref(),
                archive: archive.as_deref(),
                print_file: &print_file,
                slow,
            };
            let argv = args::build_args(&ctx, &plan, &job.options);
            self.log(id, format!("$ yt-dlp {}", argv.join(" ")));

            match self.run_ytdlp(id, &ytdlp, &argv, &plan).await {
                Ok(RunResult::Stopped) => return Ok(()),
                Ok(RunResult::Ok { skipped, path_hint }) => {
                    self.finish_success(id, &info, &plan, &job, &print_file, skipped, path_hint);
                    let _ = std::fs::remove_dir_all(&temp_dir);
                    return Ok(());
                }
                Ok(RunResult::Failed(err)) => {
                    if self.stop_requested(id) {
                        return Ok(());
                    }
                    if aria2.is_some() && err.contains("aria2c") {
                        aria2 = None;
                        self.log(id, "aria2c failed; retrying with the built-in downloader".into());
                        extra_warnings.push("aria2c failed, so this download used the built-in downloader.".into());
                        self.update(id, |j| j.stage = "Retrying without aria2".into());
                        continue;
                    }
                    let stale = err.contains("403") || err.contains("Requested format is not available") || err.contains("expired");
                    if stale && !refreshed {
                        refreshed = true;
                        self.log(id, "Retrying with fresh video info".into());
                        self.update(id, |j| j.stage = "Refreshing stream links".into());
                        self.probes.invalidate(&job.url);
                        match self.probe_cancellable(id, &job.url, true).await? {
                            Some(p) => probed = p,
                            None => return Ok(()),
                        }
                        continue;
                    }
                    return Err(anyhow!(err));
                }
                Err(e) => return Err(e),
            }
        }
        Err(anyhow!("download failed"))
    }

    #[allow(clippy::too_many_arguments)]
    fn finish_success(&self, id: u64, info: &VideoInfo, plan: &Plan, job: &Job, print_file: &Path, skipped: bool, path_hint: Option<String>) {
        let output_path = std::fs::read_to_string(print_file)
            .ok()
            .and_then(|s| s.lines().rev().find(|l| !l.trim().is_empty()).map(|l| l.trim().to_string()))
            .or(path_hint);
        let file_size = output_path.as_deref().and_then(|p| util::file_size(Path::new(p)));
        if !skipped {
            let entry = NewHistory {
                video_id: info.id.clone(),
                url: job.url.clone(),
                title: info.title.clone(),
                channel: info.channel.clone(),
                thumbnail: info.thumbnail.clone(),
                path: output_path.clone(),
                size: file_size,
                summary: Some(plan.summary.clone()),
                playlist: job.playlist.as_ref().map(|p| p.title.clone()),
            };
            if let Err(e) = self.store.add_history(&entry) {
                log::warn!("couldn't record history: {e:#}");
            }
        }
        let now = util::now_secs();
        self.update(id, |j| {
            j.status = JobStatus::Completed;
            j.stage = if skipped { "Already downloaded".into() } else { "Completed".into() };
            j.skipped = skipped;
            j.progress = 1.0;
            j.speed = None;
            j.eta = None;
            j.throttled = false;
            j.error = None;
            j.failure = None;
            j.output_path = output_path;
            j.file_size = file_size;
            if let Some(size) = file_size {
                j.downloaded = size;
                j.total = Some(size);
            }
            j.finished_at = Some(now);
        });
    }

    async fn run_ytdlp(&self, id: u64, ytdlp: &Path, argv: &[String], plan: &Plan) -> Result<RunResult> {
        let mut cmd = util::command(ytdlp);
        cmd.args(argv)
            .env("PATH", self.tools.child_path_env())
            .env("PYTHONIOENCODING", "utf-8")
            .env("PYTHONUTF8", "1")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        let mut child = cmd.spawn().map_err(|e| anyhow!("couldn't start yt-dlp: {e}"))?;

        let pid = child.id();
        let stop_now = {
            let mut inner = self.inner.lock().unwrap();
            match inner.controls.get_mut(&id) {
                Some(c) => {
                    c.pid = pid;
                    c.stop.is_some()
                }
                None => true,
            }
        };
        if stop_now {
            if let Some(pid) = pid {
                util::kill_tree(pid).await;
            }
            let _ = child.wait().await;
            return Ok(RunResult::Stopped);
        }

        let (tx, mut rx) = mpsc::unbounded_channel::<String>();
        for stream in [
            child.stdout.take().map(|s| Box::new(s) as Box<dyn tokio::io::AsyncRead + Unpin + Send>),
            child.stderr.take().map(|s| Box::new(s) as Box<dyn tokio::io::AsyncRead + Unpin + Send>),
        ]
        .into_iter()
        .flatten()
        {
            let tx = tx.clone();
            tokio::spawn(async move {
                let mut stream = stream;
                let mut chunk = [0u8; 8192];
                let mut pending = Vec::new();
                loop {
                    let n = match stream.read(&mut chunk).await {
                        Ok(0) | Err(_) => break,
                        Ok(n) => n,
                    };
                    for &b in &chunk[..n] {
                        if b == b'\n' || b == b'\r' {
                            let line = util::decode_line(&pending);
                            pending.clear();
                            if !line.trim().is_empty() && tx.send(line).is_err() {
                                return;
                            }
                        } else {
                            pending.push(b);
                        }
                    }
                }
                let line = util::decode_line(&pending);
                if !line.trim().is_empty() {
                    let _ = tx.send(line);
                }
            });
        }
        drop(tx);

        let mut tracker = Tracker::new(plan.streams.clone());
        let mut last_error: Option<String> = None;
        let mut skipped = false;
        let mut path_hint: Option<String> = None;
        let mut last_emit = Instant::now() - EMIT_INTERVAL;
        let mut dest_format: Option<String> = None;

        while let Some(line) = rx.recv().await {
            let event = parse_line(&line);
            if !matches!(event, LineEvent::Download { .. }) {
                self.log(id, line.clone());
            }
            match event {
                LineEvent::Download { format_id, status, downloaded, total, speed, eta, .. } => {
                    let format_id = format_id.or_else(|| dest_format.clone());
                    let snap = tracker.on_progress(format_id.as_deref(), &status, downloaded, total, speed);
                    if last_emit.elapsed() >= EMIT_INTERVAL || status == "finished" {
                        last_emit = Instant::now();
                        self.update(id, |j| {
                            j.status = JobStatus::Downloading;
                            j.progress = snap.progress.max(j.progress);
                            j.downloaded = snap.downloaded;
                            if snap.total.is_some() {
                                j.total = snap.total;
                            }
                            j.speed = speed;
                            j.eta = snap.eta.or(eta);
                            j.stream_index = snap.index;
                            j.stream_label = snap.label.clone();
                            j.throttled = snap.throttled;
                            j.stage = match &snap.label {
                                Some(l) => format!("Downloading {l}"),
                                None => "Downloading extras".into(),
                            };
                        });
                    }
                }
                LineEvent::PostProcess { name, status } => {
                    // Some post-processors (thumbnail conversion) run before the streams download.
                    if status == "started" && (tracker.all_finished() || name.contains("Merger")) {
                        self.update(id, |j| {
                            j.status = JobStatus::Processing;
                            j.stage = postprocessor_label(&name).into();
                            j.speed = None;
                            j.eta = None;
                            j.throttled = false;
                            j.progress = j.progress.max(0.99);
                        });
                    }
                }
                LineEvent::Merging(path) => {
                    path_hint = Some(path);
                    self.update(id, |j| {
                        j.status = JobStatus::Processing;
                        j.stage = "Merging streams".into();
                        j.speed = None;
                        j.eta = None;
                    });
                }
                LineEvent::Destination(path) => {
                    dest_format = progress::format_id_from_path(&path);
                    if path_hint.is_none() || tracker.streams.len() <= 1 {
                        path_hint = Some(path);
                    }
                }
                LineEvent::AlreadyDownloaded(path) => path_hint = Some(path),
                LineEvent::ArchiveSkip => skipped = true,
                LineEvent::Subtitles => {
                    self.update(id, |j| j.stage = "Downloading subtitles".into());
                }
                LineEvent::Error(e) => last_error = Some(e),
                LineEvent::Warning(_) | LineEvent::Other => {}
            }
        }

        let status = child.wait().await?;
        if self.stop_requested(id) {
            return Ok(RunResult::Stopped);
        }
        if status.success() {
            Ok(RunResult::Ok { skipped, path_hint })
        } else {
            let msg = last_error
                .map(|e| probe::friendly_error(&format!("ERROR: {e}")))
                .unwrap_or_else(|| format!("yt-dlp exited with {status}"));
            Ok(RunResult::Failed(msg))
        }
    }
}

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

#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    pub progress: f64,
    pub downloaded: u64,
    pub total: Option<u64>,
    pub eta: Option<f64>,
    pub index: usize,
    pub label: Option<String>,
    pub throttled: bool,
}

/// Turns per-stream yt-dlp progress into one job-wide figure.
pub struct Tracker {
    streams: Vec<StreamPlan>,
    sizes: HashMap<String, u64>,
    finished: HashSet<String>,
    current: Option<String>,
    current_bytes: u64,
    slow_since: Option<Instant>,
    throttled: bool,
}

impl Tracker {
    pub fn new(streams: Vec<StreamPlan>) -> Self {
        let sizes = streams
            .iter()
            .filter_map(|s| Some((s.format_id.clone(), s.size?)))
            .collect();
        Self {
            streams,
            sizes,
            finished: HashSet::new(),
            current: None,
            current_bytes: 0,
            slow_since: None,
            throttled: false,
        }
    }

    fn stream_index(&self, format_id: &str) -> Option<usize> {
        self.streams.iter().position(|s| s.format_id == format_id)
    }

    pub fn all_finished(&self) -> bool {
        self.streams.iter().all(|s| self.finished.contains(&s.format_id))
    }

    pub fn on_progress(&mut self, format_id: Option<&str>, status: &str, downloaded: Option<u64>, total: Option<u64>, speed: Option<f64>) -> Snapshot {
        let known = format_id.and_then(|f| self.stream_index(f).map(|i| (f.to_string(), i)));
        if let Some((fid, _)) = &known {
            if self.current.as_deref() != Some(fid.as_str()) {
                if let Some(prev) = self.current.take() {
                    self.finished.insert(prev);
                }
                self.current = Some(fid.clone());
                self.current_bytes = 0;
            }
            if let Some(t) = total.filter(|t| *t > 0) {
                self.sizes.insert(fid.clone(), t);
            }
            self.current_bytes = downloaded.unwrap_or(self.current_bytes);
            if status == "finished" {
                if let Some(d) = downloaded {
                    self.sizes.insert(fid.clone(), d);
                }
                self.finished.insert(fid.clone());
            }
        } else if self.streams.len() == 1 && format_id.is_none() {
            // Single-stream downloads sometimes report without a format id.
            let fid = self.streams[0].format_id.clone();
            self.current = Some(fid.clone());
            self.current_bytes = downloaded.unwrap_or(0);
            if let Some(t) = total.filter(|t| *t > 0) {
                self.sizes.insert(fid, t);
            }
        }

        self.update_throttle(status, speed, total.zip(downloaded).map(|(t, d)| t.saturating_sub(d)));

        let total_all: Option<u64> = if self.streams.iter().all(|s| self.sizes.contains_key(&s.format_id)) {
            Some(self.streams.iter().map(|s| self.sizes[&s.format_id]).sum())
        } else {
            None
        };
        let done: u64 = self
            .streams
            .iter()
            .filter(|s| self.finished.contains(&s.format_id) && self.current.as_deref() != Some(s.format_id.as_str()))
            .filter_map(|s| self.sizes.get(&s.format_id))
            .sum::<u64>()
            + match &self.current {
                Some(c) if self.finished.contains(c) => self.sizes.get(c).copied().unwrap_or(self.current_bytes),
                Some(_) => self.current_bytes,
                None => 0,
            };

        let progress = match total_all {
            Some(t) if t > 0 => (done as f64 / t as f64).clamp(0.0, 1.0),
            _ => {
                let n = self.streams.len().max(1) as f64;
                let finished = self.finished.len() as f64;
                let cur = match (downloaded, total) {
                    (Some(d), Some(t)) if t > 0 && known.is_some() => d as f64 / t as f64,
                    _ => 0.0,
                };
                ((finished + cur) / n).clamp(0.0, 1.0)
            }
        };
        let eta = match (total_all, speed) {
            (Some(t), Some(s)) if s > 0.0 => Some(t.saturating_sub(done) as f64 / s),
            _ => None,
        };
        let index = self
            .current
            .as_deref()
            .and_then(|c| self.stream_index(c))
            .map(|i| i + 1)
            .unwrap_or(0);
        Snapshot {
            progress,
            downloaded: done,
            total: total_all,
            eta,
            index,
            label: known.map(|(_, i)| self.streams[i].label.clone()),
            throttled: self.throttled,
        }
    }

    fn update_throttle(&mut self, status: &str, speed: Option<f64>, remaining: Option<u64>) {
        if status != "downloading" {
            self.slow_since = None;
            self.throttled = false;
            return;
        }
        match speed {
            Some(s) if s < THROTTLE_SPEED && remaining.is_none_or(|r| r > 5 * 1024 * 1024) => {
                let since = *self.slow_since.get_or_insert_with(Instant::now);
                if since.elapsed() >= THROTTLE_AFTER {
                    self.throttled = true;
                }
            }
            Some(s) if s > THROTTLE_RECOVER => {
                self.slow_since = None;
                self.throttled = false;
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn streams() -> Vec<StreamPlan> {
        vec![
            StreamPlan { format_id: "401".into(), kind: "video", label: "2160p AV1".into(), size: Some(900) },
            StreamPlan { format_id: "251".into(), kind: "audio", label: "Audio en".into(), size: Some(100) },
        ]
    }

    #[test]
    fn tracks_overall_progress_across_streams() {
        let mut t = Tracker::new(streams());
        let s = t.on_progress(Some("401"), "downloading", Some(450), Some(900), Some(1e6));
        assert!((s.progress - 0.45).abs() < 1e-9);
        assert_eq!(s.index, 1);
        assert_eq!(s.label.as_deref(), Some("2160p AV1"));
        assert_eq!(s.total, Some(1000));

        let s = t.on_progress(Some("401"), "finished", Some(900), Some(900), None);
        assert!((s.progress - 0.9).abs() < 1e-9);

        let s = t.on_progress(Some("251"), "downloading", Some(50), Some(100), Some(1e6));
        assert!((s.progress - 0.95).abs() < 1e-9);
        assert_eq!(s.index, 2);
        assert!(!t.all_finished());

        let s = t.on_progress(Some("251"), "finished", Some(100), Some(100), None);
        assert!((s.progress - 1.0).abs() < 1e-9);
        assert!(t.all_finished());
    }

    #[test]
    fn reported_sizes_override_estimates() {
        let mut t = Tracker::new(streams());
        let s = t.on_progress(Some("401"), "downloading", Some(500), Some(1900), Some(1.0));
        assert_eq!(s.total, Some(2000));
        assert!((s.progress - 0.25).abs() < 1e-9);
    }

    #[test]
    fn unknown_sizes_fall_back_to_stream_fraction() {
        let mut streams = streams();
        streams[1].size = None;
        let mut t = Tracker::new(streams);
        let s = t.on_progress(Some("401"), "downloading", Some(300), Some(900), None);
        assert_eq!(s.total, None);
        assert!((s.progress - (300.0 / 900.0) / 2.0).abs() < 1e-9);
    }

    #[test]
    fn auxiliary_downloads_do_not_move_progress() {
        let mut t = Tracker::new(streams());
        t.on_progress(Some("401"), "downloading", Some(450), Some(900), None);
        let s = t.on_progress(Some("401+251"), "downloading", Some(5), Some(10), None);
        assert!((s.progress - 0.45).abs() < 1e-9);
        assert_eq!(s.label, None);
    }

    #[test]
    fn status_helpers() {
        assert!(JobStatus::Downloading.is_active());
        assert!(!JobStatus::Paused.is_active());
        assert!(JobStatus::Failed.is_finished());
    }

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
}
