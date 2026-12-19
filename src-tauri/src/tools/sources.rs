use super::ToolId;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Archive {
    /// The download is the executable itself.
    Raw,
    Zip,
    TarXz,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Checksum {
    None,
    /// A `<sha256>  <filename>` list covering many release assets.
    SumsFile { url: String, asset: String },
    /// A single-asset checksum file whose first token is the sha256.
    Sidecar { url: String },
}

#[derive(Debug, Clone)]
pub struct Source {
    pub url: String,
    pub archive: Archive,
    pub checksum: Checksum,
    /// (path suffix inside the archive, destination file name). For `Raw` the suffix is ignored.
    pub files: Vec<(String, String)>,
}

pub const ARIA2_VERSION: &str = "1.37.0";

pub fn exe(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    }
}

fn arch() -> &'static str {
    std::env::consts::ARCH
}

/// Download sources for the current platform. Empty when the tool must come from the system
/// (e.g. aria2c on Linux/macOS, which has no official static build).
pub fn sources_for(tool: ToolId) -> Vec<Source> {
    match tool {
        ToolId::YtDlp => ytdlp().into_iter().collect(),
        ToolId::Ffmpeg => ffmpeg(),
        ToolId::Deno => deno().into_iter().collect(),
        ToolId::Aria2 => aria2().into_iter().collect(),
    }
}

fn ytdlp() -> Option<Source> {
    let asset = match (std::env::consts::OS, arch()) {
        ("windows", "aarch64") => "yt-dlp_arm64.exe",
        ("windows", _) => "yt-dlp.exe",
        ("linux", "aarch64") => "yt-dlp_linux_aarch64",
        ("linux", _) => "yt-dlp_linux",
        ("macos", _) => "yt-dlp_macos",
        _ => return None,
    };
    let base = "https://github.com/yt-dlp/yt-dlp/releases/latest/download";
    Some(Source {
        url: format!("{base}/{asset}"),
        archive: Archive::Raw,
        checksum: Checksum::SumsFile {
            url: format!("{base}/SHA2-256SUMS"),
            asset: asset.into(),
        },
        files: vec![(asset.into(), exe("yt-dlp"))],
    })
}

fn ffmpeg() -> Vec<Source> {
    let base = "https://github.com/yt-dlp/FFmpeg-Builds/releases/download/latest";
    let (asset, archive) = match (std::env::consts::OS, arch()) {
        ("windows", "aarch64") => ("ffmpeg-master-latest-winarm64-gpl.zip", Archive::Zip),
        ("windows", _) => ("ffmpeg-master-latest-win64-gpl.zip", Archive::Zip),
        ("linux", "aarch64") => ("ffmpeg-master-latest-linuxarm64-gpl.tar.xz", Archive::TarXz),
        ("linux", _) => ("ffmpeg-master-latest-linux64-gpl.tar.xz", Archive::TarXz),
        ("macos", a) => {
            let a = if a == "aarch64" { "arm64" } else { "amd64" };
            return ["ffmpeg", "ffprobe"]
                .iter()
                .map(|bin| Source {
                    url: format!(
                        "https://ffmpeg.martin-riedl.de/redirect/latest/macos/{a}/release/{bin}.zip"
                    ),
                    archive: Archive::Zip,
                    checksum: Checksum::None,
                    files: vec![(bin.to_string(), bin.to_string())],
                })
                .collect();
        }
        _ => return vec![],
    };
    vec![Source {
        url: format!("{base}/{asset}"),
        archive,
        checksum: Checksum::SumsFile {
            url: format!("{base}/checksums.sha256"),
            asset: asset.into(),
        },
        files: vec![
            (format!("bin/{}", exe("ffmpeg")), exe("ffmpeg")),
            (format!("bin/{}", exe("ffprobe")), exe("ffprobe")),
        ],
    }]
}

fn deno() -> Option<Source> {
    let triple = match (std::env::consts::OS, arch()) {
        ("windows", _) => "x86_64-pc-windows-msvc",
        ("linux", "aarch64") => "aarch64-unknown-linux-gnu",
        ("linux", _) => "x86_64-unknown-linux-gnu",
        ("macos", "aarch64") => "aarch64-apple-darwin",
        ("macos", _) => "x86_64-apple-darwin",
        _ => return None,
    };
    let url = format!("https://github.com/denoland/deno/releases/latest/download/deno-{triple}.zip");
    Some(Source {
        checksum: Checksum::Sidecar {
            url: format!("{url}.sha256sum"),
        },
        url,
        archive: Archive::Zip,
        files: vec![(exe("deno"), exe("deno"))],
    })
}

fn aria2() -> Option<Source> {
    if !cfg!(windows) || arch() != "x86_64" {
        return None;
    }
    let v = ARIA2_VERSION;
    Some(Source {
        url: format!(
            "https://github.com/aria2/aria2/releases/download/release-{v}/aria2-{v}-win-64bit-build1.zip"
        ),
        archive: Archive::Zip,
        checksum: Checksum::None,
        files: vec![("aria2c.exe".into(), "aria2c.exe".into())],
    })
}

/// Parses a `<hash>  <name>` sums file and returns the hash for `asset`.
pub fn find_in_sums(sums: &str, asset: &str) -> Option<String> {
    sums.lines().find_map(|line| {
        let mut parts = line.split_whitespace();
        let hash = parts.next()?;
        let name = parts.next()?.trim_start_matches('*');
        (name == asset).then(|| hash.to_lowercase())
    })
}

/// Finds the first sha256-looking token. Deno's sidecar files vary by platform: `<hash>  <name>`
/// on Unix, a PowerShell `Get-FileHash` table on Windows.
pub fn find_sha256(text: &str) -> Option<String> {
    text.split_whitespace()
        .find(|t| t.len() == 64 && t.chars().all(|c| c.is_ascii_hexdigit()))
        .map(|t| t.to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_sums_file() {
        let sums = "abc123  yt-dlp\ndef456  yt-dlp.exe\n0000 *yt-dlp_linux\n";
        assert_eq!(find_in_sums(sums, "yt-dlp.exe").as_deref(), Some("def456"));
        assert_eq!(find_in_sums(sums, "yt-dlp_linux").as_deref(), Some("0000"));
        assert_eq!(find_in_sums(sums, "missing"), None);
    }

    #[test]
    fn finds_sha256_in_sidecar_formats() {
        let hash = "efdeb5d780faba02b4af2dddaaae6b360c188f97f0e43774df56e0240b7aeade";
        let unix = format!("{hash}  deno-x86_64-unknown-linux-gnu.zip\n");
        let ps = format!(
            "\nAlgorithm       Hash                                                                   Path\n---------       ----                                                                   ----\nSHA256          {}       D:\\a\\deno\\deno.zip\n",
            hash.to_uppercase()
        );
        assert_eq!(find_sha256(&unix).as_deref(), Some(hash));
        assert_eq!(find_sha256(&ps).as_deref(), Some(hash));
        assert_eq!(find_sha256("no hash here"), None);
    }

    #[test]
    fn every_required_tool_has_a_source_on_this_platform() {
        assert!(!sources_for(ToolId::YtDlp).is_empty());
        assert!(!sources_for(ToolId::Ffmpeg).is_empty());
        assert!(!sources_for(ToolId::Deno).is_empty());
    }
}
