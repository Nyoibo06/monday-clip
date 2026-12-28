// Finds running apps, for "game audio only".
use windows::core::BOOL;
use windows::Win32::Foundation::*;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::UI::WindowsAndMessaging::*;

// (pid, parent pid, exe name)
fn processes() -> Vec<(u32, u32, String)> {
    let mut list = Vec::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return list };
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(snap, &mut e).is_ok();
        while ok {
            let len = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(0);
            list.push((e.th32ProcessID, e.th32ParentProcessID, String::from_utf16_lossy(&e.szExeFile[..len])));
            ok = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    list
}

// The top process with this name (its child processes are captured too).
pub fn root_pid(name: &str) -> Option<u32> {
    let all = processes();
    let same = |p: &(u32, u32, String)| p.2.eq_ignore_ascii_case(name);
    all.iter().filter(|p| same(p))
        .find(|p| !all.iter().any(|q| q.0 == p.1 && same(q)))
        .map(|p| p.0)
}

unsafe extern "system" fn each(win: HWND, data: LPARAM) -> BOOL {
    if IsWindowVisible(win).as_bool() && GetWindowTextLengthW(win) > 0 {
        let mut pid = 0;
        GetWindowThreadProcessId(win, Some(&mut pid));
        (*(data.0 as *mut Vec<u32>)).push(pid);
    }
    true.into()
}

// Exe names of apps that have a window open.
pub fn running() -> Vec<String> {
    let mut pids: Vec<u32> = Vec::new();
    unsafe { let _ = EnumWindows(Some(each), LPARAM(&mut pids as *mut _ as isize)); }
    let mut names: Vec<String> = processes().into_iter()
        .filter(|p| pids.contains(&p.0) && p.0 != std::process::id())
        // explorer starts almost every app, so "its sound" would be everything
        .filter(|p| !["explorer.exe", "discord.exe", "monday.clip.exe", "applicationframehost.exe"]
            .contains(&p.2.to_lowercase().as_str()))
        .map(|p| p.2).collect();
    names.sort_by_key(|n| n.to_lowercase());
    names.dedup();
    names
}

use windows::core::PWSTR;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::HiDpi::*;

pub const AUTO: &str = "auto";
static LAST_GAME: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

// Not games, even when they fill the screen.
const NOT_GAMES: [&str; 17] = ["explorer.exe", "discord.exe", "monday.clip.exe", "chrome.exe", "msedge.exe",
    "firefox.exe", "brave.exe", "opera.exe", "vlc.exe", "obs64.exe", "steam.exe", "steamwebhelper.exe",
    "wallpaper32.exe", "wallpaper64.exe", "applicationframehost.exe", "searchhost.exe", "lockapp.exe"];
const KNOWN: [&str; 4] = ["robloxplayerbeta.exe", "javaw.exe", "valorant-win64-shipping.exe", "fortniteclient-win64-shipping.exe"];
const GAME_FOLDERS: [&str; 5] = ["\\steamapps\\common\\", "\\roblox\\versions\\", "\\epic games\\", "\\riot games\\", "\\xboxgames\\"];

// The game in the foreground right now, if it looks like one.
unsafe fn in_front() -> Option<String> {
    SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    let win = GetForegroundWindow();
    let mut pid = 0;
    GetWindowThreadProcessId(win, Some(&mut pid));
    let name = processes().into_iter().find(|p| p.0 == pid)?.2;
    let low = name.to_lowercase();
    if pid == std::process::id() || NOT_GAMES.contains(&low.as_str()) { return None; }
    if KNOWN.contains(&low.as_str()) { return Some(name); }

    // installed in a game library? (anti-cheat may refuse this, then we check the screen)
    if let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
        let mut path = [0u16; 520];
        let mut len = path.len() as u32;
        let ok = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut len).is_ok();
        let _ = CloseHandle(process);
        let path = String::from_utf16_lossy(&path[..len as usize]).to_lowercase();
        if ok && GAME_FOLDERS.iter().any(|f| path.contains(f)) { return Some(name); }
    }

    // covers the whole monitor, taskbar included
    let mut window = RECT::default();
    GetWindowRect(win, &mut window).ok()?;
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    if !GetMonitorInfoW(MonitorFromWindow(win, MONITOR_DEFAULTTONEAREST), &mut info).as_bool() { return None; }
    let screen = info.rcMonitor;
    (window.left <= screen.left && window.top <= screen.top
        && window.right >= screen.right && window.bottom >= screen.bottom).then_some(name)
}

pub fn playing() -> bool { unsafe { in_front() }.is_some() }

// Remembers the game while it keeps running, even after alt-tab.
pub fn auto_game() -> Option<String> {
    let front = unsafe { in_front() };
    let mut last = LAST_GAME.lock().unwrap();
    if let Some(name) = front {
        if last.as_deref() != Some(name.as_str()) {
            crate::toast::show(format!("Game found: {}", name.trim_end_matches(".exe")));
            *last = Some(name);
        }
    } else if last.as_deref().is_some_and(|n| root_pid(n).is_none()) {
        *last = None;
    }
    last.clone()
}

// "auto" or an exe name -> the process to follow
pub fn find(choice: &str) -> Option<u32> {
    if choice == AUTO { root_pid(&auto_game()?) } else { root_pid(choice) }
}

// the game for a clip's file name, without any popup
pub fn game_name() -> Option<String> {
    unsafe { in_front() }.or_else(|| LAST_GAME.lock().unwrap().clone())
}
