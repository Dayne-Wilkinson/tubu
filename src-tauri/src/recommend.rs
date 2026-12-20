//! Picks concrete streams for a video from generic [`DownloadOptions`].
//! Pure functions so the choices are easy to test against saved yt-dlp output.

use anyhow::{Result, bail};
use serde::Serialize;

use crate::options::{
    AutoSubs, Container, DownloadOptions, Mode, TrackSelectionKind, VideoCodec, lang_matches,
};
use crate::options::AudioFormat as TargetAudio;
use crate::probe::{AudioFormat, AudioTrack, VideoFormat, VideoInfo};

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StreamPlan {
    pub format_id: String,
    pub kind: &'static str,
    pub label: String,
    pub size: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub video: Option<VideoFormat>,
    pub audio: Vec<AudioFormat>,
    pub subtitle_langs: Vec<String>,
    pub auto_subtitle_langs: Vec<String>,
    pub format_spec: String,
    pub multi_audio: bool,
    pub estimated_size: Option<u64>,
    pub summary: String,
    pub warnings: Vec<String>,
    pub streams: Vec<StreamPlan>,
}

pub fn plan(info: &VideoInfo, opts: &DownloadOptions) -> Result<Plan> {
    if info.video_formats.is_empty() && info.audio_formats.is_empty() {
        let why = match info.live_status.as_deref() {
            Some("is_upcoming") => "this video hasn't premiered yet",
            Some("post_live") => "the stream recording is still being processed by YouTube",
            _ => "the video may be restricted or unavailable",
        };
        bail!("No downloadable formats: {why}");
    }

    let mut warnings = Vec::new();
    if info.live_status.as_deref() == Some("is_live") {
        warnings.push("This is a live stream; it will be recorded until it ends or you cancel.".into());
    }

    let video = select_video(info, opts, &mut warnings);
    let combined = video.as_ref().is_some_and(|v| v.has_audio);
    let audio = if combined {
        vec![]
    } else {
        select_audio(info, opts, &mut warnings)
    };
    let (subtitle_langs, auto_subtitle_langs) = select_subtitles(info, opts);

    let format_spec = format_spec(opts.mode, video.as_ref(), &audio);
    let multi_audio = audio.len() > 1;

    let mut streams = Vec::new();
    if let Some(v) = &video {
        streams.push(StreamPlan {
            format_id: v.id.clone(),
            kind: if v.has_audio { "combined" } else { "video" },
            label: format!("{} {}", v.label, v.codec),
            size: v.filesize,
        });
    }
    for a in &audio {
        streams.push(StreamPlan {
            format_id: a.id.clone(),
            kind: "audio",
            label: audio_label(a, info),
            size: a.filesize,
        });
    }
    let estimated_size = {
        let known: u64 = streams.iter().filter_map(|s| s.size).sum();
        let video_known = video.as_ref().is_none_or(|v| v.filesize.is_some());
        (video_known && known > 0).then_some(known)
    };

    let summary = summarize(opts, video.as_ref(), &audio, subtitle_langs.len() + auto_subtitle_langs.len());

    Ok(Plan {
        video,
        audio,
        subtitle_langs,
        auto_subtitle_langs,
        format_spec,
        multi_audio,
        estimated_size,
        summary,
        warnings,
        streams,
    })
}

pub fn codec_rank(codec: &str) -> u8 {
    match codec {
        "AV1" => 4,
        "VP9" => 3,
        "HEVC" => 2,
        "H.264" => 1,
        _ => 0,
    }
}

fn wanted_codec(pref: VideoCodec) -> Option<&'static str> {
    match pref {
        VideoCodec::Any => None,
        VideoCodec::Av1 => Some("AV1"),
        VideoCodec::Vp9 => Some("VP9"),
        VideoCodec::H264 => Some("H.264"),
    }
}

fn container_ok(container: Container, codec: &str) -> bool {
    match container {
        Container::Mkv => true,
        Container::Mp4 => matches!(codec, "H.264" | "AV1" | "HEVC"),
        Container::Webm => matches!(codec, "VP9" | "AV1" | "VP8"),
    }
}

fn proto_rank(protocol: &str) -> u8 {
    if protocol.starts_with("m3u8") {
        0
    } else if protocol.contains("dash") {
        1
    } else {
        2
    }
}

