//! Parses yt-dlp's stdout/stderr lines into structured events.

use serde_json::Value;

use crate::args::{POSTPROCESS_PREFIX, PROGRESS_PREFIX};

#[derive(Debug, Clone, PartialEq)]
pub enum LineEvent {
    Download {
        format_id: Option<String>,
        status: String,
        downloaded: Option<u64>,
        total: Option<u64>,
        speed: Option<f64>,
        eta: Option<f64>,
        fragment_index: Option<u64>,
        fragment_count: Option<u64>,
    },
    PostProcess {
        name: String,
        status: String,
    },
    Destination(String),
    Merging(String),
    AlreadyDownloaded(String),
    ArchiveSkip,
    Subtitles,
    Error(String),
    Warning(String),
    Other,
}

fn num(v: &Value, key: &str) -> Option<f64> {
    match v.get(key)? {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.parse().ok(),
        _ => None,
    }
    .filter(|n| n.is_finite() && *n >= 0.0)
}

fn string(v: &Value, key: &str) -> Option<String> {
    v.get(key)?.as_str().filter(|s| *s != "NA").map(str::to_string)
}

fn unquote(s: &str) -> String {
    s.trim().trim_matches('"').to_string()
}

/// yt-dlp's `j` conversion prints a bare `NA` for missing fields, which isn't JSON.
fn parse_template_json(json: &str) -> Option<Value> {
    serde_json::from_str(json).ok().or_else(|| {
        let fixed = json.replace(":NA,", ":null,").replace(":NA}", ":null}");
        serde_json::from_str(&fixed).ok()
    })
}

/// Parses aria2c's console summary, e.g. `[#da9b6c 16KiB/218KiB(7%) CN:1 DL:16KiB ETA:12s]`.
fn parse_aria2(line: &str) -> Option<LineEvent> {
    let body = line.strip_prefix("[#")?.strip_suffix(']')?;
    let mut parts = body.split_whitespace();
    parts.next()?;
    let sizes = parts.next()?;
    let sizes = sizes.split('(').next().unwrap_or(sizes);
    let (done, total) = sizes.split_once('/')?;
    let downloaded = parse_size(done)?;
    let total = parse_size(total).filter(|t| *t > 0);
    let mut speed = None;
    let mut eta = None;
    for part in parts {
        if let Some(v) = part.strip_prefix("DL:") {
            speed = parse_size(v).map(|n| n as f64);
        } else if let Some(v) = part.strip_prefix("ETA:") {
            eta = parse_duration(v);
        }
    }
    Some(LineEvent::Download {
        format_id: None,
        status: "downloading".into(),
        downloaded: Some(downloaded),
        total,
        speed,
        eta,
        fragment_index: None,
        fragment_count: None,
    })
}

fn parse_size(s: &str) -> Option<u64> {
    let split = s.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(s.len());
    let (n, unit) = s.split_at(split);
    let n: f64 = n.parse().ok()?;
    let mult = match unit {
        "" | "B" => 1.0,
        "KiB" => 1024.0,
        "MiB" => 1024.0 * 1024.0,
        "GiB" => 1024.0 * 1024.0 * 1024.0,
        "TiB" => 1024.0 * 1024.0 * 1024.0 * 1024.0,
        _ => return None,
    };
    Some((n * mult) as u64)
}

fn parse_duration(s: &str) -> Option<f64> {
    let mut total = 0.0;
    let mut num = String::new();
    for c in s.chars() {
        match c {
            '0'..='9' => num.push(c),
            'h' | 'm' | 's' => {
                let n: f64 = num.parse().ok()?;
                num.clear();
                total += n * match c {
                    'h' => 3600.0,
                    'm' => 60.0,
                    _ => 1.0,
                };
            }
            _ => return None,
        }
    }
    num.is_empty().then_some(total)
}

