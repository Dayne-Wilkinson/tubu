pub mod install;
pub mod sources;

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, RwLock};
use std::time::Duration;

use anyhow::{Context, Result, anyhow};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};

use crate::paths::AppPaths;
use crate::util;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ToolId {
    #[serde(rename = "yt-dlp")]
    YtDlp,
    #[serde(rename = "ffmpeg")]
    Ffmpeg,
    #[serde(rename = "deno")]
    Deno,
    #[serde(rename = "aria2")]
    Aria2,
}

impl ToolId {
    pub const ALL: [ToolId; 4] = [ToolId::YtDlp, ToolId::Ffmpeg, ToolId::Deno, ToolId::Aria2];

    pub fn key(self) -> &'static str {
        match self {
            ToolId::YtDlp => "yt-dlp",
            ToolId::Ffmpeg => "ffmpeg",
            ToolId::Deno => "deno",
            ToolId::Aria2 => "aria2",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.key() == key)
    }

    pub fn binary(self) -> &'static str {
        match self {
            ToolId::YtDlp => "yt-dlp",
            ToolId::Ffmpeg => "ffmpeg",
            ToolId::Deno => "deno",
            ToolId::Aria2 => "aria2c",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            ToolId::YtDlp => "yt-dlp",
            ToolId::Ffmpeg => "FFmpeg",
            ToolId::Deno => "Deno",
            ToolId::Aria2 => "aria2",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            ToolId::YtDlp => "Extracts and downloads media streams",
            ToolId::Ffmpeg => "Merges video, audio tracks, subtitles and chapters",
            ToolId::Deno => "JavaScript runtime yt-dlp uses to solve YouTube challenges",
            ToolId::Aria2 => "Optional multi-connection downloader for extra speed",
        }
    }

    pub fn required(self) -> bool {
        !matches!(self, ToolId::Aria2)
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolStatus {
    pub id: ToolId,
    pub name: &'static str,
    pub description: &'static str,
    pub required: bool,
    pub installed: bool,
    pub path: Option<String>,
    pub version: Option<String>,
    /// Lives in Tubu's tools folder, so Tubu can update or replace it.
    pub managed: bool,
    pub overridden: bool,
    /// Tubu knows how to download this tool on the current platform.
    pub auto_install: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolProgress {
    pub tool: ToolId,
    pub phase: &'static str,
    pub downloaded: u64,
    pub total: Option<u64>,
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub current: Option<String>,
    pub latest: String,
    pub update_available: bool,
    pub managed: bool,
}

pub struct ToolManager {
    paths: AppPaths,
    client: reqwest::Client,
    overrides: RwLock<HashMap<ToolId, PathBuf>>,
    busy: Mutex<HashSet<ToolId>>,
}

impl ToolManager {
    pub fn new(paths: AppPaths, overrides: &HashMap<String, String>) -> Self {
        let client = reqwest::Client::builder()
            .user_agent(concat!("tubu/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(Duration::from_secs(20))
            .build()
            .expect("http client");
        let mgr = Self {
            paths,
            client,
            overrides: RwLock::new(HashMap::new()),
            busy: Mutex::new(HashSet::new()),
        };
        mgr.set_overrides(overrides);
        install::cleanup_stale(&mgr.paths.tools_dir);
        mgr
    }

    pub fn set_overrides(&self, overrides: &HashMap<String, String>) {
        let map = overrides
            .iter()
            .filter(|(_, v)| !v.trim().is_empty())
            .filter_map(|(k, v)| Some((ToolId::from_key(k)?, PathBuf::from(v))))
            .collect();
        *self.overrides.write().unwrap() = map;
    }

    pub fn managed_path(&self, id: ToolId) -> PathBuf {
        self.paths.tools_dir.join(sources::exe(id.binary()))
    }

    /// Resolution order: user override, Tubu's tools folder, then the system PATH.
    pub fn locate(&self, id: ToolId) -> Option<PathBuf> {
        if let Some(p) = self.overrides.read().unwrap().get(&id)
            && p.is_file()
        {
            return Some(p.clone());
        }
        let managed = self.managed_path(id);
        if managed.is_file() {
            return Some(managed);
        }
        which::which(id.binary()).ok()
    }

    pub fn require(&self, id: ToolId) -> Result<PathBuf> {
        self.locate(id).ok_or_else(|| {
            anyhow!(
                "{} is not installed. Open Settings > Tools to install it.",
                id.display_name()
            )
        })
    }

    pub fn is_managed(&self, path: &Path) -> bool {
        path.starts_with(&self.paths.tools_dir)
    }

    /// PATH for child processes, with the tools folder first so yt-dlp finds deno/ffmpeg/aria2c.
    pub fn child_path_env(&self) -> OsString {
        let mut dirs = vec![self.paths.tools_dir.clone()];
        for id in [ToolId::Ffmpeg, ToolId::Deno, ToolId::Aria2] {
            if let Some(dir) = self.locate(id).and_then(|p| p.parent().map(Path::to_path_buf))
                && !dirs.contains(&dir)
            {
                dirs.push(dir);
            }
        }
        if let Some(existing) = std::env::var_os("PATH") {
            dirs.extend(std::env::split_paths(&existing));
        }
        std::env::join_paths(dirs).unwrap_or_default()
    }

    pub async fn version(&self, id: ToolId, path: &Path) -> Option<String> {
        let arg = match id {
            ToolId::YtDlp | ToolId::Deno | ToolId::Aria2 => "--version",
            ToolId::Ffmpeg => "-version",
        };
        let mut cmd = util::command(path);
        cmd.arg(arg).kill_on_drop(true);
        let out = tokio::time::timeout(Duration::from_secs(30), cmd.output())
            .await
            .ok()?
            .ok()?;
        let text = String::from_utf8_lossy(&out.stdout);
        parse_version(id, &text)
    }

    pub async fn status(&self, id: ToolId) -> ToolStatus {
        let path = self.locate(id);
        let version = match &path {
            Some(p) => self.version(id, p).await,
            None => None,
        };
        ToolStatus {
            id,
            name: id.display_name(),
            description: id.description(),
            required: id.required(),
            installed: path.is_some(),
            managed: path.as_deref().is_some_and(|p| self.is_managed(p)),
            overridden: self.overrides.read().unwrap().contains_key(&id),
            path: path.map(|p| p.display().to_string()),
            version,
            auto_install: !sources::sources_for(id).is_empty(),
        }
    }

    pub async fn status_all(&self) -> Vec<ToolStatus> {
        futures_util::future::join_all(ToolId::ALL.map(|id| self.status(id))).await
    }

    pub async fn install(&self, app: &AppHandle, id: ToolId) -> Result<()> {
        {
            let mut busy = self.busy.lock().unwrap();
            if !busy.insert(id) {
                return Err(anyhow!("{} is already being installed", id.display_name()));
            }
        }
        let result = self.install_inner(app, id).await;
        self.busy.lock().unwrap().remove(&id);
        let (phase, message) = match &result {
            Ok(()) => ("done", None),
            Err(e) => ("error", Some(format!("{e:#}"))),
        };
        let _ = app.emit(
            "tools://progress",
            ToolProgress {
                tool: id,
                phase,
                downloaded: 0,
                total: None,
                message,
            },
        );
        result
    }

    async fn install_inner(&self, app: &AppHandle, id: ToolId) -> Result<()> {
        let sources = sources::sources_for(id);
        if sources.is_empty() {
            return Err(anyhow!(
                "{} can't be downloaded automatically on this platform; install it with your package manager",
                id.display_name()
            ));
        }
        for source in sources {
            install::install_source(&self.client, &self.paths.tools_dir, &source, |p| {
                let _ = app.emit(
                    "tools://progress",
                    ToolProgress {
                        tool: id,
                        phase: p.phase,
                        downloaded: p.downloaded,
                        total: p.total,
                        message: None,
                    },
                );
            })
            .await
            .with_context(|| format!("installing {}", id.display_name()))?;
        }
        log::info!("installed {}", id.display_name());
        Ok(())
    }

    /// Latest yt-dlp release tag, read from the `releases/latest` redirect (no API rate limit).
    pub async fn latest_ytdlp_version(&self) -> Result<String> {
        let resp = self
            .client
            .get("https://github.com/yt-dlp/yt-dlp/releases/latest")
            .timeout(Duration::from_secs(30))
            .send()
            .await?
            .error_for_status()?;
        let url = resp.url().to_string();
        url.rsplit("/tag/")
            .next()
            .filter(|t| !t.contains('/'))
            .map(str::to_string)
            .ok_or_else(|| anyhow!("couldn't read latest version from {url}"))
    }

    pub async fn check_ytdlp_update(&self) -> Result<UpdateInfo> {
        let latest = self.latest_ytdlp_version().await?;
        let path = self.locate(ToolId::YtDlp);
        let current = match &path {
            Some(p) => self.version(ToolId::YtDlp, p).await,
            None => None,
        };
        let update_available = match &current {
            Some(c) => version_newer(&latest, c),
            None => true,
        };
        Ok(UpdateInfo {
            current,
            latest,
            update_available,
            managed: path.as_deref().is_none_or(|p| self.is_managed(p)),
        })
    }
}

pub fn parse_version(id: ToolId, text: &str) -> Option<String> {
    let first = text.lines().find(|l| !l.trim().is_empty())?.trim();
    let token = match id {
        ToolId::YtDlp => first.split_whitespace().next(),
        ToolId::Ffmpeg => first.strip_prefix("ffmpeg version ").and_then(|r| r.split_whitespace().next()),
        ToolId::Deno => first.strip_prefix("deno ").and_then(|r| r.split_whitespace().next()),
        ToolId::Aria2 => first.strip_prefix("aria2 version ").and_then(|r| r.split_whitespace().next()),
    };
    token.map(str::to_string)
}

/// Compares dotted numeric versions like `2026.11.30` / `2026.11.30.1`.
pub fn version_newer(candidate: &str, current: &str) -> bool {
    let parse = |v: &str| -> Vec<u64> {
        v.split(|c: char| !c.is_ascii_digit())
            .filter(|s| !s.is_empty())
            .filter_map(|s| s.parse().ok())
            .collect()
    };
    parse(candidate) > parse(current)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_tool_versions() {
        assert_eq!(parse_version(ToolId::YtDlp, "2026.11.30\n").as_deref(), Some("2026.11.30"));
        assert_eq!(
            parse_version(ToolId::Ffmpeg, "ffmpeg version N-118000-gabc Copyright (c) 2000-2026\n").as_deref(),
            Some("N-118000-gabc")
        );
        assert_eq!(
            parse_version(ToolId::Deno, "deno 2.5.6 (stable, release, x86_64-pc-windows-msvc)\nv8 14").as_deref(),
            Some("2.5.6")
        );
        assert_eq!(
            parse_version(ToolId::Aria2, "aria2 version 1.37.0\nCopyright").as_deref(),
            Some("1.37.0")
        );
    }

    #[test]
    fn compares_versions() {
        assert!(version_newer("2026.12.01", "2026.11.30"));
        assert!(version_newer("2026.11.30.1", "2026.11.30"));
        assert!(!version_newer("2026.11.30", "2026.11.30"));
        assert!(!version_newer("2025.01.01", "2026.11.30"));
    }

    #[test]
    fn tool_keys_round_trip() {
        for id in ToolId::ALL {
            assert_eq!(ToolId::from_key(id.key()), Some(id));
            let json = serde_json::to_string(&id).unwrap();
            assert_eq!(json, format!("\"{}\"", id.key()));
        }
    }
}
