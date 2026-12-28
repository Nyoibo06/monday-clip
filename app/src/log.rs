// Small text log, so a user's problem can be traced.
use std::{fs, io::Write, os::windows::process::CommandExt, path::PathBuf, process::Command};
use windows::Win32::System::SystemInformation::GetLocalTime;

fn file() -> PathBuf { PathBuf::from(std::env::var("APPDATA").unwrap_or_default()).join("monday_clip.log") }

pub fn add(text: &str) {
    let path = file();
    if fs::metadata(&path).is_ok_and(|m| m.len() > 200_000) { let _ = fs::remove_file(&path); }
    let t = unsafe { GetLocalTime() };
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "{:02}-{:02} {:02}:{:02}:{:02} [{}] {}", t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond,
            crate::update::VERSION, text.replace('\n', " | "));
    }
}

fn run(program: &str, args: &[&str]) -> Option<std::process::Output> {
    Command::new(program).args(args).creation_flags(0x0800_0000).output().ok()
}

// Settings without folder or device ids (they can hold the user's name), then the last log lines.
pub fn report(s: &crate::Settings, encoders: &[String]) -> String {
    let windows = run("cmd", &["/c", "ver"]).map_or(String::new(), |o| String::from_utf8_lossy(&o.stdout).trim().to_string());
    let log = fs::read_to_string(file()).unwrap_or_default();
    let lines: Vec<&str> = log.lines().collect();
    format!("Monday.Clip {}\n{windows}\nVideo: {}p (0 = screen), {} fps, {} Mbps, encoder {}\nClip: {} s, sleep: {}\nSound: {}, mic: {}%\nEncoders: {}\n\n{}",
        crate::update::VERSION, s.height, s.fps, s.mbps, s.encoder, s.clip_secs, s.watch, if s.game.is_empty() { "all PC" } else { &s.game },
        s.mic, encoders.join("; "), lines[lines.len().saturating_sub(80)..].join("\n"))
}

// "Start with Windows" is one value in the user's own Run key.
const RUN: &str = "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run";

pub fn autostart() -> bool { run("reg", &["query", RUN, "/v", "Monday.Clip"]).is_some_and(|o| o.status.success()) }

pub fn set_autostart(on: bool) {
    let Ok(exe) = std::env::current_exe() else { return };
    let value = format!("\"{}\" --tray", exe.display());
    let done = if on { run("reg", &["add", RUN, "/v", "Monday.Clip", "/d", &value, "/f"]) }
        else { run("reg", &["delete", RUN, "/v", "Monday.Clip", "/f"]) };
    if !done.is_some_and(|o| o.status.success()) { add("could not change start with Windows"); }
}
