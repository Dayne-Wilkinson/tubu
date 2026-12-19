use std::collections::HashSet;
use std::path::Path;
use std::sync::Mutex;

use anyhow::{Context, Result, anyhow};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::options::{DownloadOptions, Preset, builtin_presets};
use crate::settings::Settings;
use crate::util::now_secs;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryEntry {
    pub id: i64,
    pub video_id: String,
    pub url: String,
    pub title: String,
    pub channel: Option<String>,
    pub thumbnail: Option<String>,
    pub path: Option<String>,
    pub size: Option<u64>,
    pub summary: Option<String>,
    pub playlist: Option<String>,
    pub completed_at: i64,
}

#[derive(Debug, Clone, Default)]
pub struct NewHistory {
    pub video_id: String,
    pub url: String,
    pub title: String,
    pub channel: Option<String>,
    pub thumbnail: Option<String>,
    pub path: Option<String>,
    pub size: Option<u64>,
    pub summary: Option<String>,
    pub playlist: Option<String>,
}

pub struct Store {
    conn: Mutex<Connection>,
}

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS settings (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS presets (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    name        TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    options     TEXT NOT NULL,
    created_at  INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS history (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    video_id     TEXT NOT NULL,
    url          TEXT NOT NULL,
    title        TEXT NOT NULL,
    channel      TEXT,
    thumbnail    TEXT,
    path         TEXT,
    size         INTEGER,
    summary      TEXT,
    playlist     TEXT,
    completed_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_history_video ON history(video_id);
CREATE INDEX IF NOT EXISTS idx_history_completed ON history(completed_at DESC);
"#;

const USER_PRESET_PREFIX: &str = "user:";

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        let conn = Connection::open(path).with_context(|| format!("opening {}", path.display()))?;
        Self::init(conn)
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self> {
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "busy_timeout", 5000)?;
        conn.execute_batch(SCHEMA)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    // ----- settings -----

    pub fn settings(&self) -> Result<Settings> {
        let conn = self.conn.lock().unwrap();
        let json: Option<String> = conn
            .query_row("SELECT value FROM settings WHERE key = 'app'", [], |r| r.get(0))
            .optional()?;
        Ok(json
            .and_then(|j| serde_json::from_str::<Settings>(&j).ok())
            .unwrap_or_default()
            .normalized())
    }

    pub fn save_settings(&self, settings: &Settings) -> Result<Settings> {
        let settings = settings.clone().normalized();
        let json = serde_json::to_string(&settings)?;
        self.conn.lock().unwrap().execute(
            "INSERT INTO settings (key, value) VALUES ('app', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![json],
        )?;
        Ok(settings)
    }

    pub fn update_settings(&self, f: impl FnOnce(&mut Settings)) -> Result<Settings> {
        let mut s = self.settings()?;
        f(&mut s);
        self.save_settings(&s)
    }

    // ----- presets -----

    pub fn presets(&self) -> Result<Vec<Preset>> {
        let mut all = builtin_presets();
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare("SELECT id, name, description, options FROM presets ORDER BY name COLLATE NOCASE")?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
            ))
        })?;
        for row in rows {
            let (id, name, description, options) = row?;
            all.push(Preset {
                id: format!("{USER_PRESET_PREFIX}{id}"),
                name,
                description,
                builtin: false,
                options: serde_json::from_str(&options).unwrap_or_default(),
            });
        }
        Ok(all)
    }

    pub fn preset(&self, id: &str) -> Result<Option<Preset>> {
        Ok(self.presets()?.into_iter().find(|p| p.id == id))
    }

    /// Creates a preset when `id` is empty or builtin, otherwise updates the user preset.
    pub fn save_preset(&self, id: Option<&str>, name: &str, description: &str, options: &DownloadOptions) -> Result<Preset> {
        let name = name.trim();
        if name.is_empty() {
            return Err(anyhow!("preset name can't be empty"));
        }
        let options = options.generic();
        let json = serde_json::to_string(&options)?;
        let conn = self.conn.lock().unwrap();
        let row_id = match id.and_then(|i| i.strip_prefix(USER_PRESET_PREFIX)).and_then(|i| i.parse::<i64>().ok()) {
            Some(row_id) => {
                let n = conn.execute(
                    "UPDATE presets SET name = ?1, description = ?2, options = ?3 WHERE id = ?4",
                    params![name, description, json, row_id],
                )?;
                if n == 0 {
                    return Err(anyhow!("preset not found"));
                }
                row_id
            }
            None => {
                conn.execute(
                    "INSERT INTO presets (name, description, options, created_at) VALUES (?1, ?2, ?3, ?4)",
                    params![name, description, json, now_secs()],
                )?;
                conn.last_insert_rowid()
            }
        };
        Ok(Preset {
            id: format!("{USER_PRESET_PREFIX}{row_id}"),
            name: name.to_string(),
            description: description.to_string(),
            builtin: false,
            options,
        })
    }

    pub fn delete_preset(&self, id: &str) -> Result<()> {
        let row_id = id
            .strip_prefix(USER_PRESET_PREFIX)
            .and_then(|i| i.parse::<i64>().ok())
            .ok_or_else(|| anyhow!("built-in presets can't be deleted"))?;
        self.conn.lock().unwrap().execute("DELETE FROM presets WHERE id = ?1", params![row_id])?;
        Ok(())
    }

    // ----- history -----

    pub fn add_history(&self, h: &NewHistory) -> Result<i64> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO history (video_id, url, title, channel, thumbnail, path, size, summary, playlist, completed_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                h.video_id,
                h.url,
                h.title,
                h.channel,
                h.thumbnail,
                h.path,
                h.size.map(|s| s as i64),
                h.summary,
                h.playlist,
                now_secs()
            ],
        )?;
        Ok(conn.last_insert_rowid())
    }

    pub fn history(&self, query: Option<&str>, limit: u32, offset: u32) -> Result<Vec<HistoryEntry>> {
        let conn = self.conn.lock().unwrap();
        let pattern = format!("%{}%", query.unwrap_or("").trim());
        let mut stmt = conn.prepare(
            "SELECT id, video_id, url, title, channel, thumbnail, path, size, summary, playlist, completed_at
             FROM history
             WHERE title LIKE ?1 OR channel LIKE ?1 OR playlist LIKE ?1 OR video_id LIKE ?1
             ORDER BY completed_at DESC, id DESC
             LIMIT ?2 OFFSET ?3",
        )?;
        let rows = stmt.query_map(params![pattern, limit, offset], |r| {
            Ok(HistoryEntry {
                id: r.get(0)?,
                video_id: r.get(1)?,
                url: r.get(2)?,
                title: r.get(3)?,
                channel: r.get(4)?,
                thumbnail: r.get(5)?,
                path: r.get(6)?,
                size: r.get::<_, Option<i64>>(7)?.map(|s| s as u64),
                summary: r.get(8)?,
                playlist: r.get(9)?,
                completed_at: r.get(10)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Deletes one entry; returns its video id when no other entry still references it.
    pub fn delete_history(&self, id: i64) -> Result<Option<String>> {
        let conn = self.conn.lock().unwrap();
        let video_id: Option<String> = conn
            .query_row("SELECT video_id FROM history WHERE id = ?1", params![id], |r| r.get(0))
            .optional()?;
        conn.execute("DELETE FROM history WHERE id = ?1", params![id])?;
        let Some(video_id) = video_id else { return Ok(None) };
        let still_used = conn
            .prepare("SELECT 1 FROM history WHERE video_id = ?1 LIMIT 1")?
            .exists(params![video_id])?;
        Ok((!still_used).then_some(video_id))
    }

    pub fn clear_history(&self) -> Result<()> {
        self.conn.lock().unwrap().execute("DELETE FROM history", [])?;
        Ok(())
    }

    /// Which of `ids` already appear in the download history.
    pub fn downloaded_ids(&self, ids: &[String]) -> Result<HashSet<String>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare("SELECT 1 FROM history WHERE video_id = ?1 LIMIT 1")?;
        let mut out = HashSet::new();
        for id in ids.iter().filter(|i| !i.is_empty()) {
            if stmt.exists(params![id])? {
                out.insert(id.clone());
            }
        }
        Ok(out)
    }
}

/// Drops video ids from a yt-dlp download archive (`<extractor> <id>` per line).
pub fn remove_from_archive(path: &Path, ids: &[String]) -> Result<()> {
    let Ok(text) = std::fs::read_to_string(path) else { return Ok(()) };
    let kept: Vec<&str> = text
        .lines()
        .filter(|l| {
            let id = l.split_whitespace().nth(1).unwrap_or("");
            !l.trim().is_empty() && !ids.iter().any(|x| x == id)
        })
        .collect();
    let mut out = kept.join("\n");
    if !out.is_empty() {
        out.push('\n');
    }
    std::fs::write(path, out)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::options::Mode;

    #[test]
    fn settings_round_trip() {
        let store = Store::open_in_memory().unwrap();
        assert_eq!(store.settings().unwrap(), Settings::default());
        let saved = store
            .update_settings(|s| {
                s.max_concurrent = 5;
                s.download_dir = Some("D:/Videos".into());
            })
            .unwrap();
        assert_eq!(saved.max_concurrent, 5);
        assert_eq!(store.settings().unwrap().download_dir.as_deref(), Some("D:/Videos"));
    }

    #[test]
    fn presets_crud() {
        let store = Store::open_in_memory().unwrap();
        let builtin_count = store.presets().unwrap().len();
        let opts = DownloadOptions {
            mode: Mode::AudioOnly,
            video_format_id: Some("137".into()),
            ..Default::default()
        };
        let p = store.save_preset(None, "My audio", "desc", &opts).unwrap();
        assert!(p.id.starts_with("user:"));
        assert_eq!(p.options.video_format_id, None, "video-specific overrides are stripped");
        assert_eq!(store.presets().unwrap().len(), builtin_count + 1);

        let updated = store.save_preset(Some(&p.id), "Renamed", "", &opts).unwrap();
        assert_eq!(updated.id, p.id);
        assert_eq!(store.preset(&p.id).unwrap().unwrap().name, "Renamed");

        assert!(store.delete_preset("builtin:everything").is_err());
        store.delete_preset(&p.id).unwrap();
        assert_eq!(store.presets().unwrap().len(), builtin_count);
        assert!(store.save_preset(None, "  ", "", &opts).is_err());
    }

    #[test]
    fn history_queries() {
        let store = Store::open_in_memory().unwrap();
        for (id, title) in [("aaa", "Cats compilation"), ("bbb", "Dogs"), ("ccc", "More cats")] {
            store
                .add_history(&NewHistory {
                    video_id: id.into(),
                    url: format!("https://youtu.be/{id}"),
                    title: title.into(),
                    size: Some(100),
                    ..Default::default()
                })
                .unwrap();
        }
        assert_eq!(store.history(None, 50, 0).unwrap().len(), 3);
        assert_eq!(store.history(Some("cats"), 50, 0).unwrap().len(), 2);
        let ids = store.downloaded_ids(&["aaa".into(), "zzz".into()]).unwrap();
        assert!(ids.contains("aaa") && !ids.contains("zzz"));
        let first = store.history(None, 1, 0).unwrap()[0].clone();
        assert_eq!(store.delete_history(first.id).unwrap(), Some(first.video_id));
        assert_eq!(store.history(None, 50, 0).unwrap().len(), 2);
        store.clear_history().unwrap();
        assert!(store.history(None, 50, 0).unwrap().is_empty());
    }

    #[test]
    fn archive_lines_are_removed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("archive.txt");
        std::fs::write(&path, "youtube aaa\nyoutube bbb\n\nyoutube ccc\n").unwrap();
        remove_from_archive(&path, &["bbb".into()]).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "youtube aaa\nyoutube ccc\n");
        remove_from_archive(&dir.path().join("missing.txt"), &["x".into()]).unwrap();
    }
}