fn select_video(info: &VideoInfo, opts: &DownloadOptions, warnings: &mut Vec<String>) -> Option<VideoFormat> {
    if opts.mode == Mode::AudioOnly {
        return None;
    }
    if let Some(id) = &opts.video_format_id
        && let Some(f) = info.video_formats.iter().find(|f| &f.id == id)
    {
        return Some(f.clone());
    }

    let video_only: Vec<&VideoFormat> = info.video_formats.iter().filter(|f| !f.has_audio).collect();
    if video_only.is_empty() {
        let best = info
            .video_formats
            .iter()
            .filter(|f| opts.max_height.is_none_or(|m| f.height.unwrap_or(0) <= m))
            .max_by_key(|f| (f.height, f.tbr.map(|t| t as u64)))
            .or_else(|| info.video_formats.iter().min_by_key(|f| f.height));
        return best.cloned();
    }

    let compatible: Vec<&VideoFormat> = video_only
        .iter()
        .copied()
        .filter(|f| container_ok(opts.container, &f.codec))
        .collect();
    let pool = if compatible.is_empty() { video_only } else { compatible };

    let capped: Vec<&VideoFormat> = match opts.max_height {
        Some(max) => {
            let under: Vec<_> = pool.iter().copied().filter(|f| f.height.unwrap_or(0) <= max).collect();
            if under.is_empty() {
                let smallest = pool.iter().filter_map(|f| f.height).min();
                pool.iter().copied().filter(|f| f.height == smallest).collect()
            } else {
                under
            }
        }
        None => pool,
    };

    let want = wanted_codec(opts.video_codec);
    let best = capped.into_iter().max_by_key(|f| {
        (
            want.is_none_or(|w| f.codec == w),
            f.height.unwrap_or(0),
            f.fps.map(|x| x.round() as u32).unwrap_or(0),
            if opts.prefer_hdr { f.hdr } else { !f.hdr },
            codec_rank(&f.codec),
            proto_rank(&f.protocol),
            f.tbr.map(|t| t as u64).unwrap_or(0),
        )
    })?;

    if let Some(w) = want
        && best.codec != w
    {
        warnings.push(format!("No {w} stream available; using {} instead.", best.codec));
    }
    Some(best.clone())
}

fn tracks_for(info: &VideoInfo, opts: &DownloadOptions) -> Vec<AudioTrack> {
    let tracks = &info.audio_tracks;
    let original = || tracks.iter().filter(|t| t.is_original).take(1).cloned().collect::<Vec<_>>();
    match opts.audio.kind {
        TrackSelectionKind::All => tracks.clone(),
        TrackSelectionKind::Original => original(),
        TrackSelectionKind::None => vec![],
        TrackSelectionKind::Languages => {
            let picked: Vec<AudioTrack> = tracks
                .iter()
                .filter(|t| !t.is_descriptive)
                .filter(|t| {
                    let lang = t.language.as_deref().unwrap_or("und");
                    opts.audio.languages.iter().any(|l| lang_matches(l, lang))
                })
                .cloned()
                .collect();
            if picked.is_empty() { original() } else { picked }
        }
    }
}

fn audio_codec_order(opts: &DownloadOptions) -> &'static [&'static str] {
    match (opts.mode, opts.container, opts.audio_format) {
        (Mode::AudioOnly, _, TargetAudio::M4a) => &["AAC"],
        (Mode::AudioOnly, _, TargetAudio::Opus) => &["Opus"],
        (Mode::AudioOnly, _, _) => &[],
        (_, Container::Mp4, _) => &["AAC"],
        (_, Container::Webm, _) => &["Opus", "Vorbis"],
        (_, Container::Mkv, _) => &["Opus", "AAC"],
    }
}

fn best_format_for_track<'a>(info: &'a VideoInfo, track: &AudioTrack, opts: &DownloadOptions) -> Option<&'a AudioFormat> {
    let order = audio_codec_order(opts);
    let candidates: Vec<&AudioFormat> = info.audio_formats.iter().filter(|a| a.track_key == track.key).collect();
    let has_non_drc = candidates.iter().any(|a| !a.drc);
    candidates
        .into_iter()
        .filter(|a| !(has_non_drc && a.drc))
        .max_by_key(|a| {
            let codec_score = order
                .iter()
                .position(|c| *c == a.codec)
                .map_or(0, |p| order.len() - p);
            (codec_score, a.abr.map(|b| (b * 10.0) as u64).unwrap_or(0))
        })
}

