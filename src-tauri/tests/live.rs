//! End-to-end checks against the real tools and YouTube. Network heavy, so ignored by default:
//! `cargo test --test live -- --ignored --nocapture`

use std::collections::HashMap;
use std::path::PathBuf;

use tubu_lib::args::{self, ArgsContext, Input};
use tubu_lib::options::{DownloadOptions, Mode};
use tubu_lib::paths::AppPaths;
use tubu_lib::probe::{self, PlaylistInfo, VideoInfo};
use tubu_lib::progress::{LineEvent, parse_line};
use tubu_lib::recommend;
use tubu_lib::tools::{ToolId, ToolManager, install, sources};

const VIDEO: &str = "https://www.youtube.com/watch?v=jNQXAC9IVRw";
const PLAYLIST: &str = "https://www.youtube.com/@jawed/videos";

fn live_paths() -> AppPaths {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target").join("live");
    AppPaths::from_data_dir(root.clone(), root.join("data"), true).unwrap()
}

async fn tools() -> ToolManager {
    let paths = live_paths();
    let client = reqwest::Client::builder().user_agent("tubu-live-test").build().unwrap();
    for id in [ToolId::YtDlp, ToolId::Ffmpeg, ToolId::Deno, ToolId::Aria2] {
        let mgr = ToolManager::new(paths.clone(), &HashMap::new());
        if mgr.managed_path(id).is_file() {
            continue;
        }
        for source in sources::sources_for(id) {
            eprintln!("installing {:?} from {}", id, source.url);
            install::install_source(&client, &paths.tools_dir, &source, |_| {}).await.unwrap();
        }
    }
    ToolManager::new(paths, &HashMap::new())
}

#[tokio::test]
#[ignore]
async fn tools_install_and_report_versions() {
    let mgr = tools().await;
    for s in mgr.status_all().await {
        eprintln!("{:?}: installed={} version={:?} path={:?}", s.id, s.installed, s.version, s.path);
        if s.required {
            assert!(s.installed && s.version.is_some(), "{:?} missing", s.id);
        }
    }
    let latest = mgr.latest_ytdlp_version().await.unwrap();
    eprintln!("latest yt-dlp: {latest}");
}

#[tokio::test]
#[ignore]
async fn probes_and_downloads_everything_mkv() {
    let mgr = tools().await;
    let paths = live_paths();
    let cache = probe::ProbeCache::new(paths.probe_dir());
    let probed = probe::probe_video(&mgr, &cache, VIDEO, true).await.unwrap();
    let info = VideoInfo::from_raw(&probed.raw);
    eprintln!("{} - {} video formats, {} audio tracks, {} subs, {} auto", info.title, info.video_formats.len(), info.audio_tracks.len(), info.subtitles.len(), info.auto_captions.len());
    assert!(!info.video_formats.is_empty());

    for (name, opts) in [
        ("everything", DownloadOptions::default()),
        ("audio-mp3", DownloadOptions { mode: Mode::AudioOnly, audio_format: tubu_lib::options::AudioFormat::Mp3, ..Default::default() }),
    ] {
        let plan = recommend::plan(&info, &opts).unwrap();
        eprintln!("[{name}] plan: {} -> {}", plan.format_spec, plan.summary);

        let out = paths.data_dir.join("out").join(name);
        let _ = std::fs::remove_dir_all(&out);
        let temp = paths.job_temp_dir(1);
        std::fs::create_dir_all(&temp).unwrap();
        let print_file = temp.join("filepath.txt");
        let _ = std::fs::remove_file(&print_file);
        let ffmpeg_dir = mgr.locate(ToolId::Ffmpeg).unwrap().parent().unwrap().to_path_buf();
        let aria2 = mgr.locate(ToolId::Aria2).map(|_| 16);
        let ctx = ArgsContext {
            input: Input::InfoJson(&probed.info_path),
            output_dir: &out,
            output_template: "%(title)s [%(id)s].%(ext)s",
            temp_dir: &temp,
            ffmpeg_dir: Some(&ffmpeg_dir),
            aria2_connections: aria2,
            fragments: 8,
            rate_limit: None,
            archive: None,
            print_file: &print_file,
            slow: false,
        };
        let argv = args::build_args(&ctx, &plan, &opts);
        let ytdlp = mgr.locate(ToolId::YtDlp).unwrap();
        let output = tubu_lib::util::command(&ytdlp)
            .args(&argv)
            .env("PATH", mgr.child_path_env())
            .env("PYTHONIOENCODING", "utf-8")
            .output()
            .await
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        std::fs::write(paths.data_dir.join(format!("{name}.stdout.txt")), stdout.as_bytes()).unwrap();
        std::fs::write(paths.data_dir.join(format!("{name}.stderr.txt")), stderr.as_bytes()).unwrap();
        let mut progress_events = 0;
        let mut pp = Vec::new();
        for line in stdout.lines().chain(stderr.lines()) {
            match parse_line(line) {
                LineEvent::Download { .. } => progress_events += 1,
                LineEvent::PostProcess { name, status } if status == "started" => pp.push(name),
                LineEvent::Error(e) => eprintln!("ERROR {e}"),
                _ => {}
            }
        }
        if !output.status.success() {
            eprintln!("{stdout}\n{stderr}");
        }
        assert!(output.status.success(), "[{name}] yt-dlp failed");
        eprintln!("[{name}] progress events: {progress_events}, postprocessors: {pp:?}");
        assert!(progress_events > 0, "progress template produced no events");
        let path = std::fs::read_to_string(&print_file).unwrap();
        let path = path.lines().last().unwrap().trim();
        let size = std::fs::metadata(path).unwrap().len();
        eprintln!("[{name}] wrote {path} ({size} bytes)");
        assert!(size > 10_000);
        match opts.mode {
            Mode::AudioOnly => assert!(path.ends_with(".mp3")),
            _ => assert!(path.ends_with(".mkv")),
        }
    }
}

#[tokio::test]
#[ignore]
async fn probes_flat_playlist() {
    let mgr = tools().await;
    let out = probe::run_probe(&mgr, PLAYLIST, Some(true)).await.unwrap();
    assert!(probe::is_playlist(&out.raw));
    let pl = PlaylistInfo::from_raw(&out.raw);
    eprintln!("{}: {} entries; first = {:?}", pl.title, pl.entries.len(), pl.entries.first().map(|e| (&e.title, &e.url)));
    assert!(!pl.entries.is_empty());
}
