use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use futures_util::StreamExt;
use sha2::{Digest, Sha256};

use super::sources::{self, Archive, Checksum, Source};

pub struct InstallProgress {
    pub phase: &'static str,
    pub downloaded: u64,
    pub total: Option<u64>,
}

pub async fn install_source(
    client: &reqwest::Client,
    tools_dir: &Path,
    source: &Source,
    mut on_progress: impl FnMut(InstallProgress),
) -> Result<()> {
    let staging = tools_dir.join(".download");
    std::fs::create_dir_all(&staging)?;

    let expected = expected_checksum(client, &source.checksum).await?;

    let file_name = source.url.rsplit('/').next().unwrap_or("download");
    let download_path = staging.join(file_name);
    let actual = download(client, &source.url, &download_path, |downloaded, total| {
        on_progress(InstallProgress {
            phase: "downloading",
            downloaded,
            total,
        })
    })
    .await?;

    on_progress(InstallProgress {
        phase: "verifying",
        downloaded: 0,
        total: None,
    });
    if let Some(expected) = expected
        && expected != actual
    {
        let _ = std::fs::remove_file(&download_path);
        bail!("checksum mismatch for {file_name}: expected {expected}, got {actual}");
    }

    on_progress(InstallProgress {
        phase: "extracting",
        downloaded: 0,
        total: None,
    });
    let source = source.clone();
    let tools_dir = tools_dir.to_path_buf();
    let dl = download_path.clone();
    tokio::task::spawn_blocking(move || extract(&dl, &source, &tools_dir))
        .await
        .map_err(|e| anyhow!("extract task failed: {e}"))??;
    let _ = std::fs::remove_file(&download_path);
    Ok(())
}

async fn expected_checksum(client: &reqwest::Client, checksum: &Checksum) -> Result<Option<String>> {
    let text = match checksum {
        Checksum::None => return Ok(None),
        Checksum::SumsFile { url, .. } | Checksum::Sidecar { url } => client
            .get(url)
            .timeout(Duration::from_secs(30))
            .send()
            .await?
            .error_for_status()
            .with_context(|| format!("fetching checksum {url}"))?
            .text()
            .await?,
    };
    let hash = match checksum {
        Checksum::SumsFile { asset, .. } => sources::find_in_sums(&text, asset),
        Checksum::Sidecar { .. } => sources::find_sha256(&text),
        Checksum::None => None,
    };
    hash.map(Some)
        .ok_or_else(|| anyhow!("checksum for download not found"))
}

/// Streams `url` to `dest`, returning the lowercase hex sha256 of the body.
async fn download(
    client: &reqwest::Client,
    url: &str,
    dest: &Path,
    mut on_progress: impl FnMut(u64, Option<u64>),
) -> Result<String> {
    let resp = client
        .get(url)
        .send()
        .await
        .with_context(|| format!("requesting {url}"))?
        .error_for_status()
        .with_context(|| format!("downloading {url}"))?;
    let total = resp.content_length();
    let mut file = File::create(dest).with_context(|| format!("creating {}", dest.display()))?;
    let mut hasher = Sha256::new();
    let mut downloaded = 0u64;
    let mut last_emit = Instant::now() - Duration::from_secs(1);
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.context("network error while downloading")?;
        file.write_all(&chunk)?;
        hasher.update(&chunk);
        downloaded += chunk.len() as u64;
        if last_emit.elapsed() > Duration::from_millis(150) {
            on_progress(downloaded, total);
            last_emit = Instant::now();
        }
    }
    file.flush()?;
    on_progress(downloaded, total);
    Ok(hex::encode(hasher.finalize()))
}