/// Extracts the format id from a yt-dlp intermediate filename like `Title [id].f251.webm`.
pub fn format_id_from_path(path: &str) -> Option<String> {
    let stem = path.rsplit_once('.')?.0;
    let (_, tail) = stem.rsplit_once('.')?;
    let id = tail.strip_prefix('f')?;
    (!id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')).then(|| id.to_string())
}

pub fn parse_line(line: &str) -> LineEvent {
    let line = line.trim();
    if let Some(json) = line.strip_prefix(PROGRESS_PREFIX) {
        let Some(v) = parse_template_json(json) else {
            return LineEvent::Other;
        };
        let p = v.get("p").cloned().unwrap_or(Value::Null);
        return LineEvent::Download {
            format_id: string(&v, "f"),
            status: string(&p, "status").unwrap_or_else(|| "downloading".into()),
            downloaded: num(&p, "downloaded_bytes").map(|n| n as u64),
            total: num(&p, "total_bytes")
                .or_else(|| num(&p, "total_bytes_estimate"))
                .map(|n| n as u64),
            speed: num(&p, "speed"),
            eta: num(&p, "eta"),
            fragment_index: num(&p, "fragment_index").map(|n| n as u64),
            fragment_count: num(&p, "fragment_count").map(|n| n as u64),
        };
    }
    if let Some(json) = line.strip_prefix(POSTPROCESS_PREFIX) {
        let Some(v) = parse_template_json(json) else {
            return LineEvent::Other;
        };
        return LineEvent::PostProcess {
            name: string(&v, "pp").unwrap_or_default(),
            status: string(&v, "s").unwrap_or_default(),
        };
    }
    if let Some(rest) = line.strip_prefix("ERROR:") {
        return LineEvent::Error(rest.trim().to_string());
    }
    if let Some(rest) = line.strip_prefix("WARNING:") {
        return LineEvent::Warning(rest.trim().to_string());
    }
    if line.contains("has already been recorded in the archive") {
        return LineEvent::ArchiveSkip;
    }
    if let Some(rest) = line.strip_prefix("[download] Destination:") {
        return LineEvent::Destination(rest.trim().to_string());
    }
    if let Some(rest) = line.strip_prefix("[Merger] Merging formats into") {
        return LineEvent::Merging(unquote(rest));
    }
    if let Some(rest) = line.strip_prefix("[download] ")
        && let Some(path) = rest.strip_suffix(" has already been downloaded")
    {
        return LineEvent::AlreadyDownloaded(path.trim().to_string());
    }
    if line.starts_with("[info] Writing video subtitles") || line.starts_with("[info] Downloading subtitles") {
        return LineEvent::Subtitles;
    }
    parse_aria2(line).unwrap_or(LineEvent::Other)
}

/// Human label for a yt-dlp postprocessor name.
pub fn postprocessor_label(name: &str) -> &'static str {
    match name {
        "Merger" => "Merging streams",
        "EmbedSubtitle" | "FFmpegEmbedSubtitle" => "Embedding subtitles",
        "EmbedThumbnail" => "Embedding thumbnail",
        "FFmpegMetadata" | "Metadata" => "Writing metadata & chapters",
        "ExtractAudio" | "FFmpegExtractAudio" => "Converting audio",
        "VideoRemuxer" | "FFmpegVideoRemuxer" => "Remuxing",
        "VideoConvertor" | "FFmpegVideoConvertor" => "Converting video",
        "SubtitlesConvertor" | "FFmpegSubtitlesConvertor" => "Converting subtitles",
        "ThumbnailsConvertor" | "FFmpegThumbnailsConvertor" => "Converting thumbnail",
        "FixupM3u8" | "FixupM4a" | "FixupDuplicateMoov" | "FixupTimestamp" | "FixupDuration" => "Fixing container",
        "MoveFiles" | "MoveFilesAfterDownload" => "Moving files",
        _ => "Processing",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_progress_json() {
        let line = r#"[tubu]{"p":{"status":"downloading","downloaded_bytes":1048576,"total_bytes":null,"total_bytes_estimate":4194304.5,"speed":524288.0,"eta":6,"fragment_index":3,"fragment_count":12,"filename":"x"},"f":"401"}"#;
        match parse_line(line) {
            LineEvent::Download { format_id, status, downloaded, total, speed, eta, fragment_index, fragment_count } => {
                assert_eq!(format_id.as_deref(), Some("401"));
                assert_eq!(status, "downloading");
                assert_eq!(downloaded, Some(1_048_576));
                assert_eq!(total, Some(4_194_304));
                assert_eq!(speed, Some(524_288.0));
                assert_eq!(eta, Some(6.0));
                assert_eq!(fragment_index, Some(3));
                assert_eq!(fragment_count, Some(12));
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn tolerates_na_values() {
        let line = r#"[tubu]{"p":{"status":"finished","downloaded_bytes":10,"total_bytes":10,"speed":null,"eta":"NA"},"f":"NA"}"#;
        match parse_line(line) {
            LineEvent::Download { format_id, status, eta, .. } => {
                assert_eq!(format_id, None);
                assert_eq!(status, "finished");
                assert_eq!(eta, None);
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn tolerates_bare_na_from_template() {
        let line = r#"[tubu]{"p":{"status": "downloading", "downloaded_bytes": 339, "total_bytes": null},"f":NA}"#;
        match parse_line(line) {
            LineEvent::Download { format_id, downloaded, .. } => {
                assert_eq!(format_id, None);
                assert_eq!(downloaded, Some(339));
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn parses_aria2_summary() {
        match parse_line("[#da9b6c 16KiB/218KiB(7%) CN:1 DL:1.5MiB ETA:1m12s]") {
            LineEvent::Download { downloaded, total, speed, eta, .. } => {
                assert_eq!(downloaded, Some(16 * 1024));
                assert_eq!(total, Some(218 * 1024));
                assert_eq!(speed, Some(1.5 * 1024.0 * 1024.0));
                assert_eq!(eta, Some(72.0));
            }
            other => panic!("unexpected {other:?}"),
        }
        match parse_line("[#2089b0 0B/0B CN:1 DL:0B]") {
            LineEvent::Download { downloaded, total, .. } => {
                assert_eq!(downloaded, Some(0));
                assert_eq!(total, None);
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn extracts_format_id_from_paths() {
        assert_eq!(format_id_from_path(r"C:\t\Me at the zoo [jNQXAC9IVRw].f395.mp4").as_deref(), Some("395"));
        assert_eq!(format_id_from_path("/t/a [x].f251-drc.webm").as_deref(), Some("251-drc"));
        assert_eq!(format_id_from_path("/t/a [x].en.vtt"), None);
        assert_eq!(format_id_from_path("/t/final.mkv"), None);
    }

    #[test]
    fn parses_postprocess_and_text_lines() {
        assert_eq!(
            parse_line(r#"[tubu-pp]{"pp":"Merger","s":"started"}"#),
            LineEvent::PostProcess { name: "Merger".into(), status: "started".into() }
        );
        assert_eq!(
            parse_line(r#"[Merger] Merging formats into "C:\out\Video [id].mkv""#),
            LineEvent::Merging(r"C:\out\Video [id].mkv".into())
        );
        assert_eq!(
            parse_line("[download] Destination: /tmp/a.f401.mp4"),
            LineEvent::Destination("/tmp/a.f401.mp4".into())
        );
        assert_eq!(
            parse_line("[download] /out/a.mkv has already been downloaded"),
            LineEvent::AlreadyDownloaded("/out/a.mkv".into())
        );
        assert_eq!(
            parse_line("[download] aaaaaaaaaaa: Video has already been recorded in the archive"),
            LineEvent::ArchiveSkip
        );
        assert_eq!(parse_line("ERROR: boom"), LineEvent::Error("boom".into()));
        assert_eq!(parse_line("WARNING: meh"), LineEvent::Warning("meh".into()));
        assert_eq!(parse_line("[info] Writing video subtitles to: x.en.vtt"), LineEvent::Subtitles);
        assert_eq!(parse_line("[youtube] Extracting URL"), LineEvent::Other);
    }
}