fn select_audio(info: &VideoInfo, opts: &DownloadOptions, warnings: &mut Vec<String>) -> Vec<AudioFormat> {
    if opts.mode == Mode::VideoOnly {
        return vec![];
    }
    if let Some(ids) = &opts.audio_format_ids {
        let explicit: Vec<AudioFormat> = ids
            .iter()
            .filter_map(|id| info.audio_formats.iter().find(|a| &a.id == id).cloned())
            .collect();
        if !explicit.is_empty() || ids.is_empty() {
            return if opts.mode == Mode::AudioOnly { explicit.into_iter().take(1).collect() } else { explicit };
        }
    }

    let mut tracks = tracks_for(info, opts);
    if opts.mode == Mode::AudioOnly && tracks.len() > 1 {
        tracks.sort_by_key(|t| !t.is_original);
        warnings.push(format!(
            "Audio-only downloads keep one track; using {}.",
            tracks[0].language.as_deref().unwrap_or("the original")
        ));
        tracks.truncate(1);
    }
    let mut out: Vec<AudioFormat> = tracks
        .iter()
        .filter_map(|t| best_format_for_track(info, t, opts).cloned())
        .collect();
    if out.is_empty() && opts.audio.kind != TrackSelectionKind::None {
        out = info.audio_formats.iter().filter(|a| !a.drc).take(1).cloned().collect();
    }
    out
}

fn select_subtitles(info: &VideoInfo, opts: &DownloadOptions) -> (Vec<String>, Vec<String>) {
    if opts.mode == Mode::AudioOnly {
        return (vec![], vec![]);
    }
    let manual: Vec<String> = match &opts.subtitle_langs {
        Some(langs) => langs
            .iter()
            .filter(|l| info.subtitles.iter().any(|s| &s.lang == *l))
            .cloned()
            .collect(),
        None => match opts.subtitles.kind {
            TrackSelectionKind::All => info.subtitles.iter().map(|s| s.lang.clone()).collect(),
            TrackSelectionKind::Languages => info
                .subtitles
                .iter()
                .filter(|s| opts.subtitles.languages.iter().any(|l| lang_matches(l, &s.lang)))
                .map(|s| s.lang.clone())
                .collect(),
            TrackSelectionKind::None | TrackSelectionKind::Original => vec![],
        },
    };

    let mut auto: Vec<String> = match &opts.auto_subtitle_langs {
        Some(langs) => langs
            .iter()
            .filter(|l| info.auto_captions.iter().any(|s| &s.lang == *l))
            .cloned()
            .collect(),
        None => match opts.auto_subs {
            AutoSubs::None => vec![],
            AutoSubs::Original => {
                let orig = info
                    .auto_captions
                    .iter()
                    .find(|s| s.is_original)
                    .or_else(|| {
                        let lang = info.language.as_deref()?;
                        info.auto_captions.iter().find(|s| s.lang == lang)
                    });
                orig.filter(|o| !manual.iter().any(|m| lang_matches(m, &o.lang)))
                    .map(|o| vec![o.lang.clone()])
                    .unwrap_or_default()
            }
        },
    };
    if opts.subtitle_langs.is_none() && opts.auto_subtitle_langs.is_none() {
        if let Some(lang) = english_translation_fallback(info, opts, &manual, &auto) {
            auto.push(lang);
        }
    }
    (manual, auto)
}

/// YouTube's auto-translated English track, used only when no uploaded English subtitle exists.
fn english_translation_fallback(
    info: &VideoInfo,
    opts: &DownloadOptions,
    manual: &[String],
    auto: &[String],
) -> Option<String> {
    let wants_english = match opts.subtitles.kind {
        TrackSelectionKind::All => true,
        TrackSelectionKind::Languages => opts.subtitles.languages.iter().any(|l| lang_matches(l, "en")),
        TrackSelectionKind::None | TrackSelectionKind::Original => false,
    };
    if !wants_english || manual.iter().any(|l| lang_matches(l, "en")) {
        return None;
    }
    if auto.iter().any(|l| lang_matches(l, "en")) {
        return None;
    }
    let original = info
        .auto_captions
        .iter()
        .find(|s| s.is_original)
        .map(|s| s.lang.as_str())
        .or(info.language.as_deref())?;
    if lang_matches(original, "en") {
        return None;
    }
    let mut translated: Vec<&crate::probe::SubtitleTrack> = info
        .auto_captions
        .iter()
        .filter(|s| {
            s.auto
                && !s.is_original
                && lang_matches(&s.lang, "en")
                && !lang_matches(&s.lang, original)
        })
        .collect();
    translated.sort_by_key(|s| (s.lang != "en", s.lang.clone()));
    translated.first().map(|s| s.lang.clone())
}

