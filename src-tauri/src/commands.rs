use std::path::PathBuf;
use std::sync::Arc;

use serde::Serialize;
use tauri::{AppHandle, State};
use tauri_plugin_opener::OpenerExt;

use crate::app_update::{AppUpdate, AppUpdater};
use crate::options::{DownloadOptions, Preset};
use crate::paths::AppPaths;
use crate::probe::{self, PlaylistInfo, ProbeCache, VideoInfo};
use crate::queue::{Job, NewJob, Queue};
use crate::recommend::{self, Plan};
use crate::retry::Backoff;
use crate::settings::Settings;
use crate::store::{self, HistoryEntry, Store};
use crate::tools::{ToolId, ToolManager, ToolStatus, UpdateInfo};
use crate::util;

pub struct AppState {
    pub paths: AppPaths,
    pub store: Arc<Store>,
    pub tools: Arc<ToolManager>,
    pub probes: Arc<ProbeCache>,
    pub queue: Arc<Queue>,
    pub updater: Arc<AppUpdater>,
    pub default_download_dir: String,
}

type CmdResult<T> = Result<T, String>;

fn err(e: anyhow::Error) -> String {
    format!("{e:#}")
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    version: &'static str,
    portable: bool,
    data_dir: String,
    tools_dir: String,
    log_dir: String,
    default_download_dir: String,
    os: &'static str,
    arch: &'static str,
    debug: bool,
}

#[tauri::command]
pub fn app_info(state: State<'_, AppState>) -> AppInfo {
    AppInfo {
        version: env!("CARGO_PKG_VERSION"),
        portable: state.paths.portable,
        data_dir: state.paths.data_dir.display().to_string(),
        tools_dir: state.paths.tools_dir.display().to_string(),
        log_dir: state.paths.log_dir.display().to_string(),
        default_download_dir: state.default_download_dir.clone(),
        os: std::env::consts::OS,
        arch: std::env::consts::ARCH,
        debug: cfg!(debug_assertions),
    }
}

// ----- settings -----

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> CmdResult<Settings> {
    state.store.settings().map_err(err)
}

#[tauri::command]
pub fn save_settings(state: State<'_, AppState>, settings: Settings) -> CmdResult<Settings> {
    let saved = state.store.save_settings(&settings).map_err(err)?;
    state.tools.set_overrides(&saved.tool_overrides);
    state.queue.notify_settings_changed();
    Ok(saved)
}

// ----- tools -----

#[tauri::command]
pub async fn tools_status(state: State<'_, AppState>) -> CmdResult<Vec<ToolStatus>> {
    Ok(state.tools.status_all().await)
}

#[tauri::command]
pub async fn install_tool(app: AppHandle, state: State<'_, AppState>, id: ToolId) -> CmdResult<ToolStatus> {
    state.tools.install(&app, id).await.map_err(err)?;
    Ok(state.tools.status(id).await)
}

/// Installs every required tool that's missing, plus aria2 where Tubu can provide it.
#[tauri::command]
pub async fn install_missing_tools(app: AppHandle, state: State<'_, AppState>) -> CmdResult<Vec<ToolStatus>> {
    let mut errors = Vec::new();
    for status in state.tools.status_all().await {
        if !status.installed && status.auto_install
            && let Err(e) = state.tools.install(&app, status.id).await
        {
            if status.required {
                errors.push(format!("{e:#}"));
            } else {
                log::warn!("optional tool {} failed to install: {e:#}", status.name);
            }
        }
    }
    if !errors.is_empty() {
        return Err(errors.join("\n"));
    }
    Ok(state.tools.status_all().await)
}

#[tauri::command]
pub async fn check_ytdlp_update(state: State<'_, AppState>) -> CmdResult<UpdateInfo> {
    let info = state.tools.check_ytdlp_update().await.map_err(err)?;
    let _ = state.store.update_settings(|s| s.last_update_check = Some(util::now_secs()));
    Ok(info)
}

#[tauri::command]
pub async fn update_ytdlp(app: AppHandle, state: State<'_, AppState>) -> CmdResult<ToolStatus> {
    if let Some(p) = state.tools.locate(ToolId::YtDlp)
        && !state.tools.is_managed(&p)
    {
        return Err(format!(
            "yt-dlp at {} isn't managed by Tubu; update it the way it was installed or clear the override",
            p.display()
        ));
    }
    state.tools.install(&app, ToolId::YtDlp).await.map_err(err)?;
    Ok(state.tools.status(ToolId::YtDlp).await)
}

// ----- probing -----

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ProbeResponse {
    #[serde(rename_all = "camelCase")]
    Video {
        video: Box<VideoInfo>,
        plan: Option<Plan>,
        plan_error: Option<String>,
        already_downloaded: bool,
    },
    Playlist { playlist: PlaylistInfo },
}

#[tauri::command]
pub async fn probe_url(
    state: State<'_, AppState>,
    url: String,
    playlist: Option<bool>,
    options: DownloadOptions,
) -> CmdResult<ProbeResponse> {
    let url = url.trim().to_string();
    let out = probe::run_probe(&state.tools, &url, playlist).await.map_err(err)?;
    if probe::is_playlist(&out.raw) {
        let mut info = PlaylistInfo::from_raw(&out.raw);
        if info.url.is_empty() {
            info.url = url;
        }
        let ids: Vec<String> = info.entries.iter().map(|e| e.id.clone()).collect();
        let done = state.store.downloaded_ids(&ids).map_err(err)?;
        for e in &mut info.entries {
            e.already_downloaded = done.contains(&e.id);
        }
        return Ok(ProbeResponse::Playlist { playlist: info });
    }
    let probed = probe::store_probe(&state.probes, &url, out);
    let video = VideoInfo::from_raw(&probed.raw);
    let already_downloaded = state
        .store
        .downloaded_ids(std::slice::from_ref(&video.id))
        .map_err(err)?
        .contains(&video.id);
    let (plan, plan_error) = match recommend::plan(&video, &options) {
        Ok(p) => (Some(p), None),
        Err(e) => (None, Some(format!("{e:#}"))),
    };
    Ok(ProbeResponse::Video {
        video: Box::new(video),
        plan,
        plan_error,
        already_downloaded,
    })
}

