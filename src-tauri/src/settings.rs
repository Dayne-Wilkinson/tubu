use std::collections::HashMap;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// Default destination folder. `None` until first run picks the OS Downloads/Tubu folder.
    pub download_dir: Option<String>,
    pub max_concurrent: u32,
    /// yt-dlp `-N`: parallel fragment downloads for DASH/HLS streams.
    pub fragments: u32,
    pub use_aria2: bool,
    pub aria2_connections: u32,
    /// e.g. "5M" or "500K"; empty/None means unlimited.
    pub rate_limit: Option<String>,
    /// Automatic retries for a failed download, run from the back of the queue.
    pub auto_retries: u32,
    pub theme: String,
    pub auto_update_ytdlp: bool,
    pub last_update_check: Option<i64>,
    /// Check for new Tubu versions and download them in the background.
    pub auto_update_app: bool,
    /// Output template for single videos (yt-dlp syntax).
    pub filename_template: String,
    pub playlist_subfolder: bool,
    pub playlist_numbering: bool,
    /// Record downloads in a yt-dlp archive and skip anything already downloaded.
    pub use_archive: bool,
    pub default_preset: String,
    pub show_auto_translated: bool,
    /// Tool id -> absolute path to a user-chosen binary.
    pub tool_overrides: HashMap<String, String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            download_dir: None,
            max_concurrent: 3,
            fragments: 8,
            use_aria2: true,
            aria2_connections: 16,
            rate_limit: None,
            auto_retries: 2,
            theme: "dark".into(),
            auto_update_ytdlp: true,
            last_update_check: None,
            auto_update_app: true,
            filename_template: "%(title)s [%(id)s].%(ext)s".into(),
            playlist_subfolder: true,
            playlist_numbering: true,
            use_archive: true,
            default_preset: "builtin:everything".into(),
            show_auto_translated: false,
            tool_overrides: HashMap::new(),
        }
    }
}

impl Settings {
    pub fn normalized(mut self) -> Self {
        self.max_concurrent = self.max_concurrent.clamp(1, 10);
        self.fragments = self.fragments.clamp(1, 32);
        self.aria2_connections = self.aria2_connections.clamp(1, 16);
        self.auto_retries = self.auto_retries.min(5);
        if self.filename_template.trim().is_empty() {
            self.filename_template = Settings::default().filename_template;
        }
        if let Some(r) = &self.rate_limit
            && r.trim().is_empty()
        {
            self.rate_limit = None;
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
