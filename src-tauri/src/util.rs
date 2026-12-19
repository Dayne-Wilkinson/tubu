use std::path::Path;
use std::process::Stdio;

use tokio::process::Command;

pub fn now_secs() -> i64 {
    chrono::Utc::now().timestamp()
}

/// A child-process command that never flashes a console window and is easy to kill as a tree.
pub fn command(program: &Path) -> Command {
    let mut cmd = Command::new(program);
    cmd.stdin(Stdio::null());
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(unix)]
    {
        cmd.process_group(0);
    }
    cmd
}

/// Kills a process and all of its children (yt-dlp spawns ffmpeg/aria2c, and the
/// PyInstaller build itself runs as a parent + child pair).
pub async fn kill_tree(pid: u32) {
    #[cfg(windows)]
    {
        let mut cmd = command(Path::new("taskkill"));
        cmd.args(["/PID", &pid.to_string(), "/T", "/F"])
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let _ = cmd.status().await;
    }
    #[cfg(unix)]
    {
        let pgid = pid as i32;
        unsafe {
            libc::kill(-pgid, libc::SIGTERM);
        }
        tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
        unsafe {
            libc::kill(-pgid, libc::SIGKILL);
        }
    }
}

/// Decodes one raw output line (lossy UTF-8) without its trailing CR/LF.
pub fn decode_line(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes)
        .trim_end_matches(['\r', '\n'])
        .to_string()
}

pub fn file_size(path: &Path) -> Option<u64> {
    std::fs::metadata(path).ok().map(|m| m.len())
}
