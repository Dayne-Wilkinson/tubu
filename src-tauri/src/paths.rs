use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::Serialize;

/// Where Tubu keeps its data. In portable mode everything lives beside the executable.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppPaths {
    pub portable: bool,
    pub exe_dir: PathBuf,
    pub data_dir: PathBuf,
    pub tools_dir: PathBuf,
    pub temp_dir: PathBuf,
    pub log_dir: PathBuf,
    pub db_path: PathBuf,
    pub archive_path: PathBuf,
}

pub fn exe_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Portable mode is enabled by a `portable` (or `portable.txt`) marker file or a `data` folder next to the exe.
pub fn is_portable(exe_dir: &Path) -> bool {
    exe_dir.join("portable").exists()
        || exe_dir.join("portable.txt").exists()
        || exe_dir.join("data").is_dir()
}

pub fn portable_data_dir(exe_dir: &Path) -> PathBuf {
    exe_dir.join("data")
}

impl AppPaths {
    pub fn resolve(installed_data_dir: PathBuf) -> Result<Self> {
        let exe_dir = exe_dir();
        let portable = is_portable(&exe_dir);
        let data_dir = if portable {
            portable_data_dir(&exe_dir)
        } else {
            installed_data_dir
        };
        Self::from_data_dir(exe_dir, data_dir, portable)
    }

    pub fn from_data_dir(exe_dir: PathBuf, data_dir: PathBuf, portable: bool) -> Result<Self> {
        let paths = Self {
            portable,
            exe_dir,
            tools_dir: data_dir.join("tools"),
            temp_dir: data_dir.join("temp"),
            log_dir: data_dir.join("logs"),
            db_path: data_dir.join("tubu.db"),
            archive_path: data_dir.join("archive.txt"),
            data_dir,
        };
        for dir in [
            &paths.data_dir,
            &paths.tools_dir,
            &paths.temp_dir,
            &paths.log_dir,
        ] {
            std::fs::create_dir_all(dir)
                .with_context(|| format!("creating {}", dir.display()))?;
        }
        Ok(paths)
    }

    pub fn job_temp_dir(&self, job_id: u64) -> PathBuf {
        self.temp_dir.join(format!("job-{job_id}"))
    }

    pub fn probe_dir(&self) -> PathBuf {
        self.temp_dir.join("probe")
    }
}

/// Makes a string safe to use as a single path component on every platform.
pub fn sanitize_component(name: &str) -> String {
    let mut out: String = name
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    out = out.trim().trim_end_matches(['.', ' ']).to_string();
    if out.chars().count() > 120 {
        out = out.chars().take(120).collect::<String>().trim_end().to_string();
    }
    const RESERVED: [&str; 22] = [
        "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
        "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
    ];
    if out.is_empty() || RESERVED.iter().any(|r| r.eq_ignore_ascii_case(&out)) {
        out = format!("_{out}");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_names() {
        assert_eq!(sanitize_component("My: Playlist / 2024?"), "My_ Playlist _ 2024_");
        assert_eq!(sanitize_component("trailing dots..."), "trailing dots");
        assert_eq!(sanitize_component("CON"), "_CON");
        assert_eq!(sanitize_component(""), "_");
    }

    #[test]
    fn portable_detection() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!is_portable(dir.path()));
        std::fs::write(dir.path().join("portable"), "").unwrap();
        assert!(is_portable(dir.path()));
    }

    #[test]
    fn creates_layout() {
        let dir = tempfile::tempdir().unwrap();
        let p = AppPaths::from_data_dir(dir.path().into(), dir.path().join("data"), true).unwrap();
        assert!(p.tools_dir.is_dir());
        assert!(p.temp_dir.is_dir());
        assert_eq!(p.job_temp_dir(7), p.temp_dir.join("job-7"));
    }
}
