use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolOrigin {
    /// Updated/installed in writable `<data_root>/bin/` (UAC-free override).
    DataBin,
    /// Shipped alongside the ReChord executable (`<exe_dir>/bin/` or `Contents/Resources/bin/`).
    AppBin,
    /// Installed on system `PATH` or `C:\ffmpeg\`.
    SystemPath,
    /// Not found on disk.
    Missing,
}

impl ToolOrigin {
    pub fn label(self) -> &'static str {
        match self {
            Self::DataBin => "Ready (Updated in data/bin)",
            Self::AppBin => "Ready (Bundled)",
            Self::SystemPath => "Ready (System PATH)",
            Self::Missing => "Not installed",
        }
    }

    pub fn is_ready(self) -> bool {
        !matches!(self, Self::Missing)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BundledToolsStatus {
    pub ffmpeg: ToolOrigin,
    pub ffprobe: ToolOrigin,
    pub yt_dlp: ToolOrigin,
    pub js_runtime: ToolOrigin,
}

impl Default for BundledToolsStatus {
    fn default() -> Self {
        Self {
            ffmpeg: ToolOrigin::Missing,
            ffprobe: ToolOrigin::Missing,
            yt_dlp: ToolOrigin::Missing,
            js_runtime: ToolOrigin::Missing,
        }
    }
}

fn tool_filename(program: &str) -> String {
    #[cfg(windows)]
    {
        if program.to_ascii_lowercase().ends_with(".exe") {
            program.to_string()
        } else {
            format!("{program}.exe")
        }
    }
    #[cfg(not(windows))]
    {
        program.to_string()
    }
}

fn find_in_system_path(filename: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let cand = dir.join(filename);
        if cand.is_file() {
            return Some(cand);
        }
    }
    None
}

/// Resolves a helper tool with UAC-free precedence:
/// 1. `<data_root>/bin/<tool>` (writable user-updated copy — takes priority so updates work in Program Files!)
/// 2. `<exe_dir>/bin/<tool>`, `<exe_dir>/<tool>`, or `ReChord.app/Contents/Resources/bin/<tool>` (bundled release)
/// 3. `C:\ffmpeg\<tool>` (Windows ffmpeg/ffprobe) or `/opt/homebrew/bin` / `/usr/local/bin` (macOS)
/// 4. System `PATH`
pub fn resolve_tool_with_origin(program: &str) -> (Option<PathBuf>, ToolOrigin) {
    let fname = tool_filename(program);

    // 1. Writable `<data_root>/bin/` override (UAC-free self-updated copy)
    let data_bin = crate::storage::persistence::data_root_dir().join("bin").join(&fname);
    if data_bin.is_file() && data_bin.metadata().map(|m| m.len() > 16_384).unwrap_or(false) {
        return (Some(data_bin), ToolOrigin::DataBin);
    }

    // 2. Bundled beside executable
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            #[cfg(target_os = "macos")]
            if let Some(contents_dir) = dir.parent() {
                let mac_bin = contents_dir.join("Resources").join("bin").join(&fname);
                if mac_bin.is_file() {
                    return (Some(mac_bin), ToolOrigin::AppBin);
                }
            }
            let sub_bin = dir.join("bin").join(&fname);
            if sub_bin.is_file() {
                return (Some(sub_bin), ToolOrigin::AppBin);
            }
            let sibling = dir.join(&fname);
            if sibling.is_file() {
                return (Some(sibling), ToolOrigin::AppBin);
            }
        }
    }

    // 3. Well-known install prefixes
    #[cfg(windows)]
    {
        let lower = program.to_ascii_lowercase();
        if lower == "ffmpeg" || lower == "ffprobe" {
            let p = Path::new(r"C:\ffmpeg").join(&fname);
            if p.is_file() {
                return (Some(p), ToolOrigin::SystemPath);
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        for prefix in ["/opt/homebrew/bin", "/usr/local/bin"] {
            let p = Path::new(prefix).join(&fname);
            if p.is_file() {
                return (Some(p), ToolOrigin::SystemPath);
            }
        }
    }

    // 4. System PATH
    if let Some(p) = find_in_system_path(&fname) {
        return (Some(p), ToolOrigin::SystemPath);
    }
    (None, ToolOrigin::Missing)
}

pub fn detect_bundled_tools() -> BundledToolsStatus {
    let (_, ffmpeg) = resolve_tool_with_origin("ffmpeg");
    let (_, ffprobe) = resolve_tool_with_origin("ffprobe");
    let (_, yt_dlp) = resolve_tool_with_origin("yt-dlp");
    let (_, deno) = resolve_tool_with_origin("deno");
    let js_runtime = if deno.is_ready() {
        deno
    } else {
        resolve_tool_with_origin("qjs").1
    };
    BundledToolsStatus {
        ffmpeg,
        ffprobe,
        yt_dlp,
        js_runtime,
    }
}

/// Builds a child `PATH` with `<data_root>/bin` and `<exe_dir>/bin` prepended so
/// `yt-dlp` automatically finds bundled `deno.exe` (JS runtime) and `ffmpeg.exe`.
fn prepend_bundled_bin_dirs_to_path() -> Option<std::ffi::OsString> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    let data_bin = crate::storage::persistence::data_root_dir().join("bin");
    if data_bin.is_dir() {
        dirs.push(data_bin);
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let sub = dir.join("bin");
            if sub.is_dir() {
                dirs.push(sub);
            }
            dirs.push(dir.to_path_buf());
        }
    }
    if dirs.is_empty() {
        return None;
    }
    if let Some(existing) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&existing));
    }
    std::env::join_paths(dirs).ok()
}

