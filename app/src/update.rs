// Updates from GitHub Releases. A release holds Monday.Clip.exe and version.txt.
use crate::Res;
use sha2::{Digest, Sha256};
use std::os::windows::process::CommandExt;
use std::{fs, process::Command};

// Public repository that hosts the releases.
pub const REPO: &str = "Nyoibo06/monday-clip";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

// curl.exe ships with Windows 10 and 11, so no HTTP library stays in memory.
fn download(file: &str) -> Res<Vec<u8>> {
    let url = format!("https://github.com/{REPO}/releases/latest/download/{file}");
    let curl = format!("{}\\System32\\curl.exe", std::env::var("SystemRoot")?);
    let out = Command::new(curl)
        .args(["-fsSL", "--proto", "=https", "--max-time", "120", &url])
        .creation_flags(0x0800_0000) // no console window
        .output()?;
    if !out.status.success() { return Err("download failed".into()); }
    Ok(out.stdout)
}

fn number(v: &str) -> Vec<u32> {
    v.trim().trim_start_matches('v').split('.').map(|p| p.parse().unwrap_or(0)).collect()
}

// Some((version, sha256)) when a newer release exists.
pub fn check() -> Res<Option<(String, String)>> {
    if REPO.is_empty() { return Err("updates not set up".into()); }
    let text = String::from_utf8(download("version.txt")?)?;
    let mut lines = text.trim_start_matches('\u{feff}').lines();
    let version = lines.next().ok_or("empty version file")?.trim().to_string();
    let hash = lines.next().ok_or("no hash")?.trim().to_lowercase();
    Ok((number(&version) > number(VERSION)).then_some((version, hash)))
}

// Downloads, verifies, swaps the exe and starts the new one.
pub fn install() -> Res<bool> {
    let Some((_, hash)) = check()? else { return Ok(false) };
    let data = download("Monday.Clip.exe")?;
    let got: String = Sha256::digest(&data).iter().map(|b| format!("{b:02x}")).collect();
    if got != hash { return Err("file check failed".into()); }
    let exe = std::env::current_exe()?;
    let (new, old) = (exe.with_extension("new"), exe.with_extension("old"));
    fs::write(&new, data)?;
    let _ = fs::remove_file(&old);
    fs::rename(&exe, &old)?; // Windows allows renaming a running program
    if let Err(e) = fs::rename(&new, &exe) {
        let _ = fs::rename(&old, &exe);
        return Err(e.into());
    }
    Command::new(&exe).arg("--updated").spawn()?;
    Ok(true)
}
