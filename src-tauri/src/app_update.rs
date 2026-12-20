//! Tubu's own updates. Installed builds use the Tauri updater (installer / .app / AppImage);
//! portable Windows builds download a signed zip and swap `Tubu.exe` in place, leaving the
//! `data` folder untouched.

use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use serde::Serialize;
use tauri::utils::config::BundleType;
use tauri::{AppHandle, Emitter};
use tauri_plugin_updater::{Update, UpdaterExt};

use crate::queue::Queue;

pub const RELEASES_URL: &str = "https://github.com/Dayne-Wilkinson/tubu/releases";
const PORTABLE_ENDPOINT: &str =
    "https://github.com/Dayne-Wilkinson/tubu/releases/latest/download/latest-portable.json";
/// Platform key of the portable build in `latest-portable.json`.
pub const PORTABLE_TARGET: &str = "windows-x86_64-portable";
/// Overrides the update manifest URL; used to test updates against a local server.
const ENDPOINT_ENV: &str = "TUBU_UPDATE_ENDPOINT";
const PROGRESS_INTERVAL: Duration = Duration::from_millis(150);

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum UpdateMode {
    /// The Tauri updater can install it (NSIS/MSI installer, macOS app, AppImage).
    Installer,
    /// Portable Windows build: swap the exe next to the `data` folder.
    Portable,
    /// This copy can't update itself (deb/rpm, portable on macOS/Linux, unknown bundle).
    Manual,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppUpdate {
    pub version: String,
    pub current_version: String,
    pub mode: UpdateMode,
    pub release_url: String,
    /// Already downloaded and waiting for a restart.
    pub ready: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct DownloadProgress {
    downloaded: u64,
    total: Option<u64>,
}

enum Staged {
    Installer(Vec<u8>),
    Portable(PathBuf),
}

struct Pending {
    update: Update,
    mode: UpdateMode,
    staged: Option<Staged>,
}

pub struct AppUpdater {
    portable: bool,
    pending: Mutex<Option<Pending>>,
    downloading: AtomicBool,
}

/// Executable to start once the app has exited (portable updates).
static RELAUNCH: Mutex<Option<PathBuf>> = Mutex::new(None);

pub fn take_relaunch() -> Option<PathBuf> {
    RELAUNCH.lock().unwrap().take()
}

struct ClearOnDrop<'a>(&'a AtomicBool);

impl Drop for ClearOnDrop<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

impl AppUpdater {
    pub fn new(portable: bool) -> Self {
        Self {
            portable,
            pending: Mutex::new(None),
            downloading: AtomicBool::new(false),
        }
    }

    fn portable_self_update(&self) -> bool {
        self.portable && cfg!(windows)
    }

    fn updater(&self, app: &AppHandle) -> Result<tauri_plugin_updater::Updater> {
        let override_url = std::env::var(ENDPOINT_ENV).ok().filter(|s| !s.trim().is_empty());
        let mut builder = app.updater_builder().timeout(Duration::from_secs(30));
        if self.portable_self_update() {
            let url = override_url.as_deref().unwrap_or(PORTABLE_ENDPOINT);
            builder = builder
                .target(PORTABLE_TARGET)
                .endpoints(vec![url.parse().context("invalid update URL")?])?;
        } else if let Some(url) = override_url {
            builder = builder.endpoints(vec![url.parse().context("invalid update URL")?])?;
        }
        Ok(builder.build()?)
    }

    fn mode_of(&self, update: &Update) -> UpdateMode {
        mode_for(
            self.portable,
            std::env::consts::OS,
            tauri::utils::platform::bundle_type(),
            update.download_url.path(),
        )
    }

    pub async fn check(&self, app: &AppHandle) -> Result<Option<AppUpdate>> {
        let update = match self.updater(app)?.check().await {
            Ok(u) => u,
            // The latest release has no update manifest (e.g. it predates updates).
            Err(tauri_plugin_updater::Error::ReleaseNotFound) => {
                log::info!("no update manifest found for the latest release");
                None
            }
            Err(e) => return Err(e.into()),
        };
        let mut pending = self.pending.lock().unwrap();
        let Some(update) = update else {
            if !self.downloading.load(Ordering::SeqCst) {
                discard(pending.take());
            }
            return Ok(None);
        };
        let mode = self.mode_of(&update);
        let same = pending.as_ref().is_some_and(|p| p.update.version == update.version);
        if !same {
            discard(pending.replace(Pending {
                update: update.clone(),
                mode,
                staged: None,
            }));
        }
        let ready = pending.as_ref().is_some_and(|p| p.staged.is_some());
        log::info!("update {} available ({mode:?})", update.version);
        Ok(Some(info(&update, mode, ready)))
    }

    pub async fn download(&self, app: &AppHandle) -> Result<()> {
        if self.downloading.swap(true, Ordering::SeqCst) {
            bail!("The update is already downloading");
        }
        let _guard = ClearOnDrop(&self.downloading);
        let (update, mode) = {
            let pending = self.pending.lock().unwrap();
            let p = pending
                .as_ref()
                .ok_or_else(|| anyhow!("No update to download. Check for updates first."))?;
            if p.staged.is_some() {
                return Ok(());
            }
            (p.update.clone(), p.mode)
        };
        if mode == UpdateMode::Manual {
            bail!("This copy of Tubu can't update itself. Download the new version from the releases page.");
        }

        let mut downloaded = 0u64;
        let mut last_emit = Instant::now() - PROGRESS_INTERVAL;
        let bytes = update
            .download(
                |chunk, total| {
                    downloaded += chunk as u64;
                    if last_emit.elapsed() >= PROGRESS_INTERVAL {
                        last_emit = Instant::now();
                        let _ = app.emit("app-update://progress", DownloadProgress { downloaded, total });
                    }
                },
                || {},
            )
            .await
            .context("downloading the update")?;
        let _ = app.emit(
            "app-update://progress",
            DownloadProgress {
                downloaded: bytes.len() as u64,
                total: Some(bytes.len() as u64),
            },
        );

        let staged = match mode {
            UpdateMode::Portable => Staged::Portable(stage_portable(&bytes, &std::env::current_exe()?)?),
            _ => Staged::Installer(bytes),
        };
        let mut pending = self.pending.lock().unwrap();
        match pending.as_mut() {
            Some(p) if p.update.version == update.version => p.staged = Some(staged),
            _ => discard_staged(staged),
        }
        log::info!("update {} downloaded", update.version);
        Ok(())
    }

    /// Applies a downloaded update and restarts Tubu. Running downloads are stopped first.
    pub async fn install(&self, app: &AppHandle, queue: &Queue) -> Result<()> {
        if cfg!(debug_assertions) && std::env::var_os(ENDPOINT_ENV).is_none() {
            bail!("Updates aren't installed in development builds");
        }
        let (update, staged) = {
            let mut pending = self.pending.lock().unwrap();
            match pending.as_mut() {
                Some(p) if p.staged.is_some() => (p.update.clone(), p.staged.take().unwrap()),
                _ => bail!("The update hasn't been downloaded yet"),
            }
        };
        log::info!("installing update {}", update.version);

        match staged {
            Staged::Installer(bytes) => {
                queue.shutdown().await;
                // On Windows this starts the installer and exits; it relaunches Tubu when done.
                if let Err(e) = update.install(&bytes) {
                    self.restore(&update, Staged::Installer(bytes));
                    return Err(anyhow!(e).context("installing the update"));
                }
                app.request_restart();
            }
            Staged::Portable(path) => {
                let exe = std::env::current_exe()?;
                if let Err(e) = swap_executable(&exe, &path) {
                    self.restore(&update, Staged::Portable(path));
                    return Err(e);
                }
                queue.shutdown().await;
                *RELAUNCH.lock().unwrap() = Some(exe);
                app.exit(0);
            }
        }
        Ok(())
    }

    fn restore(&self, update: &Update, staged: Staged) {
        let mut pending = self.pending.lock().unwrap();
        match pending.as_mut() {
            Some(p) if p.update.version == update.version => p.staged = Some(staged),
            _ => discard_staged(staged),
        }
    }
}

fn info(update: &Update, mode: UpdateMode, ready: bool) -> AppUpdate {
    AppUpdate {
        version: update.version.clone(),
        current_version: update.current_version.clone(),
        mode,
        release_url: format!("{RELEASES_URL}/tag/v{}", update.version),
        ready,
    }
}

fn discard(pending: Option<Pending>) {
    if let Some(staged) = pending.and_then(|p| p.staged) {
        discard_staged(staged);
    }
}

fn discard_staged(staged: Staged) {
    if let Staged::Portable(path) = staged {
        let _ = std::fs::remove_file(path);
    }
}

/// Decides how this copy can be updated, guarding against a manifest entry for a different
/// package type than the one installed (which would otherwise install a second copy).
pub fn mode_for(portable: bool, os: &str, bundle: Option<BundleType>, url_path: &str) -> UpdateMode {
    if portable {
        return if os == "windows" { UpdateMode::Portable } else { UpdateMode::Manual };
    }
    let url = url_path.to_ascii_lowercase();
    let matches = match bundle {
        Some(BundleType::Nsis) => url.ends_with("-setup.exe") || url.ends_with("-setup.exe.zip"),
        Some(BundleType::Msi) => url.ends_with(".msi") || url.ends_with(".msi.zip"),
        Some(BundleType::App | BundleType::Dmg) => url.ends_with(".app.tar.gz"),
        Some(BundleType::AppImage) => url.ends_with(".appimage") || url.ends_with(".appimage.tar.gz"),
        _ => false,
    };
    if matches { UpdateMode::Installer } else { UpdateMode::Manual }
}

fn sibling(exe: &Path, suffix: &str) -> PathBuf {
    let mut name = exe.file_name().unwrap_or_default().to_os_string();
    name.push(suffix);
    exe.with_file_name(name)
}

/// Where a downloaded portable exe waits until restart (same folder, so the swap is a rename).
pub fn staged_path(exe: &Path) -> PathBuf {
    sibling(exe, ".update")
}

/// Where the previous exe goes during the swap; removed on the next start.
pub fn backup_path(exe: &Path) -> PathBuf {
    sibling(exe, ".old")
}

/// Extracts the exe from the portable zip into [`staged_path`].
pub fn stage_portable(zip_bytes: &[u8], exe: &Path) -> Result<PathBuf> {
    let mut archive = zip::ZipArchive::new(Cursor::new(zip_bytes)).context("reading the update archive")?;
    let index = (0..archive.len())
        .find(|&i| {
            archive
                .by_index(i)
                .is_ok_and(|f| f.is_file() && f.name().to_ascii_lowercase().ends_with(".exe"))
        })
        .ok_or_else(|| anyhow!("the update archive doesn't contain Tubu.exe"))?;
    let mut data = Vec::new();
    archive.by_index(index)?.read_to_end(&mut data)?;
    if !data.starts_with(b"MZ") {
        bail!("the update archive's executable isn't a Windows program");
    }
    let staged = staged_path(exe);
    std::fs::write(&staged, &data).with_context(|| {
        format!(
            "Tubu can't write to its folder ({}). Download the new version from the releases page instead.",
            exe.parent().unwrap_or(exe).display()
        )
    })?;
    Ok(staged)
}

fn rename_with_retry(from: &Path, to: &Path) -> std::io::Result<()> {
    let mut attempt = 0;
    loop {
        match std::fs::rename(from, to) {
            Ok(()) => return Ok(()),
            // Antivirus scanners briefly lock freshly written executables.
            Err(_) if attempt < 5 => {
                attempt += 1;
                std::thread::sleep(Duration::from_millis(200));
            }
            Err(e) => return Err(e),
        }
    }
}

/// Moves the running exe aside and puts the staged one in its place, rolling back on failure.
/// Windows allows renaming a running executable, just not overwriting it.
pub fn swap_executable(exe: &Path, staged: &Path) -> Result<()> {
    if !staged.is_file() {
        bail!("the downloaded update is missing; download it again");
    }
    let backup = backup_path(exe);
    let _ = std::fs::remove_file(&backup);
    rename_with_retry(exe, &backup).with_context(|| format!("moving {} aside", exe.display()))?;
    if let Err(e) = rename_with_retry(staged, exe) {
        if let Err(restore) = std::fs::rename(&backup, exe) {
            log::error!("couldn't restore {} from {}: {restore}", exe.display(), backup.display());
        }
        return Err(anyhow!(e).context(format!("replacing {}", exe.display())));
    }
    Ok(())
}

/// Removes leftovers of a portable update: the previous exe (once its process has exited) and
/// any download that was never installed.
pub fn cleanup_after_update(portable: bool) {
    if !portable {
        return;
    }
    let Ok(exe) = std::env::current_exe() else { return };
    let _ = std::fs::remove_file(staged_path(&exe));
    let backup = backup_path(&exe);
    if !backup.exists() {
        return;
    }
    std::thread::spawn(move || {
        for _ in 0..60 {
            match std::fs::remove_file(&backup) {
                Ok(()) => {
                    log::info!("removed previous version {}", backup.display());
                    return;
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
                Err(_) => std::thread::sleep(Duration::from_millis(500)),
            }
        }
        log::warn!("couldn't remove {}", backup.display());
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn zip_with(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut buf = Cursor::new(Vec::new());
        {
            let mut w = zip::ZipWriter::new(&mut buf);
            let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
            for (name, data) in files {
                w.start_file(*name, opts).unwrap();
                w.write_all(data).unwrap();
            }
            w.finish().unwrap();
        }
        buf.into_inner()
    }

    #[test]
    fn picks_update_mode() {
        use BundleType::*;
        assert_eq!(mode_for(true, "windows", None, "/x.zip"), UpdateMode::Portable);
        assert_eq!(mode_for(true, "linux", None, "/x.zip"), UpdateMode::Manual);
        assert_eq!(
            mode_for(false, "windows", Some(Nsis), "/v1/Tubu_1.0.0_x64-setup.exe"),
            UpdateMode::Installer
        );
        assert_eq!(
            mode_for(false, "windows", Some(Msi), "/v1/Tubu_1.0.0_x64-setup.exe"),
            UpdateMode::Manual
        );
        assert_eq!(mode_for(false, "windows", Some(Msi), "/v1/Tubu_1.0.0_x64_en-US.msi"), UpdateMode::Installer);
        assert_eq!(mode_for(false, "macos", Some(App), "/v1/Tubu_universal.app.tar.gz"), UpdateMode::Installer);
        assert_eq!(
            mode_for(false, "linux", Some(AppImage), "/v1/Tubu_1.0.0_amd64.AppImage"),
            UpdateMode::Installer
        );
        assert_eq!(mode_for(false, "linux", Some(Deb), "/v1/Tubu_1.0.0_amd64.AppImage"), UpdateMode::Manual);
        assert_eq!(mode_for(false, "windows", None, "/v1/Tubu-setup.exe"), UpdateMode::Manual);
    }

    #[test]
    fn stages_exe_from_portable_zip() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("Tubu.exe");
        let zip = zip_with(&[("portable.txt", b"marker"), ("Tubu.exe", b"MZ new build")]);
        let staged = stage_portable(&zip, &exe).unwrap();
        assert_eq!(staged, dir.path().join("Tubu.exe.update"));
        assert_eq!(std::fs::read(&staged).unwrap(), b"MZ new build");
    }

    #[test]
    fn rejects_bad_portable_archives() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("Tubu.exe");
        assert!(stage_portable(&zip_with(&[("portable.txt", b"x")]), &exe).is_err());
        assert!(stage_portable(&zip_with(&[("Tubu.exe", b"not a program")]), &exe).is_err());
        assert!(stage_portable(b"not a zip", &exe).is_err());
        assert!(!staged_path(&exe).exists());
    }

    #[test]
    fn swaps_exe_and_keeps_backup() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("Tubu.exe");
        std::fs::write(&exe, b"old").unwrap();
        std::fs::write(staged_path(&exe), b"new").unwrap();
        std::fs::write(backup_path(&exe), b"stale backup").unwrap();

        swap_executable(&exe, &staged_path(&exe)).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"new");
        assert_eq!(std::fs::read(backup_path(&exe)).unwrap(), b"old");
        assert!(!staged_path(&exe).exists());
    }

    #[test]
    fn swap_without_download_leaves_exe_alone() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("Tubu.exe");
        std::fs::write(&exe, b"old").unwrap();
        assert!(swap_executable(&exe, &staged_path(&exe)).is_err());
        assert_eq!(std::fs::read(&exe).unwrap(), b"old");
        assert!(!backup_path(&exe).exists());
    }

    #[cfg(windows)]
    #[test]
    fn swap_rolls_back_when_replacement_fails() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("Tubu.exe");
        let staged = staged_path(&exe);
        std::fs::write(&exe, b"old").unwrap();
        std::fs::write(&staged, b"new").unwrap();
        // An exclusive handle makes renaming the staged file fail.
        let _lock = std::fs::OpenOptions::new().read(true).share_mode(0).open(&staged).unwrap();
        assert!(swap_executable(&exe, &staged).is_err());
        assert_eq!(std::fs::read(&exe).unwrap(), b"old");
        assert!(!backup_path(&exe).exists());
    }

    /// The public key in tauri.conf.json must verify signatures made with the release key.
    #[test]
    fn configured_pubkey_verifies_release_signatures() {
        use base64::Engine;
        let manifest = env!("CARGO_MANIFEST_DIR");
        let conf: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(format!("{manifest}/tauri.conf.json")).unwrap()).unwrap();
        let pubkey = conf["plugins"]["updater"]["pubkey"].as_str().unwrap();
        let decode = |s: &str| {
            String::from_utf8(base64::engine::general_purpose::STANDARD.decode(s.trim()).unwrap()).unwrap()
        };
        let key = minisign_verify::PublicKey::decode(&decode(pubkey)).unwrap();
        let fixtures = format!("{manifest}/tests/fixtures/updater");
        let payload = std::fs::read(format!("{fixtures}/payload.txt")).unwrap();
        let sig = std::fs::read_to_string(format!("{fixtures}/payload.txt.sig")).unwrap();
        let sig = minisign_verify::Signature::decode(&decode(&sig)).unwrap();
        key.verify(&payload, &sig, false).unwrap();
        assert!(sig.trusted_comment().contains("version:0.0.0-fixture"));
        assert!(key.verify(b"tampered", &sig, false).is_err());
    }
}
