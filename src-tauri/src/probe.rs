//! Runs `yt-dlp -J` and turns its JSON into the typed model the UI and planner use.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::tools::{ToolId, ToolManager};
use crate::util;

// ---------- raw yt-dlp JSON ----------

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
pub struct RawInfo {
    #[serde(rename = "_type")]
    pub kind: Option<String>,
    pub id: Option<String>,
    pub title: Option<String>,
    pub webpage_url: Option<String>,
    pub original_url: Option<String>,
    pub url: Option<String>,
    pub channel: Option<String>,
    pub uploader: Option<String>,
    pub duration: Option<f64>,
    pub thumbnail: Option<String>,
    pub thumbnails: Option<Vec<RawThumb>>,
    pub upload_date: Option<String>,
    pub view_count: Option<f64>,
    pub live_status: Option<String>,
    pub is_live: Option<bool>,
    pub language: Option<String>,
    pub formats: Option<Vec<RawFormat>>,
    pub subtitles: Option<HashMap<String, Vec<RawSub>>>,
    pub automatic_captions: Option<HashMap<String, Vec<RawSub>>>,
    pub chapters: Option<Vec<Value>>,
    pub entries: Option<Vec<Value>>,
    pub playlist_count: Option<f64>,
    pub availability: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
pub struct RawThumb {
    pub url: Option<String>,
    pub width: Option<f64>,
    pub height: Option<f64>,
    pub preference: Option<f64>,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
pub struct RawFormat {
    pub format_id: String,
    pub ext: Option<String>,
    pub vcodec: Option<String>,
    pub acodec: Option<String>,
    pub width: Option<f64>,
    pub height: Option<f64>,
    pub fps: Option<f64>,
    pub tbr: Option<f64>,
    pub abr: Option<f64>,
    pub vbr: Option<f64>,
    pub asr: Option<f64>,
    pub audio_channels: Option<f64>,
    pub filesize: Option<f64>,
    pub filesize_approx: Option<f64>,
    pub format_note: Option<String>,
    pub language: Option<String>,
    pub language_preference: Option<f64>,
    pub protocol: Option<String>,
    pub dynamic_range: Option<String>,
    pub has_drm: Option<Value>,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
pub struct RawSub {
    pub ext: Option<String>,
    pub name: Option<String>,
}

// ---------- typed model sent to the UI ----------

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct VideoFormat {
    pub id: String,
    pub ext: String,
    pub codec: String,
    pub codec_raw: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub fps: Option<f64>,
    pub tbr: Option<f64>,
    pub filesize: Option<u64>,
    pub filesize_approx: bool,
    pub hdr: bool,
    pub dynamic_range: Option<String>,
    pub has_audio: bool,
    pub protocol: String,
    pub label: String,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AudioFormat {
    pub id: String,
    pub ext: String,
    pub codec: String,
    pub abr: Option<f64>,
    pub asr: Option<u32>,
    pub channels: Option<u32>,
    pub filesize: Option<u64>,
    pub filesize_approx: bool,
    pub language: Option<String>,
    pub note: Option<String>,
    pub drc: bool,
    pub track_key: String,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AudioTrack {
    /// Language plus a `:desc` suffix for audio-description tracks; `und` when unknown.
    pub key: String,
    pub language: Option<String>,
    pub note: Option<String>,
    pub is_original: bool,
    pub is_descriptive: bool,
    pub is_auto_dub: bool,
    pub format_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SubtitleTrack {
    pub lang: String,
    pub name: Option<String>,
    pub auto: bool,
    /// Auto captions in the spoken language (`xx-orig`), as opposed to machine translations.
    pub is_original: bool,
    pub exts: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoInfo {
    pub id: String,
    pub url: String,
    pub title: String,
    pub channel: Option<String>,
    pub duration: Option<f64>,
    pub thumbnail: Option<String>,
    pub upload_date: Option<String>,
    pub view_count: Option<u64>,
    pub live_status: Option<String>,
    pub language: Option<String>,
    pub video_formats: Vec<VideoFormat>,
    pub audio_formats: Vec<AudioFormat>,
    pub audio_tracks: Vec<AudioTrack>,
    pub subtitles: Vec<SubtitleTrack>,
    pub auto_captions: Vec<SubtitleTrack>,
    pub chapter_count: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistEntry {
    pub index: usize,
    pub id: String,
    pub url: String,
    pub title: String,
    pub channel: Option<String>,
    pub duration: Option<f64>,
    pub thumbnail: Option<String>,
    pub unavailable: bool,
    pub already_downloaded: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistInfo {
    pub id: String,
    pub url: String,
    pub title: String,
    pub channel: Option<String>,
    pub thumbnail: Option<String>,
    pub entries: Vec<PlaylistEntry>,
}

// ---------- conversion ----------

fn non_empty(s: &Option<String>) -> Option<String> {
    s.as_ref().filter(|v| !v.is_empty() && v.as_str() != "none").cloned()
}

fn to_u32(v: Option<f64>) -> Option<u32> {
    v.filter(|n| *n > 0.0).map(|n| n.round() as u32)
}

pub fn short_vcodec(raw: &str) -> String {
    let r = raw.to_ascii_lowercase();
    if r.starts_with("av01") {
        "AV1"
    } else if r.starts_with("vp09") || r.starts_with("vp9") {
        "VP9"
    } else if r.starts_with("avc") || r.starts_with("h264") {
        "H.264"
    } else if r.starts_with("hev") || r.starts_with("hvc") || r.starts_with("h265") {
        "HEVC"
    } else if r.starts_with("vp8") {
        "VP8"
    } else {
        return raw.to_string();
    }
    .to_string()
}

pub fn short_acodec(raw: &str) -> String {
    let r = raw.to_ascii_lowercase();
    if r.starts_with("opus") {
        "Opus"
    } else if r.starts_with("mp4a") || r.starts_with("aac") {
        "AAC"
    } else if r.starts_with("ac-3") || r.starts_with("ac3") {
        "AC-3"
    } else if r.starts_with("ec-3") || r.starts_with("eac3") {
        "E-AC-3"
    } else if r.starts_with("vorbis") {
        "Vorbis"
    } else if r.starts_with("mp3") {
        "MP3"
    } else if r.starts_with("flac") {
        "FLAC"
    } else {
        return raw.to_string();
    }
    .to_string()
}

fn size_of(f: &RawFormat) -> (Option<u64>, bool) {
    match (f.filesize, f.filesize_approx) {
        (Some(s), _) if s > 0.0 => (Some(s as u64), false),
        (_, Some(s)) if s > 0.0 => (Some(s as u64), true),
        _ => (None, false),
    }
}

fn is_drm(f: &RawFormat) -> bool {
    matches!(&f.has_drm, Some(Value::Bool(true)))
}

fn best_thumbnail(info: &RawInfo) -> Option<String> {
    if let Some(t) = non_empty(&info.thumbnail) {
        return Some(t);
    }
    info.thumbnails.as_ref().and_then(|thumbs| {
        thumbs
            .iter()
            .filter(|t| t.url.is_some())
            .max_by(|a, b| {
                let score = |t: &RawThumb| {
                    (t.preference.unwrap_or(0.0), t.width.unwrap_or(0.0) * t.height.unwrap_or(0.0))
                };
                score(a).partial_cmp(&score(b)).unwrap_or(std::cmp::Ordering::Equal)
            })
            .and_then(|t| t.url.clone())
    })
}

fn video_label(height: Option<u32>, width: Option<u32>, fps: Option<f64>, hdr: bool) -> String {
    let mut s = match (height, width) {
        (Some(h), Some(w)) if w < h => format!("{w}p"),
        (Some(h), _) => format!("{h}p"),
        _ => "Unknown".into(),
    };
    if let Some(f) = fps
        && f > 30.5
    {
        s.push_str(&format!("{}", f.round() as u32));
    }
    if hdr {
        s.push_str(" HDR");
    }
    s
}

fn audio_track_key(language: &Option<String>, descriptive: bool) -> String {
    let lang = language.clone().unwrap_or_else(|| "und".into());
    if descriptive {
        format!("{lang}:desc")
    } else {
        lang
    }
}

impl VideoInfo {
    pub fn from_raw(raw: &RawInfo) -> Self {
        let formats = raw.formats.clone().unwrap_or_default();
        let mut video_formats = Vec::new();
        let mut audio_formats = Vec::new();
        let mut tracks: Vec<AudioTrack> = Vec::new();

        for f in formats.iter().filter(|f| !is_drm(f)) {
            let vcodec = non_empty(&f.vcodec);
            let acodec = non_empty(&f.acodec);
            let ext = f.ext.clone().unwrap_or_default();
            if ext == "mhtml" {
                continue;
            }
            let (filesize, approx) = size_of(f);
            let protocol = f.protocol.clone().unwrap_or_else(|| "https".into());
            if let Some(vc) = &vcodec {
                let hdr = f
                    .dynamic_range
                    .as_deref()
                    .is_some_and(|d| !d.eq_ignore_ascii_case("SDR"));
                let (height, width) = (to_u32(f.height), to_u32(f.width));
                video_formats.push(VideoFormat {
                    id: f.format_id.clone(),
                    ext,
                    codec: short_vcodec(vc),
                    codec_raw: vc.clone(),
                    width,
                    height,
                    fps: f.fps,
                    tbr: f.tbr,
                    filesize,
                    filesize_approx: approx,
                    hdr,
                    dynamic_range: f.dynamic_range.clone(),
                    has_audio: acodec.is_some(),
                    protocol,
                    label: video_label(height, width, f.fps, hdr),
                });
            } else if let Some(ac) = &acodec {
                let note = f.format_note.clone();
                let note_lc = note.clone().unwrap_or_default().to_ascii_lowercase();
                let descriptive = note_lc.contains("descriptive");
                let drc = f.format_id.ends_with("-drc") || note_lc.contains("drc");
                let key = audio_track_key(&f.language, descriptive);
                let is_original = note_lc.contains("original")
                    || f.language_preference.is_some_and(|p| p >= 10.0);
                let is_auto_dub = note_lc.contains("dubbed-auto") || note_lc.contains("auto-dub");
                match tracks.iter_mut().find(|t| t.key == key) {
                    Some(t) => {
                        t.format_ids.push(f.format_id.clone());
                        t.is_original |= is_original;
                    }
                    None => tracks.push(AudioTrack {
                        key: key.clone(),
                        language: f.language.clone(),
                        note: clean_audio_note(note.as_deref()),
                        is_original,
                        is_descriptive: descriptive,
                        is_auto_dub,
                        format_ids: vec![f.format_id.clone()],
                    }),
                }
                audio_formats.push(AudioFormat {
                    id: f.format_id.clone(),
                    ext,
                    codec: short_acodec(ac),
                    abr: f.abr.or(f.tbr),
                    asr: to_u32(f.asr),
                    channels: to_u32(f.audio_channels),
                    filesize,
                    filesize_approx: approx,
                    language: f.language.clone(),
                    note,
                    drc,
                    track_key: key,
                });
            }
        }

        if !tracks.iter().any(|t| t.is_original) {
            let pick = raw
                .language
                .as_ref()
                .and_then(|l| tracks.iter().position(|t| t.language.as_deref() == Some(l.as_str())))
                .or_else(|| tracks.iter().position(|t| !t.is_descriptive));
            if let Some(i) = pick {
                tracks[i].is_original = true;
            }
        }
        tracks.sort_by_key(|t| (!t.is_original, t.is_descriptive, t.key.clone()));

        video_formats.sort_by_key(|f| {
            std::cmp::Reverse((
                f.height,
                f.fps.map(|x| x.round() as u32),
                crate::recommend::codec_rank(&f.codec),
                f.tbr.map(|t| t as u64),
            ))
        });
        audio_formats.sort_by(|a, b| {
            b.abr
                .partial_cmp(&a.abr)
                .unwrap_or(std::cmp::Ordering::Equal)
        });

        let subtitles = sub_tracks(raw.subtitles.as_ref(), false);
        let auto_captions = sub_tracks(raw.automatic_captions.as_ref(), true);

        VideoInfo {
            id: raw.id.clone().unwrap_or_default(),
            url: non_empty(&raw.webpage_url)
                .or_else(|| non_empty(&raw.original_url))
                .or_else(|| non_empty(&raw.url))
                .unwrap_or_default(),
            title: raw.title.clone().unwrap_or_else(|| "Untitled".into()),
            channel: non_empty(&raw.channel).or_else(|| non_empty(&raw.uploader)),
            duration: raw.duration,
            thumbnail: best_thumbnail(raw),
            upload_date: raw.upload_date.clone(),
            view_count: raw.view_count.map(|v| v as u64),
            live_status: raw.live_status.clone(),
            language: raw.language.clone(),
            video_formats,
            audio_formats,
            audio_tracks: tracks,
            subtitles,
            auto_captions,
            chapter_count: raw.chapters.as_ref().map_or(0, Vec::len),
        }
    }
}

/// YouTube notes look like "English (US) original (default), medium"; keep the descriptive part.
fn clean_audio_note(note: Option<&str>) -> Option<String> {
    let parts: Vec<&str> = note?
        .split(", ")
        .map(str::trim)
        .filter(|p| {
            !p.is_empty()
                && !matches!(
                    p.to_ascii_lowercase().as_str(),
                    "low" | "medium" | "high" | "ultralow" | "drc"
                )
        })
        .collect();
    (!parts.is_empty()).then(|| parts.join(", "))
}

fn sub_tracks(map: Option<&HashMap<String, Vec<RawSub>>>, auto: bool) -> Vec<SubtitleTrack> {
    let Some(map) = map else { return vec![] };
    let mut out: Vec<SubtitleTrack> = map
        .iter()
        .filter(|(lang, _)| lang.as_str() != "live_chat" && lang.as_str() != "rechat")
        .map(|(lang, subs)| SubtitleTrack {
            lang: lang.clone(),
            name: subs.iter().find_map(|s| s.name.clone()),
            auto,
            is_original: auto && lang.ends_with("-orig"),
            exts: subs.iter().filter_map(|s| s.ext.clone()).collect(),
        })
        .collect();
    out.sort_by(|a, b| (!a.is_original, &a.lang).cmp(&(!b.is_original, &b.lang)));
    out
}

impl PlaylistInfo {
    pub fn from_raw(raw: &RawInfo) -> Self {
        let entries = raw
            .entries
            .as_deref()
            .unwrap_or_default()
            .iter()
            .filter_map(|v| serde_json::from_value::<RawInfo>(v.clone()).ok())
            .enumerate()
            .map(|(i, e)| {
                let id = e.id.clone().unwrap_or_default();
                let url = non_empty(&e.url)
                    .filter(|u| u.starts_with("http"))
                    .or_else(|| non_empty(&e.webpage_url))
                    .unwrap_or_else(|| format!("https://www.youtube.com/watch?v={id}"));
                let title = e.title.clone().unwrap_or_else(|| id.clone());
                let unavailable = matches!(title.as_str(), "[Private video]" | "[Deleted video]")
                    || matches!(e.availability.as_deref(), Some("private") | Some("needs_auth") | Some("premium_only") | Some("subscriber_only"));
                PlaylistEntry {
                    index: i + 1,
                    id,
                    url,
                    title,
                    channel: non_empty(&e.channel).or_else(|| non_empty(&e.uploader)),
                    duration: e.duration,
                    thumbnail: best_thumbnail(&e),
                    unavailable,
                    already_downloaded: false,
                }
            })
            .collect();
        PlaylistInfo {
            id: raw.id.clone().unwrap_or_default(),
            url: non_empty(&raw.webpage_url)
                .or_else(|| non_empty(&raw.original_url))
                .unwrap_or_default(),
            title: raw.title.clone().unwrap_or_else(|| "Playlist".into()),
            channel: non_empty(&raw.channel).or_else(|| non_empty(&raw.uploader)),
            thumbnail: best_thumbnail(raw),
            entries,
        }
    }
}

pub fn is_playlist(raw: &RawInfo) -> bool {
    matches!(raw.kind.as_deref(), Some("playlist") | Some("multi_video")) && raw.formats.is_none()
}

// ---------- running yt-dlp ----------

/// A probed video kept on disk so the download can reuse it with `--load-info-json`.
#[derive(Clone)]
pub struct Probed {
    pub raw: Arc<RawInfo>,
    pub info_path: PathBuf,
    pub at: Instant,
}

pub const PROBE_TTL: Duration = Duration::from_secs(20 * 60);

pub struct ProbeCache {
    dir: PathBuf,
    entries: Mutex<HashMap<String, Probed>>,
}

impl ProbeCache {
    pub fn new(dir: PathBuf) -> Self {
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(&dir);
        Self {
            dir,
            entries: Mutex::new(HashMap::new()),
        }
    }

    pub fn get(&self, url: &str) -> Option<Probed> {
        let map = self.entries.lock().unwrap();
        map.get(url).filter(|p| p.at.elapsed() < PROBE_TTL).cloned()
    }

    pub fn invalidate(&self, url: &str) {
        self.entries.lock().unwrap().remove(url);
    }

    fn insert(&self, keys: &[&str], probed: Probed) {
        let mut map = self.entries.lock().unwrap();
        map.retain(|_, p| p.at.elapsed() < PROBE_TTL);
        for k in keys.iter().filter(|k| !k.is_empty()) {
            map.insert(k.to_string(), probed.clone());
        }
    }
}

pub struct ProbeOutput {
    pub raw: RawInfo,
    pub json: Vec<u8>,
}

pub async fn run_probe(tools: &ToolManager, url: &str, playlist: Option<bool>) -> Result<ProbeOutput> {
    let ytdlp = tools.require(ToolId::YtDlp)?;
    let mut cmd = util::command(&ytdlp);
    cmd.args(["--ignore-config", "-J", "--flat-playlist", "--no-warnings", "--color", "never"]);
    match playlist {
        Some(true) => {
            cmd.arg("--yes-playlist");
        }
        Some(false) => {
            cmd.arg("--no-playlist");
        }
        None => {}
    }
    cmd.arg("--").arg(url);
    cmd.env("PATH", tools.child_path_env())
        .env("PYTHONIOENCODING", "utf-8")
        .env("PYTHONUTF8", "1")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let out = tokio::time::timeout(Duration::from_secs(180), cmd.output())
        .await
        .map_err(|_| anyhow!("timed out fetching video information"))?
        .context("running yt-dlp")?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        bail!("{}", friendly_error(&stderr));
    }
    let raw: RawInfo = serde_json::from_slice(&out.stdout).context("parsing yt-dlp output")?;
    Ok(ProbeOutput {
        raw,
        json: out.stdout,
    })
}

/// Probes a single video, reusing a fresh cached copy when available.
pub async fn probe_video(tools: &ToolManager, cache: &ProbeCache, url: &str, fresh: bool) -> Result<Probed> {
    if !fresh && let Some(p) = cache.get(url) {
        return Ok(p);
    }
    let out = run_probe(tools, url, Some(false)).await?;
    if is_playlist(&out.raw) {
        bail!("expected a single video but got a playlist");
    }
    Ok(store_probe(cache, url, out))
}

pub fn store_probe(cache: &ProbeCache, url: &str, out: ProbeOutput) -> Probed {
    let id = out.raw.id.clone().unwrap_or_else(|| "video".into());
    let safe: String = id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').collect();
    let info_path = cache.dir.join(format!("{safe}-{}.info.json", util::now_secs()));
    let _ = std::fs::write(&info_path, &out.json);
    let webpage = out.raw.webpage_url.clone().unwrap_or_default();
    let probed = Probed {
        raw: Arc::new(out.raw),
        info_path,
        at: Instant::now(),
    };
    cache.insert(&[url, &webpage], probed.clone());
    probed
}

/// Turns yt-dlp's stderr into something worth showing a user.
pub fn friendly_error(stderr: &str) -> String {
    let line = stderr
        .lines()
        .rev()
        .find(|l| l.contains("ERROR:"))
        .or_else(|| stderr.lines().rev().find(|l| !l.trim().is_empty()))
        .unwrap_or("yt-dlp failed")
        .trim();
    let msg = line.split_once("ERROR:").map_or(line, |(_, r)| r).trim();
    let msg = msg
        .strip_prefix("[youtube] ")
        .or_else(|| msg.strip_prefix("[generic] "))
        .unwrap_or(msg);
    let msg = match msg.split_once(": ") {
        Some((id, rest)) if id.len() == 11 && !id.contains(' ') => rest,
        _ => msg,
    };
    if msg.contains("Sign in to confirm") {
        return format!("{msg} (YouTube is asking for verification; try again later or update yt-dlp)");
    }
    msg.to_string()
}

pub fn info_path_ok(p: &Probed) -> bool {
    Path::new(&p.info_path).is_file()
}

#[cfg(test)]
mod tests {
    use super::*;

    pub fn load(name: &str) -> RawInfo {
        let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    #[test]
    fn parses_single_video() {
        let raw = load("video_basic.json");
        assert!(!is_playlist(&raw));
        let v = VideoInfo::from_raw(&raw);
        assert_eq!(v.id, "aaaaaaaaaaa");
        assert_eq!(v.title, "Basic Test Video");
        assert_eq!(v.video_formats[0].height, Some(2160));
        assert_eq!(v.video_formats[0].codec, "AV1");
        assert!(v.video_formats.iter().all(|f| f.ext != "mhtml"));
        assert_eq!(v.audio_tracks.len(), 1);
        assert!(v.audio_tracks[0].is_original);
        assert_eq!(v.chapter_count, 2);
        assert_eq!(v.subtitles.len(), 1);
        assert!(v.auto_captions.iter().any(|s| s.lang == "en-orig" && s.is_original));
    }

    #[test]
    fn foreign_auto_english_is_not_original() {
        let v = VideoInfo::from_raw(&load("video_foreign.json"));
        let en = v.auto_captions.iter().find(|s| s.lang == "en").unwrap();
        assert!(en.auto);
        assert!(!en.is_original);
        assert!(v.auto_captions.iter().any(|s| s.lang == "ja-orig" && s.is_original));
        assert_eq!(v.subtitles.iter().map(|s| s.lang.as_str()).collect::<Vec<_>>(), vec!["ja"]);
    }

    #[test]
    fn groups_multi_audio_tracks() {
        let v = VideoInfo::from_raw(&load("video_multi_audio.json"));
        let keys: Vec<_> = v.audio_tracks.iter().map(|t| t.key.as_str()).collect();
        assert_eq!(keys[0], "en-US", "original track sorts first");
        assert!(keys.contains(&"es"));
        assert!(keys.contains(&"fr"));
        assert!(keys.contains(&"en-US:desc"));
        let en = &v.audio_tracks[0];
        assert!(en.is_original);
        assert_eq!(en.format_ids.len(), 3, "opus, aac and drc variants");
        assert!(v.audio_tracks.iter().any(|t| t.is_auto_dub));
        assert!(v.audio_formats.iter().any(|a| a.drc));
    }

    #[test]
    fn falls_back_to_info_language_for_original() {
        let mut raw = load("video_basic.json");
        for f in raw.formats.as_mut().unwrap() {
            f.format_note = Some("medium".into());
            f.language_preference = None;
        }
        let v = VideoInfo::from_raw(&raw);
        assert!(v.audio_tracks[0].is_original);
    }

    #[test]
    fn parses_flat_playlist() {
        let raw = load("playlist.json");
        assert!(is_playlist(&raw));
        let p = PlaylistInfo::from_raw(&raw);
        assert_eq!(p.title, "Test Playlist");
        assert_eq!(p.entries.len(), 3);
        assert_eq!(p.entries[0].index, 1);
        assert_eq!(p.entries[0].url, "https://www.youtube.com/watch?v=vid00000001");
        assert!(p.entries[2].unavailable);
    }

    #[test]
    fn friendly_errors() {
        let e = "WARNING: x\nERROR: [youtube] dQw4w9WgXcQ: Video unavailable. This video is private\n";
        assert_eq!(friendly_error(e), "Video unavailable. This video is private");
        assert_eq!(friendly_error("ERROR: Unsupported URL: https://x"), "Unsupported URL: https://x");
    }

    #[test]
    fn cleans_audio_notes() {
        assert_eq!(clean_audio_note(Some("English (US) original (default), medium")).as_deref(), Some("English (US) original (default)"));
        assert_eq!(clean_audio_note(Some("medium")), None);
    }
}