fn extract(archive_path: &Path, source: &Source, tools_dir: &Path) -> Result<()> {
    match source.archive {
        Archive::Raw => {
            let (_, dest_name) = source
                .files
                .first()
                .ok_or_else(|| anyhow!("no destination for raw download"))?;
            let staged = tools_dir.join(format!("{dest_name}.new"));
            std::fs::copy(archive_path, &staged)?;
            swap_into_place(&staged, &tools_dir.join(dest_name))?;
        }
        Archive::Zip => {
            let mut zip = zip::ZipArchive::new(File::open(archive_path)?)?;
            for (suffix, dest_name) in &source.files {
                let index = (0..zip.len())
                    .find(|&i| {
                        zip.by_index(i)
                            .map(|f| f.is_file() && entry_matches(f.name(), suffix))
                            .unwrap_or(false)
                    })
                    .ok_or_else(|| anyhow!("{suffix} not found in archive"))?;
                let mut entry = zip.by_index(index)?;
                let staged = tools_dir.join(format!("{dest_name}.new"));
                write_entry(&mut entry, &staged)?;
                swap_into_place(&staged, &tools_dir.join(dest_name))?;
            }
        }
        Archive::TarXz => {
            let mut remaining: Vec<&(String, String)> = source.files.iter().collect();
            let decoder = xz2::read::XzDecoder::new(File::open(archive_path)?);
            let mut tar = tar::Archive::new(decoder);
            for entry in tar.entries()? {
                let mut entry = entry?;
                if !entry.header().entry_type().is_file() {
                    continue;
                }
                let name = entry.path()?.to_string_lossy().replace('\\', "/");
                if let Some(pos) = remaining.iter().position(|(s, _)| entry_matches(&name, s)) {
                    let (_, dest_name) = remaining.remove(pos);
                    let staged = tools_dir.join(format!("{dest_name}.new"));
                    write_entry(&mut entry, &staged)?;
                    swap_into_place(&staged, &tools_dir.join(dest_name))?;
                }
                if remaining.is_empty() {
                    break;
                }
            }
            if let Some((suffix, _)) = remaining.first() {
                bail!("{suffix} not found in archive");
            }
        }
    }
    Ok(())
}

fn entry_matches(name: &str, suffix: &str) -> bool {
    let name = name.replace('\\', "/");
    name == suffix || name.ends_with(&format!("/{suffix}"))
}

fn write_entry(reader: &mut impl Read, dest: &Path) -> Result<()> {
    let mut out = File::create(dest).with_context(|| format!("creating {}", dest.display()))?;
    std::io::copy(reader, &mut out)?;
    out.flush()?;
    Ok(())
}

/// Replaces `dest` with `staged`. A running executable can't be overwritten on Windows but it
/// can be renamed, so the old binary is moved aside first and cleaned up on next start.
fn swap_into_place(staged: &Path, dest: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(staged, std::fs::Permissions::from_mode(0o755))?;
    }
    if dest.exists() {
        let old = old_path(dest);
        let _ = std::fs::remove_file(&old);
        if std::fs::rename(dest, &old).is_err() {
            std::fs::remove_file(dest)
                .with_context(|| format!("replacing {} (is it in use?)", dest.display()))?;
        }
    }
    std::fs::rename(staged, dest).with_context(|| format!("installing {}", dest.display()))?;
    Ok(())
}

fn old_path(dest: &Path) -> PathBuf {
    let mut name = dest.file_name().unwrap_or_default().to_os_string();
    name.push(".old");
    dest.with_file_name(name)
}

/// Removes leftovers from interrupted installs and binaries replaced while running.
pub fn cleanup_stale(tools_dir: &Path) {
    let _ = std::fs::remove_dir_all(tools_dir.join(".download"));
    if let Ok(entries) = std::fs::read_dir(tools_dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.ends_with(".old") || name.ends_with(".new") {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_archive_entries() {
        assert!(entry_matches("ffmpeg-master-latest-win64-gpl/bin/ffmpeg.exe", "bin/ffmpeg.exe"));
        assert!(entry_matches("deno.exe", "deno.exe"));
        assert!(!entry_matches("ffmpeg-master/bin/ffprobe.exe", "bin/ffmpeg.exe"));
        assert!(!entry_matches("foo/notdeno.exe", "deno.exe"));
    }

    #[test]
    fn swaps_existing_binary() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("tool.exe");
        std::fs::write(&dest, "old").unwrap();
        let staged = dir.path().join("tool.exe.new");
        std::fs::write(&staged, "new").unwrap();
        swap_into_place(&staged, &dest).unwrap();
        assert_eq!(std::fs::read_to_string(&dest).unwrap(), "new");
        cleanup_stale(dir.path());
        assert!(!old_path(&dest).exists());
    }

    #[test]
    fn extracts_from_zip() {
        let dir = tempfile::tempdir().unwrap();
        let zip_path = dir.path().join("a.zip");
        {
            let mut w = zip::ZipWriter::new(File::create(&zip_path).unwrap());
            w.start_file("pkg/bin/tool", zip::write::SimpleFileOptions::default())
                .unwrap();
            w.write_all(b"binary").unwrap();
            w.finish().unwrap();
        }
        let tools = dir.path().join("tools");
        std::fs::create_dir_all(&tools).unwrap();
        let source = Source {
            url: "https://example.invalid/a.zip".into(),
            archive: Archive::Zip,
            checksum: Checksum::None,
            files: vec![("bin/tool".into(), "tool".into())],
        };
        extract(&zip_path, &source, &tools).unwrap();
        assert_eq!(std::fs::read_to_string(tools.join("tool")).unwrap(), "binary");
    }
}