pub fn format_spec(mode: Mode, video: Option<&VideoFormat>, audio: &[AudioFormat]) -> String {
    match (mode, video) {
        (Mode::AudioOnly, _) => match audio.first() {
            Some(a) => format!("{}/ba/b", a.id),
            None => "ba/b".into(),
        },
        (_, Some(v)) if v.has_audio => format!("{}/b", v.id),
        (Mode::VideoOnly, Some(v)) => format!("{}/bv*/b", v.id),
        (_, Some(v)) if audio.is_empty() => format!("{}/bv*+ba/b", v.id),
        (_, Some(v)) => {
            let ids: Vec<&str> = std::iter::once(v.id.as_str()).chain(audio.iter().map(|a| a.id.as_str())).collect();
            format!("{}/bv*+ba/b", ids.join("+"))
        }
        (Mode::VideoOnly, None) => "bv*/b".into(),
        (_, None) => "bv*+ba/b".into(),
    }
}

fn audio_label(a: &AudioFormat, info: &VideoInfo) -> String {
    let track = info.audio_tracks.iter().find(|t| t.key == a.track_key);
    let mut s = match a.language.as_deref() {
        Some(lang) if lang != "und" => format!("{lang} audio"),
        _ => "audio".to_string(),
    };
    if let Some(t) = track.filter(|_| info.audio_tracks.len() > 1) {
        if t.is_original {
            s.push_str(" (original)");
        } else if t.is_descriptive {
            s.push_str(" (descriptive)");
        }
    }
    s.push_str(&format!(" · {}", a.codec));
    s
}

