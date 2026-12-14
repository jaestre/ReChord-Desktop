use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub fn hidden_command(program: &str) -> Command {
    let lower = program.to_ascii_lowercase();
    debug_assert!(
        !lower.contains("powershell") && !lower.contains("pwsh") && lower != "cmd" && lower != "cmd.exe",
        "FORBIDDEN: Shell subprocess calls are banned in ReChord PC. Use native Win32/WASAPI APIs instead."
    );
    let resolved = match lower.as_str() {
        "ffmpeg" => {
            let p = std::path::Path::new(r"C:\ffmpeg\ffmpeg.exe");
            if p.exists() { p.to_string_lossy().to_string() } else { program.to_string() }
        }
        "ffprobe" => {
            let p = std::path::Path::new(r"C:\ffmpeg\ffprobe.exe");
            if p.exists() { p.to_string_lossy().to_string() } else { program.to_string() }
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