pub fn hidden_command(program: &str) -> Command {
    let lower = program.to_ascii_lowercase();
    debug_assert!(
        !lower.contains("powershell") && !lower.contains("pwsh") && lower != "cmd" && lower != "cmd.exe",
        "FORBIDDEN: Shell subprocess calls are banned in ReChord PC."
    );
    let resolved = match lower.as_str() {
        "ffmpeg" | "ffprobe" | "yt-dlp" | "deno" | "qjs" => resolve_tool_with_origin(&lower)
            .0
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|| program.to_string()),
        _ => program.to_string(),
    };
    let mut cmd = Command::new(resolved);
    if lower == "yt-dlp" {
        if let Some(joined_path) = prepend_bundled_bin_dirs_to_path() {
            cmd.env("PATH", joined_path);
        }
    }
    #[cfg(windows)]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// Pure validator for downloaded executable bytes before swapping into `<data_root>/bin/`.
pub fn validate_downloaded_tool_bytes(head: &[u8], total_len: u64, expect_windows_pe: bool) -> Result<(), String> {
    if total_len < 1_000_000 {
        return Err(format!("Downloaded tool binary is unexpectedly small ({total_len} bytes)."));
    }
    if expect_windows_pe {
        if head.len() < 2 || &head[..2] != b"MZ" {
            return Err("Downloaded file is not a valid Windows executable (missing MZ header).".into());
        }
    } else {
        let ok_unix = (head.len() >= 4 && &head[..4] == b"\x7fELF")
            || (head.len() >= 2 && &head[..2] == b"#!")
            || (head.len() >= 4
                && matches!(
                    &head[..4],
                    [0xFE, 0xED, 0xFA, 0xCE]
                        | [0xFE, 0xED, 0xFA, 0xCF]
                        | [0xCE, 0xFA, 0xED, 0xFE]
                        | [0xCF, 0xFA, 0xED, 0xFE]
                        | [0xCA, 0xFE, 0xBA, 0xBE]
                ));
        if !ok_unix {
            return Err("Downloaded file is not a valid Unix/macOS executable.".into());
        }
    }
    Ok(())
}

