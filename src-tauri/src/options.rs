use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    #[default]
    VideoAudio,
    AudioOnly,
    VideoOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum Container {
    #[default]
    Mkv,
    Mp4,
    Webm,
}

impl Container {
    pub fn ext(self) -> &'static str {
        match self {
            Container::Mkv => "mkv",
            Container::Mp4 => "mp4",
            Container::Webm => "webm",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum AudioFormat {
    /// Keep the original stream (no re-encode).
    #[default]
    Best,
    M4a,
    Opus,
    Mp3,
    Flac,
    Wav,
}

impl AudioFormat {
    pub fn ytdlp_name(self) -> &'static str {
        match self {
            AudioFormat::Best => "best",
            AudioFormat::M4a => "m4a",
            AudioFormat::Opus => "opus",
            AudioFormat::Mp3 => "mp3",
            AudioFormat::Flac => "flac",
            AudioFormat::Wav => "wav",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum VideoCodec {
    #[default]
    Any,
    Av1,
    Vp9,
    H264,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum TrackSelectionKind {
    #[default]
    All,
    /// Audio: the original-language track. Subtitles: none.
    Original,
    None,
    Languages,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct TrackSelection {
    pub kind: TrackSelectionKind,
    /// Language codes (primary subtag match: `en` matches `en-US`).
    pub languages: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum AutoSubs {
    None,
    /// Auto-generated captions in the video's original language only.
    #[default]
    Original,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum SubtitleMode {
    #[default]
    Embed,
    Separate,
    Both,
}

/// Everything that controls how a single item is downloaded. Presets store exactly this.
/// The generic fields work for any video (playlists); the `*_ids`/`*_langs` overrides are
/// concrete choices made for one specific video in the advanced panel.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DownloadOptions {
    pub mode: Mode,
    pub container: Container,
    pub audio_format: AudioFormat,
    pub max_height: Option<u32>,
    pub video_codec: VideoCodec,
    pub prefer_hdr: bool,
    pub audio: TrackSelection,
    pub subtitles: TrackSelection,
    pub auto_subs: AutoSubs,
    pub subtitle_mode: SubtitleMode,
    pub embed_thumbnail: bool,
    pub embed_chapters: bool,
    pub embed_metadata: bool,
    pub write_thumbnail: bool,
    pub write_description: bool,
    pub write_info_json: bool,
    /// Set the file's modified time to the upload date.
    pub keep_upload_mtime: bool,

    pub video_format_id: Option<String>,
    pub audio_format_ids: Option<Vec<String>>,
    pub subtitle_langs: Option<Vec<String>>,
    pub auto_subtitle_langs: Option<Vec<String>>,
}

impl Default for DownloadOptions {
    fn default() -> Self {
        Self {
            mode: Mode::VideoAudio,
            container: Container::Mkv,
            audio_format: AudioFormat::Best,
            max_height: None,
            video_codec: VideoCodec::Any,
            prefer_hdr: false,
            audio: TrackSelection::default(),
            subtitles: TrackSelection::default(),
            auto_subs: AutoSubs::Original,
            subtitle_mode: SubtitleMode::Embed,
            embed_thumbnail: true,
            embed_chapters: true,
            embed_metadata: true,
            write_thumbnail: false,
            write_description: false,
            write_info_json: false,
            keep_upload_mtime: false,
            video_format_id: None,
            audio_format_ids: None,
            subtitle_langs: None,
            auto_subtitle_langs: None,
        }
    }
}

impl DownloadOptions {
    /// Drops video-specific overrides so the options can be reused for other videos.
    pub fn generic(&self) -> Self {
        Self {
            video_format_id: None,
            audio_format_ids: None,
            subtitle_langs: None,
            auto_subtitle_langs: None,
            ..self.clone()
        }
    }
}

/// Primary-subtag comparison: `en`, `en-US` and `en_GB` all match each other.
pub fn lang_matches(a: &str, b: &str) -> bool {
    fn primary(s: &str) -> String {
        s.trim_end_matches("-orig")
            .split(['-', '_'])
            .next()
            .unwrap_or("")
            .to_ascii_lowercase()
    }
    let (pa, pb) = (primary(a), primary(b));
    !pa.is_empty() && pa == pb
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Preset {
    pub id: String,
    pub name: String,
    pub description: String,
    pub builtin: bool,
    pub options: DownloadOptions,
}

pub fn builtin_presets() -> Vec<Preset> {
    let everything = DownloadOptions::default();
    vec![
        Preset {
            id: "builtin:everything".into(),
            name: "Everything (MKV)".into(),
            description: "Best video, every audio track, all subtitles, chapters, thumbnail and metadata".into(),
            builtin: true,
            options: everything.clone(),
        },
        Preset {
            id: "builtin:compatible-mp4".into(),
            name: "Compatible MP4".into(),
            description: "H.264 up to 1080p with the original audio. Plays everywhere".into(),
            builtin: true,
            options: DownloadOptions {
                container: Container::Mp4,
                video_codec: VideoCodec::H264,
                max_height: Some(1080),
                audio: TrackSelection {
                    kind: TrackSelectionKind::Original,
                    languages: vec![],
                },
                ..everything.clone()
            },
        },
        Preset {
            id: "builtin:audio-best".into(),
            name: "Audio only (original)".into(),
            description: "Original audio stream without re-encoding".into(),
            builtin: true,
            options: DownloadOptions {
                mode: Mode::AudioOnly,
                audio: TrackSelection {
                    kind: TrackSelectionKind::Original,
                    languages: vec![],
                },
                ..everything.clone()
            },
        },
        Preset {
            id: "builtin:audio-mp3".into(),
            name: "Audio only (MP3)".into(),
            description: "Highest quality MP3 with cover art".into(),
            builtin: true,
            options: DownloadOptions {
                mode: Mode::AudioOnly,
                audio_format: AudioFormat::Mp3,
                audio: TrackSelection {
                    kind: TrackSelectionKind::Original,
                    languages: vec![],
                },
                ..everything
            },
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_matching() {
        assert!(lang_matches("en", "en-US"));
        assert!(lang_matches("en-orig", "en"));
        assert!(lang_matches("pt_BR", "pt-PT"));
        assert!(!lang_matches("en", "es"));
        assert!(!lang_matches("", ""));
    }

    #[test]
    fn options_deserialize_with_defaults() {
        let o: DownloadOptions = serde_json::from_str(r#"{"mode":"audioOnly"}"#).unwrap();
        assert_eq!(o.mode, Mode::AudioOnly);
        assert_eq!(o.container, Container::Mkv);
        assert!(o.embed_thumbnail);
    }

    #[test]
    fn generic_strips_overrides() {
        let o = DownloadOptions {
            video_format_id: Some("137".into()),
            ..Default::default()
        };
        assert_eq!(o.generic().video_format_id, None);
    }
}
