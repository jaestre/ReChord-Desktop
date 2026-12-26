//! File logging on every platform, for reports that come in after the fact.
//!
//! The app writes `bitchord.log` beside its settings (see `data_dir`), keeping the
//! previous run as `bitchord.prev.log` — the run that crashed is the interesting one,
//! and it must survive the relaunch. Warnings and errors land there from every part
//! of the app, panics included, so a silent "it just disappeared" report comes with
//! evidence. The sign-in webview children log to their own file, since they are
//! separate processes that outlive the user's patience for watching them.
//!
//! `RUST_LOG` (or `YTM_DEFAULT_LOG` for a test build) picks the filter as usual;
//! `YTM_LOG=<path>` sends the main log somewhere else instead.

use std::io::Write;
use std::path::{Path, PathBuf};

/// Where and how the logger writes.
enum Kind {
    /// The main app: rotate the last run's log aside and start a fresh one.
    Main,
    /// A webview child (`login` / `spotify` / `turnstile`): append to its own file.
    Child(&'static str),
    /// A dev run with `YTM_LOG=<path>`: exactly there, no rotation.
    Dev(PathBuf),
}

/// Log to `dir/bitchord.log`, with the last run kept beside it as `.prev.log`.
pub fn init(dir: &Path) {
    // Dev hook: YTM_LOG=<path> logs there (test runs beside a running copy).
    if let Some(path) = std::env::var_os("YTM_LOG") {
        setup(dir, Kind::Dev(path.into()));
    } else {
        setup(dir, Kind::Main);
    }
}

/// Log to `dir/bitchord-<tag>.log` (appended across runs), for a child process.
pub fn init_child(dir: &Path, tag: &'static str) {
    setup(dir, Kind::Child(tag));
}

fn setup(dir: &Path, kind: Kind) {
    // Where this run's log goes, and what to say about it in the banner.
    let (file, path_note) = match &kind {
        Kind::Main => {
            let _ = std::fs::create_dir_all(dir);
            let path = dir.join("bitchord.log");
            // The last run's log too: reopening the app after a problem would otherwise
            // wipe it. Held open by nobody (single instance) — but a copy frozen from an
            // earlier crash may still have it, and then this run simply starts fresh.
            let _ = std::fs::rename(&path, dir.join("bitchord.prev.log"));
            match std::fs::File::create(&path) {
                Ok(f) => (Some(f), path.display().to_string()),
                Err(e) => (None, format!("nowhere (couldn't create {}: {e})", path.display())),
            }
        }
        Kind::Child(tag) => {
            let _ = std::fs::create_dir_all(dir);
            let path = dir.join(format!("bitchord-{tag}.log"));
            match std::fs::OpenOptions::new().create(true).append(true).open(&path) {
                Ok(f) => (Some(f), path.display().to_string()),
                Err(e) => (None, format!("nowhere (couldn't open {}: {e})", path.display())),
            }
        }
        Kind::Dev(path) => match std::fs::File::create(path) {
            Ok(f) => (Some(f), path.display().to_string()),
            Err(e) => (None, format!("nowhere (couldn't create {}: {e})", path.display())),
        },
    };

    let mut builder = env_logger::Builder::from_env(
        // A test build can be made more talkative: YTM_DEFAULT_LOG=warn,bitchord=debug cargo build.
        env_logger::Env::default().default_filter_or(option_env!("YTM_DEFAULT_LOG").unwrap_or("warn,bitchord=info")),
    );
    match file {
        // Debug builds echo to the terminal as well (`cargo run` still talks); release
        // builds have no console on Windows, where writing to stderr just fails quietly.
        Some(f) => builder.target(env_logger::Target::Pipe(Box::new(Tee { file: f, stderr: cfg!(debug_assertions), complained: false }))),
        None => builder.target(env_logger::Target::Stderr),
    };
    // try_init, not init: a second setup in one process (a test, say) must not
    // take the app down over a logger that is already there.
    let _ = builder.try_init();

    // A panic while the window is up, or while hidden in the tray, used to vanish with
    // the window (release builds have no console): put it in the log before dying.
    let next = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        let name = thread.name().unwrap_or("<unnamed>");
        log::error!("panic on thread {name}: {info}");
        next(info);
    }));

    let args: Vec<String> = std::env::args().collect();
    log::info!(
        "=== BitChord {} ({}/{}) ===",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH
    );
    log::info!("log: {path_note}; data: {}", dir.display());
    log::info!("args: {args:?}");
    #[cfg(windows)]
    log_native_crashes();
}

/// A crash in native code (a graphics or audio driver, a C library) isn't a panic: Windows
/// ends the app, and only Event Viewer says why. This puts the error and the DLL
/// it was in into the log first, then lets Windows carry on as before.
#[cfg(windows)]
fn log_native_crashes() {
    use windows::Win32::Foundation::HMODULE;
    use windows::Win32::System::Diagnostics::Debug::{EXCEPTION_POINTERS, SetUnhandledExceptionFilter};
    use windows::Win32::System::LibraryLoader::{GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, GetModuleFileNameW, GetModuleHandleExW};
    unsafe extern "system" fn crashed(info: *const EXCEPTION_POINTERS) -> i32 {
        // SAFETY: Windows hands over valid pointers (or null); the module lookup only reads.
        unsafe {
            if let Some(rec) = info.as_ref().and_then(|i| i.ExceptionRecord.as_ref()) {
                let at = rec.ExceptionAddress as usize;
                let mut module = HMODULE::default();
                let flags = GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT;
                let (dll, offset) = if GetModuleHandleExW(flags, windows::core::PCWSTR(at as *const u16), &mut module).is_ok() {
                    let mut name = [0u16; 260];
                    let n = GetModuleFileNameW(Some(module), &mut name) as usize;
                    (String::from_utf16_lossy(&name[..n]), at - module.0 as usize)
                } else {
                    ("unknown module".to_owned(), at)
                };
                log::error!("crash: exception {:#010x} in {dll} at +{offset:#x}", rec.ExceptionCode.0 as u32);
                log::logger().flush();
            }
        }
        // EXCEPTION_CONTINUE_SEARCH: Windows ends the app and records it, as without this.
        0
    }
    // SAFETY: a plain function pointer, set once at startup.
    unsafe { SetUnhandledExceptionFilter(Some(crashed)) };
}