/// Downloads the latest official `yt-dlp` release directly into `<data_root>/bin/`
/// without requiring Administrator/UAC elevation (even when installed in Program Files).
pub fn update_yt_dlp_uac_free() -> Result<String, String> {
    #[cfg(windows)]
    let (url, fname, expect_pe) = (
        "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe",
        "yt-dlp.exe",
        true,
    );
    #[cfg(target_os = "macos")]
    let (url, fname, expect_pe) = (
        "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp_macos",
        "yt-dlp",
        false,
    );
    #[cfg(all(not(windows), not(target_os = "macos")))]
    let (url, fname, expect_pe) = (
        "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp",
        "yt-dlp",
        false,
    );

    let bin_dir = crate::storage::persistence::data_root_dir().join("bin");
    std::fs::create_dir_all(&bin_dir).map_err(|e| format!("Cannot create data/bin folder: {e}"))?;
    let part = bin_dir.join(format!("{fname}.{}.part", std::process::id()));
    let dest = bin_dir.join(fname);

    let agent = ureq::AgentBuilder::new()
        .timeout_connect(std::time::Duration::from_secs(12))
        .timeout(std::time::Duration::from_secs(90))
        .build();
    let resp = agent
        .get(url)
        .set("User-Agent", "ReChord-PC/1.18")
        .call()
        .map_err(|e| format!("Could not download latest yt-dlp: {e}"))?;
    let mut reader = resp.into_reader();
    let written = std::fs::File::create(&part)
        .and_then(|mut f| std::io::copy(&mut reader, &mut f))
        .map_err(|e| {
            let _ = std::fs::remove_file(&part);
            format!("Writing yt-dlp update failed: {e}")
        })?;

    let mut head = [0u8; 8];
    let n_head = std::fs::File::open(&part)
        .and_then(|mut f| std::io::Read::read(&mut f, &mut head))
        .unwrap_or(0);
    if let Err(e) = validate_downloaded_tool_bytes(&head[..n_head], written, expect_pe) {
        let _ = std::fs::remove_file(&part);
        return Err(e);
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&part, std::fs::Permissions::from_mode(0o755));
    }

    let _ = std::fs::remove_file(&dest);
    if std::fs::rename(&part, &dest).is_err() {
        std::fs::copy(&part, &dest).map_err(|e| {
            let _ = std::fs::remove_file(&part);
            format!("Installing yt-dlp update failed: {e}")
        })?;
        let _ = std::fs::remove_file(&part);
    }

    let ver = hidden_command("yt-dlp")
        .arg("--version")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "latest".into());
    Ok(format!("yt-dlp updated to {ver} in data/bin (no UAC required)."))
}

pub fn open_url_in_browser(url: &str) {
    #[cfg(windows)]
    {
        #[link(name = "shell32")]
        extern "system" {
            fn ShellExecuteW(
                hwnd: *mut std::ffi::c_void,
                lp_operation: *const u16,
                lp_file: *const u16,
                lp_parameters: *const u16,
                lp_directory: *const u16,
                n_show_cmd: i32,
            ) -> isize;
        }
        let op: Vec<u16> = "open\0".encode_utf16().collect();
        let target: Vec<u16> = url.encode_utf16().chain(std::iter::once(0)).collect();
        let res = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                op.as_ptr(),
                target.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                5, // SW_SHOWNORMAL
            )
        };
        if res <= 32 {
            let _ = Command::new("explorer.exe").arg(url).spawn();
        }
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
            .strip_prefix(r"\\?\")
            .unwrap_or(&raw)
            .replace('/', "\\");
        // Short 3-second debounce for the same folder prevents duplicate Explorer
        // windows on rapid double-clicks without permanently locking out the folder.
        let folder = if resolved.is_dir() {
            clean.clone()
        } else {
            resolved
                .parent()
                .map(|p| {
                    let p_raw = p.to_string_lossy();
                    p_raw
                        .strip_prefix(r"\\?\")
                        .unwrap_or(&p_raw)
                        .replace('/', "\\")
                })
                .unwrap_or_else(|| clean.clone())
        };
        static LAST_FOLDER: std::sync::Mutex<Option<(String, std::time::Instant)>> =
            std::sync::Mutex::new(None);
        if let Ok(mut last) = LAST_FOLDER.lock() {
            let now = std::time::Instant::now();
            if let Some((ref prev_folder, prev_at)) = *last {
                if prev_folder == &folder && now.duration_since(prev_at).as_secs() < 3 {
                    return;
                }
            }
            *last = Some((folder, now));
        }
        if resolved.is_file() {
            let _ = Command::new("explorer.exe")
                .raw_arg(format!("/select,\"{clean}\""))
                .spawn();
        } else if let Some(parent) = resolved.parent() {
            let p_raw = parent.to_string_lossy();
            let p_clean = p_raw
                .strip_prefix(r"\\?\")
                .unwrap_or(&p_raw)
                .replace('/', "\\");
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