/// Re-plans a probed video for new options (re-probing if the cached info expired).
#[tauri::command]
pub async fn plan_video(state: State<'_, AppState>, url: String, options: DownloadOptions) -> CmdResult<Plan> {
    let probed = probe::probe_video(&state.tools, &state.probes, url.trim(), false)
        .await
        .map_err(err)?;
    let video = VideoInfo::from_raw(&probed.raw);
    recommend::plan(&video, &options).map_err(err)
}

// ----- queue -----

#[tauri::command]
pub fn enqueue(state: State<'_, AppState>, jobs: Vec<NewJob>) -> Vec<Job> {
    state.queue.add(jobs)
}

#[tauri::command]
pub fn list_jobs(state: State<'_, AppState>) -> Vec<Job> {
    state.queue.list()
}

#[tauri::command]
pub fn pause_job(state: State<'_, AppState>, id: u64) {
    state.queue.pause(id);
}

#[tauri::command]
pub fn resume_job(state: State<'_, AppState>, id: u64) {
    state.queue.resume(id);
}

#[tauri::command]
pub fn cancel_job(state: State<'_, AppState>, id: u64) {
    state.queue.cancel(id);
}

#[tauri::command]
pub fn remove_job(state: State<'_, AppState>, id: u64) {
    state.queue.remove(id);
}

#[tauri::command]
pub fn clear_finished(state: State<'_, AppState>) {
    state.queue.clear_finished();
}

#[tauri::command]
pub fn pause_all(state: State<'_, AppState>) {
    state.queue.pause_all();
}

#[tauri::command]
pub fn resume_all(state: State<'_, AppState>) {
    state.queue.resume_all();
}

#[tauri::command]
pub fn job_log(state: State<'_, AppState>, id: u64) -> Vec<String> {
    state.queue.logs(id)
}

#[tauri::command]
pub fn queue_backoff(state: State<'_, AppState>) -> Backoff {
    state.queue.backoff()
}

// ----- presets -----

#[tauri::command]
pub fn list_presets(state: State<'_, AppState>) -> CmdResult<Vec<Preset>> {
    state.store.presets().map_err(err)
}

#[tauri::command]
pub fn save_preset(
    state: State<'_, AppState>,
    id: Option<String>,
    name: String,
    description: String,
    options: DownloadOptions,
) -> CmdResult<Preset> {
    state
        .store
        .save_preset(id.as_deref(), &name, &description, &options)
        .map_err(err)
}

#[tauri::command]
pub fn delete_preset(state: State<'_, AppState>, id: String) -> CmdResult<()> {
    state.store.delete_preset(&id).map_err(err)?;
    let _ = state.store.update_settings(|s| {
        if s.default_preset == id {
            s.default_preset = Settings::default().default_preset;
        }
    });
    Ok(())
}

// ----- history -----

#[tauri::command]
pub fn list_history(
    state: State<'_, AppState>,
    query: Option<String>,
    limit: Option<u32>,
    offset: Option<u32>,
) -> CmdResult<Vec<HistoryEntry>> {
    state
        .store
        .history(query.as_deref(), limit.unwrap_or(200), offset.unwrap_or(0))
        .map_err(err)
}

#[tauri::command]
pub fn delete_history(state: State<'_, AppState>, id: i64) -> CmdResult<()> {
    if let Some(video_id) = state.store.delete_history(id).map_err(err)? {
        store::remove_from_archive(&state.paths.archive_path, &[video_id]).map_err(err)?;
    }
    Ok(())
}

/// Clears the history and the yt-dlp archive so nothing is skipped as "already downloaded".
#[tauri::command]
pub fn clear_history(state: State<'_, AppState>) -> CmdResult<()> {
    state.store.clear_history().map_err(err)?;
    match std::fs::remove_file(&state.paths.archive_path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
        _ => Ok(()),
    }
}

// ----- shell -----

#[tauri::command]
pub fn path_exists(path: String) -> bool {
    PathBuf::from(path).exists()
}

#[tauri::command]
pub fn open_path(app: AppHandle, path: String) -> CmdResult<()> {
    app.opener().open_path(path, None::<&str>).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn reveal_path(app: AppHandle, path: String) -> CmdResult<()> {
    let p = PathBuf::from(&path);
    if p.is_dir() {
        return app.opener().open_path(path, None::<&str>).map_err(|e| e.to_string());
    }
    app.opener().reveal_item_in_dir(p).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn open_url(app: AppHandle, url: String) -> CmdResult<()> {
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return Err("only web links can be opened".into());
    }
    app.opener().open_url(url, None::<&str>).map_err(|e| e.to_string())
}

// ----- app updates -----

#[tauri::command]
pub async fn app_update_check(app: AppHandle, state: State<'_, AppState>) -> CmdResult<Option<AppUpdate>> {
    state.updater.check(&app).await.map_err(err)
}

#[tauri::command]
pub async fn app_update_download(app: AppHandle, state: State<'_, AppState>) -> CmdResult<()> {
    state.updater.download(&app).await.map_err(err)
}

#[tauri::command]
pub async fn app_update_install(app: AppHandle, state: State<'_, AppState>) -> CmdResult<()> {
    state.updater.install(&app, &state.queue).await.map_err(err)
}