fn summarize(opts: &DownloadOptions, video: Option<&VideoFormat>, audio: &[AudioFormat], subs: usize) -> String {
    let mut parts = Vec::new();
    if let Some(v) = video {
        parts.push(format!("{} {}", v.label, v.codec));
    }
    match audio.len() {
        0 => {}
        1 if opts.mode == Mode::AudioOnly => parts.push(format!(
            "{} audio",
            match opts.audio_format {
                TargetAudio::Best => audio[0].codec.clone(),
                other => other.ytdlp_name().to_uppercase(),
            }
        )),
        1 => parts.push("1 audio track".into()),
        n => parts.push(format!("{n} audio tracks")),
    }
    if subs > 0 {
        parts.push(format!("{subs} subtitle{}", if subs == 1 { "" } else { "s" }));
    }
    if opts.mode != Mode::AudioOnly {
        parts.push(opts.container.ext().to_uppercase());
    }
    parts.join(" · ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::options::{SubtitleMode, TrackSelection};
    use crate::probe::RawInfo;

    fn load(name: &str) -> VideoInfo {
        let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
        let raw: RawInfo = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        VideoInfo::from_raw(&raw)
    }

    #[test]
    fn everything_defaults_pick_best_streams() {
        let info = load("video_basic.json");
        let p = plan(&info, &DownloadOptions::default()).unwrap();
        let v = p.video.as_ref().unwrap();
        assert_eq!(v.id, "401", "2160p AV1 beats 2160p VP9");
        assert_eq!(p.audio.len(), 1);
        assert_eq!(p.audio[0].id, "251", "MKV prefers Opus");
        assert_eq!(p.subtitle_langs, vec!["en"]);
        assert!(p.auto_subtitle_langs.is_empty(), "manual English covers the original auto captions");
        assert_eq!(p.format_spec, "401+251/bv*+ba/b");
        assert!(!p.multi_audio);
        assert_eq!(p.estimated_size, Some(951_000_000 + 10_710_000));
        assert_eq!(p.summary, "2160p AV1 · 1 audio track · 1 subtitle · MKV");
    }

    #[test]
    fn multi_audio_everything_takes_every_track() {
        let info = load("video_multi_audio.json");
        let p = plan(&info, &DownloadOptions::default()).unwrap();
        let ids: Vec<_> = p.audio.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(ids.len(), 4, "en, en descriptive, es, fr");
        assert_eq!(ids[0], "251-0", "original first and DRC variant skipped");
        assert!(ids.contains(&"251-1"));
        assert!(p.multi_audio);
        assert!(p.format_spec.starts_with("315+251-0+"));
        assert_eq!(p.video.as_ref().unwrap().id, "315", "SDR preferred over HDR by default");
        assert_eq!(p.subtitle_langs.len(), 4);
        assert!(p.auto_subtitle_langs.is_empty());
    }

    #[test]
    fn prefer_hdr_picks_hdr_stream() {
        let info = load("video_multi_audio.json");
        let opts = DownloadOptions { prefer_hdr: true, ..Default::default() };
        assert_eq!(plan(&info, &opts).unwrap().video.unwrap().id, "337");
    }

    #[test]
    fn compatible_mp4_preset() {
        let info = load("video_basic.json");
        let opts = crate::options::builtin_presets()
            .into_iter()
            .find(|p| p.id == "builtin:compatible-mp4")
            .unwrap()
            .options;
        let p = plan(&info, &opts).unwrap();
        assert_eq!(p.video.as_ref().unwrap().id, "137");
        assert_eq!(p.audio[0].id, "140", "MP4 prefers AAC");
        assert_eq!(p.format_spec, "137+140/bv*+ba/b");
    }

    #[test]
    fn codec_preference_falls_back_with_warning() {
        let info = load("video_multi_audio.json");
        let opts = DownloadOptions { video_codec: VideoCodec::Av1, ..Default::default() };
        let p = plan(&info, &opts).unwrap();
        assert_eq!(p.video.unwrap().codec, "VP9");
        assert!(p.warnings.iter().any(|w| w.contains("No AV1")));
    }

    #[test]
    fn height_cap_and_language_selection() {
        let info = load("video_multi_audio.json");
        let opts = DownloadOptions {
            max_height: Some(1080),
            audio: TrackSelection { kind: TrackSelectionKind::Languages, languages: vec!["es".into()] },
            subtitles: TrackSelection { kind: TrackSelectionKind::Languages, languages: vec!["en".into(), "ja".into()] },
            ..Default::default()
        };
        let p = plan(&info, &opts).unwrap();
        assert_eq!(p.video.unwrap().height, Some(1080));
        let ids: Vec<_> = p.audio.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(ids, vec!["251-1"]);
        assert_eq!(p.subtitle_langs, vec!["en-US", "ja"]);
    }

    #[test]
    fn unmatched_language_falls_back_to_original() {
        let info = load("video_multi_audio.json");
        let opts = DownloadOptions {
            audio: TrackSelection { kind: TrackSelectionKind::Languages, languages: vec!["de".into()] },
            ..Default::default()
        };
        assert_eq!(plan(&info, &opts).unwrap().audio[0].id, "251-0");
    }

    #[test]
    fn audio_only_keeps_one_track() {
        let info = load("video_multi_audio.json");
        let opts = DownloadOptions { mode: Mode::AudioOnly, audio_format: TargetAudio::M4a, ..Default::default() };
        let p = plan(&info, &opts).unwrap();
        assert!(p.video.is_none());
        assert_eq!(p.audio.len(), 1);
        assert_eq!(p.audio[0].id, "140-0");
        assert_eq!(p.format_spec, "140-0/ba/b");
        assert!(p.subtitle_langs.is_empty());
        assert!(p.warnings.iter().any(|w| w.contains("one track")));
    }

    #[test]
    fn explicit_overrides_win() {
        let info = load("video_multi_audio.json");
        let opts = DownloadOptions {
            video_format_id: Some("137".into()),
            audio_format_ids: Some(vec!["140-1".into(), "251-0".into()]),
            subtitle_langs: Some(vec!["fr".into(), "xx".into()]),
            auto_subtitle_langs: Some(vec!["es".into()]),
            subtitle_mode: SubtitleMode::Separate,
            ..Default::default()
        };
        let p = plan(&info, &opts).unwrap();
        assert_eq!(p.format_spec, "137+140-1+251-0/bv*+ba/b");
        assert_eq!(p.subtitle_langs, vec!["fr"]);
        assert_eq!(p.auto_subtitle_langs, vec!["es"]);
    }

    #[test]
    fn auto_captions_used_when_no_manual_subs() {
        let info = load("video_basic.json");
        let opts = DownloadOptions {
            subtitles: TrackSelection { kind: TrackSelectionKind::None, languages: vec![] },
            ..Default::default()
        };
        let p = plan(&info, &opts).unwrap();
        assert!(p.subtitle_langs.is_empty());
        assert_eq!(p.auto_subtitle_langs, vec!["en-orig"]);
    }

    #[test]
    fn foreign_video_falls_back_to_translated_english() {
        let info = load("video_foreign.json");
        let p = plan(&info, &DownloadOptions::default()).unwrap();
        assert_eq!(p.subtitle_langs, vec!["ja"]);
        assert_eq!(p.auto_subtitle_langs, vec!["en"]);
        assert!(p.summary.contains("2 subtitles"));
    }

    #[test]
    fn uploaded_english_is_preferred_over_auto_translation() {
        let mut info = load("video_foreign.json");
        info.subtitles.push(crate::probe::SubtitleTrack {
            lang: "en-US".into(),
            name: Some("English".into()),
            auto: false,
            is_original: false,
            exts: vec!["vtt".into()],
        });
        let p = plan(&info, &DownloadOptions::default()).unwrap();
        assert!(p.subtitle_langs.iter().any(|l| l == "en-US"));
        assert!(!p.auto_subtitle_langs.iter().any(|l| l == "en"));
    }

    #[test]
    fn english_language_request_falls_back_when_upload_is_missing() {
        let info = load("video_foreign.json");
        let opts = DownloadOptions {
            subtitles: TrackSelection { kind: TrackSelectionKind::Languages, languages: vec!["en".into()] },
            ..Default::default()
        };
        let p = plan(&info, &opts).unwrap();
        assert!(p.subtitle_langs.is_empty());
        assert!(p.auto_subtitle_langs.iter().any(|l| l == "en"));
        assert!(!p.auto_subtitle_langs.iter().any(|l| l == "fr"));
    }

    #[test]
    fn non_english_language_request_does_not_add_translation() {
        let info = load("video_foreign.json");
        let opts = DownloadOptions {
            subtitles: TrackSelection { kind: TrackSelectionKind::Languages, languages: vec!["ja".into()] },
            ..Default::default()
        };
        let p = plan(&info, &opts).unwrap();
        assert_eq!(p.subtitle_langs, vec!["ja"]);
        assert!(p.auto_subtitle_langs.is_empty());
    }

    #[test]
    fn english_video_does_not_treat_auto_english_as_a_translation() {
        let mut info = load("video_basic.json");
        info.subtitles.clear();
        let p = plan(&info, &DownloadOptions::default()).unwrap();
        assert!(p.subtitle_langs.is_empty());
        assert_eq!(p.auto_subtitle_langs, vec!["en-orig"]);
    }

    #[test]
    fn explicit_subtitle_picks_skip_the_english_fallback() {
        let info = load("video_foreign.json");
        let opts = DownloadOptions {
            subtitle_langs: Some(vec!["ja".into()]),
            auto_subtitle_langs: Some(vec![]),
            ..Default::default()
        };
        let p = plan(&info, &opts).unwrap();
        assert_eq!(p.subtitle_langs, vec!["ja"]);
        assert!(p.auto_subtitle_langs.is_empty());
    }

    #[test]
    fn combined_only_video() {
        let info = load("video_combined_only.json");
        let p = plan(&info, &DownloadOptions::default()).unwrap();
        assert_eq!(p.video.as_ref().unwrap().id, "18");
        assert!(p.audio.is_empty());
        assert_eq!(p.format_spec, "18/b");
        assert_eq!(p.streams[0].kind, "combined");
    }

    #[test]
    fn upcoming_video_errors_clearly() {
        let info = load("video_upcoming.json");
        let err = plan(&info, &DownloadOptions::default()).unwrap_err().to_string();
        assert!(err.contains("hasn't premiered"));
    }
}
