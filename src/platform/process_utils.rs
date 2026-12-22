use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn macos_bundle_tool_path(program: &str) -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        let exe = std::env::current_exe().ok()?;
        let macos_dir = exe.parent()?;
        let contents_dir = macos_dir.parent()?;
        let bundled = contents_dir.join("Resources").join("bin").join(program);
        if bundled.is_file() {
            return Some(bundled.to_string_lossy().to_string());
        }
        for prefix in ["/opt/homebrew/bin", "/usr/local/bin"] {
            let p = std::path::Path::new(prefix).join(program);
            if p.is_file() {
                return Some(p.to_string_lossy().to_string());
            }
        }
    }
    let _ = program;
    None
}

pub fn hidden_command(program: &str) -> Command {
    let lower = program.to_ascii_lowercase();
    debug_assert!(
        !lower.contains("powershell") && !lower.contains("pwsh") && lower != "cmd" && lower != "cmd.exe",
        "FORBIDDEN: Shell subprocess calls are banned in ReChord PC."
    );
    let resolved = match lower.as_str() {
        "ffmpeg" => {
            #[cfg(windows)]
            {
                let p = std::path::Path::new(r"C:\ffmpeg\ffmpeg.exe");
                if p.exists() { p.to_string_lossy().to_string() } else { program.to_string() }
            }
            #[cfg(not(windows))]
            {
                macos_bundle_tool_path("ffmpeg").unwrap_or_else(|| program.to_string())
            }
        }
        "ffprobe" => {
            #[cfg(windows)]
            {
                let p = std::path::Path::new(r"C:\ffmpeg\ffprobe.exe");
                if p.exists() { p.to_string_lossy().to_string() } else { program.to_string() }
            }
            #[cfg(not(windows))]
            {
                macos_bundle_tool_path("ffprobe").unwrap_or_else(|| program.to_string())
            }
        }
        "yt-dlp" => {
            #[cfg(not(windows))]
            {
                macos_bundle_tool_path("yt-dlp").unwrap_or_else(|| program.to_string())
            }
            #[cfg(windows)]
            {
                program.to_string()
            }
        }
        _ => program.to_string(),
    };
    let mut cmd = Command::new(resolved);
    #[cfg(windows)]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

pub fn open_url_in_browser(url: &str) {
    #[cfg(windows)]
    {
        let _ = Command::new("explorer.exe").arg(url).spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = Command::new("/usr/bin/open").arg(url).spawn();
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        let _ = Command::new("xdg-open").arg(url).spawn();
    }
}

pub fn reveal_in_file_manager(path: &std::path::Path) {
    #[cfg(windows)]
    {
        let resolved = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let raw = resolved.to_string_lossy();
        let clean = raw
            .strip_prefix(r"\?\")
            .unwrap_or(&raw)
            .replace('/', "\\");
        // Reuse: an Explorer window already opened for this folder by this
        // process is not duplicated (clipping several times used to spawn one
        // window per clip).
        let folder = if resolved.is_dir() {
            clean.clone()
        } else {
            resolved.parent().map(|p| p.to_string_lossy().strip_prefix(r"\?\").unwrap_or(&p.to_string_lossy()).replace('/', "\\")).unwrap_or_else(|| clean.clone())
        };
        static LAST_FOLDER: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
        if let Ok(mut last) = LAST_FOLDER.lock() {
            if last.as_deref() == Some(folder.as_str()) {
                return;
            }
            *last = Some(folder);
        }
        if resolved.is_file() {
            let _ = Command::new("explorer.exe")
                .raw_arg(format!("/select,\"{clean}\""))
                .spawn();
        } else if let Some(parent) = resolved.parent() {
            let p_raw = parent.to_string_lossy();
            let p_clean = p_raw.strip_prefix(r"\?\").unwrap_or(&p_raw).replace('/', "\\");
            let _ = Command::new("explorer.exe").arg(p_clean).spawn();
        }
    }
    #[cfg(target_os = "macos")]
    {
        let _ = Command::new("/usr/bin/open").arg("-R").arg(path).spawn();
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        if let Some(parent) = path.parent() {
            let _ = Command::new("xdg-open").arg(parent).spawn();
        }
    }
}
