pub mod app_update;
pub mod args;
pub mod commands;
pub mod options;
pub mod paths;
pub mod probe;
pub mod progress;
pub mod queue;
pub mod recommend;
pub mod retry;
pub mod settings;
pub mod store;
pub mod tools;
pub mod util;

use std::sync::Arc;
use std::time::Duration;

use serde::Serialize;
use tauri::{Emitter, Manager, RunEvent};
use tauri_plugin_log::{Target, TargetKind};

use app_update::AppUpdater;
use commands::AppState;
use paths::AppPaths;
use probe::ProbeCache;
use queue::Queue;
use store::Store;
use tools::{ToolId, ToolManager};

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ToolUpdated {
    tool: ToolId,
    version: String,
}

fn log_target() -> TargetKind {
    let exe_dir = paths::exe_dir();
    if paths::is_portable(&exe_dir) {
        TargetKind::Folder {
            path: paths::portable_data_dir(&exe_dir).join("logs"),
            file_name: Some("tubu".into()),
        }
    } else {
        TargetKind::LogDir {
            file_name: Some("tubu".into()),
        }
    }
}

/// Removes per-job temp folders left by a previous session (the queue isn't persisted).
fn clean_job_temp(paths: &AppPaths) {
    if let Ok(entries) = std::fs::read_dir(&paths.temp_dir) {
        for e in entries.flatten() {
            if e.file_name().to_string_lossy().starts_with("job-") {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
    }
}

/// Daily background check that keeps a Tubu-managed yt-dlp current.
fn spawn_auto_update(app: tauri::AppHandle, store: Arc<Store>, tools: Arc<ToolManager>) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(5)).await;
        let Ok(settings) = store.settings() else { return };
        let now = util::now_secs();
        if !settings.auto_update_ytdlp || settings.last_update_check.is_some_and(|t| now - t < 86_400) {
            return;
        }
        let Some(path) = tools.locate(ToolId::YtDlp) else { return };
        if !tools.is_managed(&path) {
            return;
        }
        match tools.check_ytdlp_update().await {
            Ok(info) => {
                let _ = store.update_settings(|s| s.last_update_check = Some(now));
                if info.update_available && info.managed {
                    log::info!("updating yt-dlp {:?} -> {}", info.current, info.latest);
                    match tools.install(&app, ToolId::YtDlp).await {
                        Ok(()) => {
                            let _ = app.emit(
                                "tools://updated",
                                ToolUpdated {
                                    tool: ToolId::YtDlp,
                                    version: info.latest,
                                },
                            );
                        }
                        Err(e) => log::warn!("yt-dlp auto-update failed: {e:#}"),
                    }
                }
            }
            Err(e) => log::warn!("yt-dlp update check failed: {e:#}"),
        }
    });
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.unminimize();
                let _ = w.show();
                let _ = w.set_focus();
            }
        }))
        .plugin(
            tauri_plugin_log::Builder::new()
                .level(log::LevelFilter::Info)
                .targets([Target::new(TargetKind::Stdout), Target::new(log_target())])
                .max_file_size(5 * 1024 * 1024)
                .build(),
        )
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(|app| {
            let handle = app.handle().clone();
            let paths = AppPaths::resolve(app.path().app_data_dir()?)?;
            log::info!("Tubu {} (portable: {}) data at {}", env!("CARGO_PKG_VERSION"), paths.portable, paths.data_dir.display());

            let store = Arc::new(Store::open(&paths.db_path)?);
            let default_download_dir = app
                .path()
                .download_dir()
                .map(|d| d.join("Tubu"))
                .unwrap_or_else(|_| paths.data_dir.join("downloads"))
                .display()
                .to_string();
            let mut settings = store.settings()?;
            if settings.download_dir.is_none() {
                settings.download_dir = Some(default_download_dir.clone());
                settings = store.save_settings(&settings)?;
            }

            clean_job_temp(&paths);
            app_update::cleanup_after_update(paths.portable);
            let updater = Arc::new(AppUpdater::new(paths.portable));
            let tools = Arc::new(ToolManager::new(paths.clone(), &settings.tool_overrides));
            let probes = Arc::new(ProbeCache::new(paths.probe_dir()));
            let queue = Queue::new(handle.clone(), tools.clone(), store.clone(), probes.clone(), paths.clone());

            spawn_auto_update(handle, store.clone(), tools.clone());
            app.manage(AppState {
                paths,
                store,
                tools,
                probes,
                queue,
                updater,
                default_download_dir,
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::app_info,
            commands::get_settings,
            commands::save_settings,
            commands::tools_status,
            commands::install_tool,
            commands::install_missing_tools,
            commands::check_ytdlp_update,
            commands::update_ytdlp,
            commands::probe_url,
            commands::plan_video,
            commands::enqueue,
            commands::list_jobs,
            commands::pause_job,
            commands::resume_job,
            commands::cancel_job,
            commands::remove_job,
            commands::clear_finished,
            commands::pause_all,
            commands::resume_all,
            commands::job_log,
            commands::queue_backoff,
            commands::list_presets,
            commands::save_preset,
            commands::delete_preset,
            commands::list_history,
            commands::delete_history,
            commands::clear_history,
            commands::path_exists,
            commands::open_path,
            commands::reveal_path,
            commands::open_url,
            commands::app_update_check,
            commands::app_update_download,
            commands::app_update_install,
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application");

    app.run(|app, event| {
        if let RunEvent::Exit = event {
            if let Some(state) = app.try_state::<AppState>() {
                let queue = state.queue.clone();
                tauri::async_runtime::block_on(async move { queue.shutdown().await });
            }
            if let Some(exe) = app_update::take_relaunch() {
                // Releases the single-instance lock so the new process doesn't hand off to us.
                app.cleanup_before_exit();
                let mut cmd = std::process::Command::new(&exe);
                if let Some(dir) = exe.parent() {
                    cmd.current_dir(dir);
                }
                if let Err(e) = cmd.spawn() {
                    log::error!("couldn't restart {}: {e}", exe.display());
                }
            }
        }
    });
}