/// A log writer that goes to the file, and to stderr as well where that can be seen.
struct Tee {
    file: std::fs::File,
    stderr: bool,
    /// Set after the first failed write, so a full disk is complained about once
    /// instead of once per line.
    complained: bool,
}

impl Write for Tee {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        if self.stderr {
            let _ = std::io::stderr().write_all(buf);
            let _ = std::io::stderr().flush();
        }
        match self.file.write_all(buf).and_then(|_| self.file.flush()) {
            Ok(()) => self.complained = false,
            Err(e) => {
                // Never take the logger down with the file: say it once on stderr.
                if !self.complained {
                    self.complained = true;
                    let _ = std::io::stderr().write_all(format!("bitchord: log file write failed: {e}\n").as_bytes());
                }
            }
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        let _ = self.file.flush();
        Ok(())
    }
}


/// Redacts sensitive tokens, cookies, and authorization headers from log lines before export.
fn redact_sensitive_line(line: &str) -> String {
    let mut out = line.to_owned();
    for key in [
        "X-Plex-Token=",
        "x-plex-token=",
        "api_key=",
        "Token=\"",
        "access_token=",
        "Authorization: ",
        "Cookie: ",
        "cookie ",
    ] {
        if let Some(pos) = out.find(key) {
            let start = pos + key.len();
            let rest = &out[start..];
            let end_rel = rest
                .find(|c: char| matches!(c, '&' | ' ' | '"' | '\'' | '\r' | '\n' | ',' | ';'))
                .unwrap_or(rest.len());
            if end_rel > 0 {
                out.replace_range(start..start + end_rel, "<REDACTED>");
            }
        }
    }
    out
}

/// Writes a unified, privacy-redacted ReChord diagnostic report containing system/build info,
/// audio pipeline state, bundled tool checks, and recent main/previous/child error logs.
pub fn export_diagnostics_bundle(
    data_dir: &Path,
    runtime_summary: &str,
    dest_path: &Path,
) -> anyhow::Result<PathBuf> {
    use std::fmt::Write as FmtWrite;

    let mut report = String::with_capacity(64 * 1024);
    let now_secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let _ = writeln!(report, "============================================================");
    let _ = writeln!(report, "ReChord Desktop Diagnostic & Error Log Bundle");
    let _ = writeln!(report, "============================================================");
    let _ = writeln!(report, "Build: ReChord Desktop v1.20.0 (Wave 14 Verified, pkg {})", env!("CARGO_PKG_VERSION"));
    let _ = writeln!(report, "Platform: {} / {}", std::env::consts::OS, std::env::consts::ARCH);
    let _ = writeln!(report, "Exported Unix Timestamp: {now_secs}");
    let _ = writeln!(report, "Data Dir: {}", data_dir.display());
    let _ = writeln!(report, "\n--- Runtime State ---\n{runtime_summary}");

    let mut log_files: Vec<PathBuf> = Vec::new();
    for primary in ["bitchord.log", "bitchord.prev.log"] {
        let p = data_dir.join(primary);
        if p.is_file() {
            log_files.push(p);
        }
    }
    if let Ok(rd) = std::fs::read_dir(data_dir) {
        let mut extras: Vec<PathBuf> = rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_file() && p.extension().is_some_and(|e| e == "log") && !log_files.contains(p))
            .collect();
        extras.sort();
        log_files.extend(extras);
    }

    if log_files.is_empty() {
        let _ = writeln!(report, "\n--- Logs ---\n(No .log files found in data directory yet.)");
    } else {
        const MAX_LINES_PER_FILE: usize = 600;
        for path in log_files {
            let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("log");
            let _ = writeln!(report, "\n============================================================");
            let _ = writeln!(report, "LOG FILE: {name}");
            let _ = writeln!(report, "============================================================");
            match std::fs::read_to_string(&path) {
                Ok(content) => {
                    let lines: Vec<&str> = content.lines().collect();
                    let start = lines.len().saturating_sub(MAX_LINES_PER_FILE);
                    if start > 0 {
                        let _ = writeln!(report, "... (showing last {MAX_LINES_PER_FILE} of {} lines) ...", lines.len());
                    }
                    for line in &lines[start..] {
                        let _ = writeln!(report, "{}", redact_sensitive_line(line));
                    }
                }
                Err(e) => {
                    let _ = writeln!(report, "(Could not read {name}: {e})");
                }
            }
        }
    }

    if let Some(parent) = dest_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    std::fs::write(dest_path, report.as_bytes())?;
    Ok(dest_path.to_path_buf())
}
