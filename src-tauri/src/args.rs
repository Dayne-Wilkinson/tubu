//! Builds the yt-dlp command line for one download from a [`Plan`] and the user's options.

use std::path::Path;

use crate::options::{AudioFormat, Container, DownloadOptions, Mode, SubtitleMode};
use crate::recommend::Plan;

pub const PROGRESS_PREFIX: &str = "[tubu]";
pub const POSTPROCESS_PREFIX: &str = "[tubu-pp]";

pub enum Input<'a> {
    InfoJson(&'a Path),
    Url(&'a str),
}

pub struct ArgsContext<'a> {
    pub input: Input<'a>,
    pub output_dir: &'a Path,
    pub output_template: &'a str,
    pub temp_dir: &'a Path,
    pub ffmpeg_dir: Option<&'a Path>,
    /// Connections per download when aria2c is enabled and installed.
    pub aria2_connections: Option<u32>,
    pub fragments: u32,
    pub rate_limit: Option<&'a str>,
    pub archive: Option<&'a Path>,
    pub print_file: &'a Path,
    /// Gentler settings for retries and while YouTube is rate-limiting: one connection, no aria2c.
    pub slow: bool,
}

fn path_str(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

/// yt-dlp treats each `--sub-langs` entry as a regex.
fn regex_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if r"\.^$|?*+()[]{}".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

pub fn build_args(ctx: &ArgsContext, plan: &Plan, opts: &DownloadOptions) -> Vec<String> {
    let mut a: Vec<String> = Vec::new();
    let mut push = |items: &[&str]| a.extend(items.iter().map(|s| s.to_string()));

    push(&["--ignore-config", "--newline", "--progress", "--color", "never", "--no-playlist"]);
    push(&[
        "--progress-template",
        &format!(r#"download:{PROGRESS_PREFIX}{{"p":%(progress)j,"f":%(info.format_id)j}}"#),
        "--progress-template",
        &format!(r#"postprocess:{POSTPROCESS_PREFIX}{{"pp":%(progress.postprocessor)j,"s":%(progress.status)j}}"#),
    ]);

    push(&["-f", &plan.format_spec]);
    if plan.multi_audio {
        push(&["--audio-multistreams"]);
    }

    let ext = opts.container.ext();
    match opts.mode {
        Mode::VideoAudio => {
            if plan.video.as_ref().is_some_and(|v| v.has_audio) {
                push(&["--remux-video", ext]);
            } else {
                push(&["--merge-output-format", ext]);
            }
        }
        Mode::VideoOnly => push(&["--remux-video", ext]),
        Mode::AudioOnly => push(&[
            "-x",
            "--audio-format",
            opts.audio_format.ytdlp_name(),
            "--audio-quality",
            "0",
        ]),
    }

    let manual = &plan.subtitle_langs;
    let auto = &plan.auto_subtitle_langs;
    if !manual.is_empty() || !auto.is_empty() {
        let langs: Vec<String> = manual.iter().chain(auto.iter()).map(|l| regex_escape(l)).collect();
        let embed = opts.mode != Mode::AudioOnly && opts.subtitle_mode != SubtitleMode::Separate;
        let keep_files = opts.subtitle_mode != SubtitleMode::Embed || !embed;
        if !manual.is_empty() || keep_files {
            push(&["--write-subs"]);
        }
        if !auto.is_empty() {
            push(&["--write-auto-subs"]);
        }
        push(&["--sub-langs", &langs.join(","), "--sub-format", "vtt/srt/ass/best"]);
        if keep_files {
            push(&["--convert-subs", "srt"]);
        }
        if embed {
            push(&["--embed-subs"]);
            if !keep_files {
                push(&["--compat-options", "no-keep-subs"]);
            }
        }
    }

    let thumb_embeddable = match opts.mode {
        Mode::AudioOnly => opts.audio_format != AudioFormat::Wav,
        _ => opts.container != Container::Webm,
    };
    if opts.embed_thumbnail && thumb_embeddable {
        push(&["--embed-thumbnail"]);
    }
    if opts.write_thumbnail {
        push(&["--write-thumbnail"]);
    }
    if (opts.embed_thumbnail && thumb_embeddable) || opts.write_thumbnail {
        push(&["--convert-thumbnails", "jpg"]);
    }
    if opts.embed_chapters {
        push(&["--embed-chapters"]);
    }
    if opts.embed_metadata {
        push(&["--embed-metadata"]);
    }
    if opts.write_description {
        push(&["--write-description"]);
    }
    if opts.write_info_json {
        push(&["--write-info-json"]);
    }
    if !opts.keep_upload_mtime {
        push(&["--no-mtime"]);
    }

    let fragments = if ctx.slow { 1 } else { ctx.fragments.max(1) };
    push(&["-N", &fragments.to_string()]);
    if ctx.slow {
        push(&[
            "--http-chunk-size",
            "10M",
            "--retries",
            "20",
            "--fragment-retries",
            "20",
            "--retry-sleep",
            "exp=1:30",
            "--retry-sleep",
            "fragment:exp=1:30",
            "--sleep-requests",
            "1",
        ]);
    }
    if let Some(n) = ctx.aria2_connections.filter(|_| !ctx.slow) {
        let n = n.clamp(1, 16);
        push(&[
            "--downloader",
            "aria2c",
            "--downloader",
            "dash,m3u8:native",
            "--downloader-args",
            &format!(
                "aria2c:-x {n} -s {n} -k 1M --file-allocation=none --summary-interval=1 --disable-ipv6=true"
            ),
        ]);
    }
    if let Some(rate) = ctx.rate_limit {
        push(&["--limit-rate", rate]);
    }
    if let Some(archive) = ctx.archive {
        push(&["--download-archive", &path_str(archive)]);
    }
    if let Some(dir) = ctx.ffmpeg_dir {
        push(&["--ffmpeg-location", &path_str(dir)]);
    }

    push(&[
        "-P",
        &format!("home:{}", path_str(ctx.output_dir)),
        "-P",
        &format!("temp:{}", path_str(ctx.temp_dir)),
        "-o",
        ctx.output_template,
        "--print-to-file",
        "after_move:filepath",
        &path_str(ctx.print_file),
    ]);

    match ctx.input {
        Input::InfoJson(p) => push(&["--load-info-json", &path_str(p)]),
        Input::Url(u) => push(&["--", u]),
    }
    a
}

/// Escapes literal text for use inside a yt-dlp output template.
pub fn template_literal(s: &str) -> String {
    s.replace('%', "%%")
}

pub fn playlist_template(index: usize, total: usize, numbering: bool, base: &str) -> String {
    if !numbering {
        return base.to_string();
    }
    let width = total.to_string().len().max(2);
    format!("{index:0width$} - {base}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::options::{AudioFormat, TrackSelection, TrackSelectionKind};
    use crate::probe::{RawInfo, VideoInfo};
    use crate::recommend::plan;
    use std::path::PathBuf;

    fn info(name: &str) -> VideoInfo {
        let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
        let raw: RawInfo = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        VideoInfo::from_raw(&raw)
    }

    struct Paths {
        out: PathBuf,
        temp: PathBuf,
        print: PathBuf,
        archive: PathBuf,
        ffmpeg: PathBuf,
    }

    fn paths() -> Paths {
        Paths {
            out: PathBuf::from("/media/out"),
            temp: PathBuf::from("/tmp/job-1"),
            print: PathBuf::from("/tmp/job-1/filepath.txt"),
            archive: PathBuf::from("/data/archive.txt"),
            ffmpeg: PathBuf::from("/data/tools"),
        }
    }

    fn ctx<'a>(p: &'a Paths, aria2: bool) -> ArgsContext<'a> {
        ArgsContext {
            input: Input::Url("https://www.youtube.com/watch?v=aaaaaaaaaaa"),
            output_dir: &p.out,
            output_template: "%(title)s [%(id)s].%(ext)s",
            temp_dir: &p.temp,
            ffmpeg_dir: Some(&p.ffmpeg),
            aria2_connections: aria2.then_some(16),
            fragments: 8,
            rate_limit: None,
            archive: Some(&p.archive),
            print_file: &p.print,
            slow: false,
        }
    }

    fn has_pair(args: &[String], flag: &str, value: &str) -> bool {
        args.windows(2).any(|w| w[0] == flag && w[1] == value)
    }

    #[test]
    fn everything_profile_args() {
        let i = info("video_multi_audio.json");
        let opts = DownloadOptions::default();
        let p = plan(&i, &opts).unwrap();
        let paths = paths();
        let args = build_args(&ctx(&paths, true), &p, &opts);

        assert!(has_pair(&args, "-f", &p.format_spec));
        assert!(args.contains(&"--audio-multistreams".to_string()));
        assert!(has_pair(&args, "--merge-output-format", "mkv"));
        assert!(args.contains(&"--embed-subs".to_string()));
        assert!(args.contains(&"--write-subs".to_string()));
        assert!(has_pair(&args, "--compat-options", "no-keep-subs"));
        assert!(has_pair(&args, "--sub-langs", "en-US,es,fr,ja"));
        for flag in ["--embed-thumbnail", "--embed-chapters", "--embed-metadata", "--no-mtime"] {
            assert!(args.contains(&flag.to_string()), "missing {flag}");
        }
        assert!(has_pair(&args, "-N", "8"));
        assert!(has_pair(&args, "--downloader", "aria2c"));
        assert!(has_pair(&args, "--downloader", "dash,m3u8:native"));
        assert!(has_pair(&args, "--download-archive", &paths.archive.to_string_lossy()));
        assert!(args.iter().any(|a| a.starts_with("download:[tubu]{")));
        assert_eq!(args[args.len() - 2], "--");
        assert_eq!(args.last().unwrap(), "https://www.youtube.com/watch?v=aaaaaaaaaaa");
    }

    #[test]
    fn slow_mode_uses_one_gentle_connection() {
        let i = info("video_basic.json");
        let opts = DownloadOptions::default();
        let p = plan(&i, &opts).unwrap();
        let paths = paths();
        let mut c = ctx(&paths, true);
        c.slow = true;
        let args = build_args(&c, &p, &opts);
        assert!(has_pair(&args, "-N", "1"));
        assert!(!args.contains(&"--downloader".to_string()));
        assert!(has_pair(&args, "--http-chunk-size", "10M"));
        assert!(has_pair(&args, "--retries", "20"));
        assert!(has_pair(&args, "--fragment-retries", "20"));
        assert!(has_pair(&args, "--retry-sleep", "exp=1:30"));
        assert!(has_pair(&args, "--retry-sleep", "fragment:exp=1:30"));
        assert!(has_pair(&args, "--sleep-requests", "1"));

        let normal = build_args(&ctx(&paths, false), &p, &opts);
        assert!(has_pair(&normal, "-N", "8"));
        assert!(!normal.contains(&"--http-chunk-size".to_string()));
    }

    #[test]
    fn audio_only_mp3_args() {
        let i = info("video_basic.json");
        let opts = DownloadOptions {
            mode: Mode::AudioOnly,
            audio_format: AudioFormat::Mp3,
            ..Default::default()
        };
        let p = plan(&i, &opts).unwrap();
        let paths = paths();
        let args = build_args(&ctx(&paths, false), &p, &opts);
        assert!(args.contains(&"-x".to_string()));
        assert!(has_pair(&args, "--audio-format", "mp3"));
        assert!(!args.iter().any(|a| a == "--embed-subs" || a == "--merge-output-format"));
        assert!(!args.contains(&"--downloader".to_string()));
        assert!(args.contains(&"--embed-thumbnail".to_string()));
    }

    #[test]
    fn separate_subs_are_converted_and_kept() {
        let i = info("video_basic.json");
        let opts = DownloadOptions {
            subtitle_mode: SubtitleMode::Separate,
            ..Default::default()
        };
        let p = plan(&i, &opts).unwrap();
        let paths = paths();
        let args = build_args(&ctx(&paths, false), &p, &opts);
        assert!(args.contains(&"--write-subs".to_string()));
        assert!(has_pair(&args, "--convert-subs", "srt"));
        assert!(!args.contains(&"--embed-subs".to_string()));
    }

    #[test]
    fn foreign_video_downloads_translated_english() {
        let i = info("video_foreign.json");
        let opts = DownloadOptions::default();
        let p = plan(&i, &opts).unwrap();
        let paths = paths();
        let args = build_args(&ctx(&paths, false), &p, &opts);
        assert!(args.contains(&"--write-subs".to_string()));
        assert!(args.contains(&"--write-auto-subs".to_string()));
        assert!(has_pair(&args, "--sub-langs", "ja,en"));
    }

    #[test]
    fn auto_only_embed_writes_auto_subs() {
        let i = info("video_basic.json");
        let opts = DownloadOptions {
            subtitles: TrackSelection { kind: TrackSelectionKind::None, languages: vec![] },
            ..Default::default()
        };
        let p = plan(&i, &opts).unwrap();
        let paths = paths();
        let args = build_args(&ctx(&paths, false), &p, &opts);
        assert!(args.contains(&"--write-auto-subs".to_string()));
        assert!(!args.contains(&"--write-subs".to_string()));
        assert!(has_pair(&args, "--sub-langs", "en-orig"));
    }

    #[test]
    fn info_json_input_and_webm_skips_thumbnail() {
        let i = info("video_basic.json");
        let opts = DownloadOptions { container: Container::Webm, ..Default::default() };
        let p = plan(&i, &opts).unwrap();
        let paths = paths();
        let json = PathBuf::from("/tmp/x.info.json");
        let mut c = ctx(&paths, false);
        c.input = Input::InfoJson(&json);
        let args = build_args(&c, &p, &opts);
        assert!(has_pair(&args, "--load-info-json", &json.to_string_lossy()));
        assert!(!args.contains(&"--embed-thumbnail".to_string()));
        assert!(has_pair(&args, "--merge-output-format", "webm"));
    }

    #[test]
    fn escapes_regex_and_templates() {
        assert_eq!(regex_escape("zh-Hans"), "zh-Hans");
        assert_eq!(regex_escape("a.b+c"), r"a\.b\+c");
        assert_eq!(template_literal("100% Real"), "100%% Real");
        assert_eq!(playlist_template(3, 120, true, "%(title)s.%(ext)s"), "003 - %(title)s.%(ext)s");
        assert_eq!(playlist_template(3, 9, true, "x"), "03 - x");
        assert_eq!(playlist_template(3, 9, false, "x"), "x");
    }
}
