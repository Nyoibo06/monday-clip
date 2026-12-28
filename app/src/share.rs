// Clip names, copy to clipboard, and a smaller copy for Discord.
use crate::Res;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use windows::core::HSTRING;
use windows::Media::MediaProperties::{MediaEncodingProfile, VideoEncodingQuality};
use windows::Media::Transcoding::MediaTranscoder;
use windows::Storage::{CreationCollisionOption, StorageFile, StorageFolder};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::Shell::DROPFILES;

fn friendly(exe: &str) -> String {
    let name = exe.trim_end_matches(".exe");
    let low = name.to_lowercase();
    for (key, nice) in [("roblox", "Roblox"), ("fivem", "FiveM"), ("javaw", "Minecraft"),
        ("valorant", "Valorant"), ("fortnite", "Fortnite"), ("gta5", "GTA V")] {
        if low.starts_with(key) { return nice.into(); }
    }
    name.split("-Win64").next().unwrap_or(name).to_string()
}

// "FiveM - 27 Des 21.40.mp4", with (2), (3) if that already exists
pub fn clip_path(folder: &Path) -> PathBuf {
    let game = crate::apps::game_name().map_or("Clip".into(), |e| friendly(&e));
    let t = unsafe { GetLocalTime() };
    let month = ["Jan", "Feb", "Mar", "Apr", "Mei", "Jun", "Jul", "Agu", "Sep", "Okt", "Nov", "Des"][(t.wMonth as usize - 1).min(11)];
    let base = format!("{game} - {} {month} {:02}.{:02}", t.wDay, t.wHour, t.wMinute);
    let mut path = folder.join(format!("{base}.mp4"));
    let mut n = 2;
    while path.exists() {
        path = folder.join(format!("{base} ({n}).mp4"));
        n += 1;
    }
    path
}

pub fn rename(path: &Path, new: &str) -> bool {
    let clean: String = new.chars().filter(|c| !"\\/:*?\"<>|".contains(*c)).collect();
    let clean = clean.trim().trim_end_matches('.');
    let to = path.with_file_name(format!("{clean}.mp4"));
    !clean.is_empty() && !to.exists() && std::fs::rename(path, to).is_ok()
}

// Puts the file itself on the clipboard, so Ctrl+V in Discord attaches it.
pub fn copy_file(path: &Path) -> Res<()> {
    let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
    wide.extend([0, 0]);
    let header = size_of::<DROPFILES>();
    let mut data = vec![0u8; header];
    unsafe { std::ptr::write_unaligned(data.as_mut_ptr() as *mut DROPFILES, DROPFILES { pFiles: header as u32, fWide: true.into(), ..Default::default() }) };
    data.extend(wide.iter().flat_map(|c| c.to_le_bytes()));
    set_clipboard(15, &data) // 15 = file list
}

pub fn copy_text(text: &str) -> Res<()> {
    let data: Vec<u8> = text.encode_utf16().chain([0]).flat_map(|c| c.to_le_bytes()).collect();
    set_clipboard(13, &data) // 13 = unicode text
}

fn set_clipboard(format: u32, data: &[u8]) -> Res<()> {
    unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, data.len())?;
        let ptr = GlobalLock(memory) as *mut u8;
        std::ptr::copy_nonoverlapping(data.as_ptr(), ptr, data.len());
        let _ = GlobalUnlock(memory);
        OpenClipboard(None)?;
        let done = EmptyClipboard().and_then(|_| SetClipboardData(format, Some(HANDLE(memory.0))).map(|_| ()));
        let _ = CloseClipboard();
        done?;
    }
    Ok(())
}

// Discord's free limit is 20 MB, so aim for 19.
fn compress(path: &Path) -> Res<PathBuf> {
    unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
    let input = StorageFile::GetFileFromPathAsync(&HSTRING::from(path.as_os_str()))?.join()?;
    let secs = input.Properties()?.GetVideoPropertiesAsync()?.join()?.Duration()?.Duration as f64 / 1e7;
    let video = (19_000_000.0 * 8.0 * 0.93 / secs.max(1.0)) as i64 - 96_000;
    if video < 250_000 { return Err("too long for 20 MB".into()); }
    let quality = if video < 1_200_000 { VideoEncodingQuality::Wvga } else if video < 5_000_000 { VideoEncodingQuality::HD720p }
        else { VideoEncodingQuality::HD1080p };
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let name = HSTRING::from(format!("{stem} (Discord).mp4"));
    let folder = path.parent().ok_or("no folder")?;
    let out = StorageFolder::GetFolderFromPathAsync(&HSTRING::from(folder.as_os_str()))?.join()?.CreateFileAsync(&name, CreationCollisionOption::ReplaceExisting)?.join()?;
    let profile = MediaEncodingProfile::CreateMp4(quality)?;
    profile.Video()?.SetBitrate(video.min(8_000_000) as u32)?;
    profile.Audio()?.SetBitrate(96_000)?;
    let job = MediaTranscoder::new()?.PrepareFileTranscodeAsync(&input, &out, &profile)?.join()?;
    if !job.CanTranscode()? { return Err("Windows cannot convert it".into()); }
    job.TranscodeAsync()?.join()?;
    Ok(path.with_file_name(name.to_string()))
}

pub fn for_discord(path: PathBuf) {
    crate::toast::show("Compressing, keep this window open");
    std::thread::spawn(move || {
        // already small enough: just copy it
        let small = std::fs::metadata(&path).is_ok_and(|m| m.len() <= 19_000_000);
        let result = if small { Ok(path.clone()) } else { compress(&path) };
        match result.and_then(|file| copy_file(&file)) {
            Ok(()) => crate::toast::show("Discord clip copied, press Ctrl+V"),
            Err(e) => crate::toast::show(format!("Compress failed: {e}")),
        }
    });
}
