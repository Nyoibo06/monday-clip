// Background recorder: tray icon and hotkey, no window and no UI toolkit in memory.
use crate::{engine, Control, Settings};
use std::sync::{atomic::{AtomicBool, Ordering}, Arc};
use std::{cell::RefCell, thread::JoinHandle, time::Instant};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const SAVE: u32 = WM_APP + 1;
pub const RELOAD: u32 = WM_APP + 2;
const TRAY: u32 = WM_APP + 3;
const QUIT: u32 = WM_APP + 4;
pub const UPDATE: u32 = WM_APP + 5;

fn show_popup(version: &str) {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::process::Command::new(exe).args(["--update", version]).spawn();
    }
}
const CLASS: PCWSTR = w!("MondayClipTray");

fn status_file() -> std::path::PathBuf { std::env::temp_dir().join("monday_clip_status.txt") }
pub fn read_status() -> String { std::fs::read_to_string(status_file()).unwrap_or_default() }

pub fn send(message: u32) {
    unsafe {
        if let Ok(win) = FindWindowW(CLASS, None) {
            let _ = PostMessageW(Some(win), message, WPARAM(0), LPARAM(0));
        }
    }
}

fn open_window() {
    unsafe {
        if let Ok(win) = FindWindowW(None, w!("Monday.Clip")) {
            let _ = ShowWindow(win, SW_RESTORE);
            let _ = SetForegroundWindow(win);
        } else if let Ok(exe) = std::env::current_exe() {
            let _ = std::process::Command::new(exe).arg("--ui").spawn();
        }
    }
}

struct State { control: Control, engine: Option<JoinHandle<()>>, shown: String, seen: Option<Instant>, ticks: u32 }

thread_local! { static STATE: RefCell<Option<State>> = const { RefCell::new(None) }; }

impl State {
    fn stop(&mut self) {
        self.control.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.engine.take() { let _ = t.join(); }
    }
    // sleep mode: record only while the chosen game runs (plus 60 s to save the ending)
    fn check(&mut self) {
        let watch = &self.control.settings.watch;
        if !watch.is_empty() && crate::apps::find(watch).is_some() { self.seen = Some(Instant::now()); }
        let wanted = watch.is_empty() || self.seen.is_some_and(|t| t.elapsed().as_secs() < 60);
        if wanted && self.engine.is_none() {
            self.start();
        } else if !wanted {
            if self.engine.is_some() { self.stop(); }
            self.control.say("Sleeping until your game opens");
        }
    }
    fn start(&mut self) {
        self.control.stop = Arc::new(AtomicBool::new(false));
        self.engine = Some(engine::start(self.control.clone()));
    }
}

unsafe fn hotkey(win: HWND, key: u32) {
    let _ = UnregisterHotKey(Some(win), 1);
    if RegisterHotKey(Some(win), 1, HOT_KEY_MODIFIERS(key >> 8) | MOD_NOREPEAT, key & 0xFF).is_err() {
        crate::toast::show("Hotkey is taken, pick another");
    }
}

unsafe fn icon_data(win: HWND) -> NOTIFYICONDATAW {
    let mut data = NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: win, uID: 1,
        uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP, uCallbackMessage: TRAY, ..Default::default() };
    let module = GetModuleHandleW(None).unwrap_or_default();
    data.hIcon = LoadIconW(Some(module.into()), PCWSTR(1 as *const u16)).unwrap_or_default();
    for (to, c) in data.szTip.iter_mut().zip("Monday.Clip".encode_utf16()) { *to = c; }
    data
}

unsafe fn menu(win: HWND) {
    let Ok(menu) = CreatePopupMenu() else { return };
    let _ = AppendMenuW(menu, MF_STRING, 1, w!("Open Monday.Clip"));
    let _ = AppendMenuW(menu, MF_STRING, 2, w!("Save clip"));
    let _ = AppendMenuW(menu, MF_STRING, 4, w!("Check for updates"));
    let _ = AppendMenuW(menu, MF_STRING, 3, w!("Quit"));
    let mut at = POINT::default();
    let _ = GetCursorPos(&mut at);
    let _ = SetForegroundWindow(win);
    let pick = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, at.x, at.y, None, win, None);
    let _ = DestroyMenu(menu);
    match pick.0 {
        1 => open_window(),
        2 => { let _ = PostMessageW(Some(win), SAVE, WPARAM(0), LPARAM(0)); }
        3 => { let _ = DestroyWindow(win); }
        4 => check_now(),
        _ => {}
    }
}

// from the tray menu
fn check_now() {
    std::thread::spawn(|| match crate::update::check() {
        Ok(Some((v, _))) => show_popup(&v),
        Ok(None) => crate::toast::show("You have the latest version"),
        Err(e) => crate::toast::show(format!("Update check failed: {e}")),
    });
}

// downloading happens off the message thread, so the hotkey keeps working
fn update_now() {
    std::thread::spawn(|| {
        crate::toast::show("Downloading update");
        match crate::update::install() {
            Ok(true) => send(QUIT),
            Ok(false) => crate::toast::show("You have the latest version"),
            Err(e) => crate::toast::show(format!("Update failed: {e}")),
        }
    });
}

fn with(f: impl FnOnce(&mut State)) {
    STATE.with(|s| { if let Ok(mut s) = s.try_borrow_mut() { if let Some(s) = s.as_mut() { f(s) } } });
}

unsafe extern "system" fn proc(win: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_HOTKEY | SAVE => with(|s| {
            if s.engine.is_some() { s.control.save.store(true, Ordering::Relaxed); }
            else { crate::toast::show("Sleeping, not recording"); }
        }),
        RELOAD => with(|s| {
            let new = Settings::load();
            hotkey(win, new.key);
            // only a real recording change clears the buffer
            let mut same = new.clone();
            same.key = s.control.settings.key;
            let restart = same != s.control.settings;
            if restart { s.stop(); }
            s.control.settings = new;
            if restart { s.seen = None; s.check(); }
        }),
        WM_TIMER => with(|s| {
            s.ticks += 1;
            if s.ticks % 4 == 0 { s.check(); } // every 2 seconds
            let now = s.control.status.lock().unwrap().clone();
            if now != s.shown { let _ = std::fs::write(status_file(), &now); s.shown = now; }
        }),
        TRAY => match lp.0 as u32 {
            WM_LBUTTONUP => open_window(),
            WM_RBUTTONUP => menu(win),
            _ => {}
        },
        QUIT => { let _ = DestroyWindow(win); }
        UPDATE => update_now(),
        WM_DESTROY => {
            let _ = Shell_NotifyIconW(NIM_DELETE, &icon_data(win));
            with(|s| s.stop());
            let _ = std::fs::remove_file(status_file());
            PostQuitMessage(0);
        }
        _ => return DefWindowProcW(win, msg, wp, lp),
    }
    LRESULT(0)
}

// false = a recorder is already running
pub fn run() -> bool {
    unsafe {
        // after an update, give the old version a moment to exit
        let mut tries = if std::env::args().any(|a| a == "--updated") { 50 } else { 0 };
        loop {
            let mutex = CreateMutexW(None, false, w!("MondayClipRecorder"));
            if GetLastError() != ERROR_ALREADY_EXISTS { break; }
            if let Ok(m) = mutex { let _ = CloseHandle(m); }
            if tries == 0 { return false; }
            tries -= 1;
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        if let Ok(exe) = std::env::current_exe() { let _ = std::fs::remove_file(exe.with_extension("old")); }
        // check at start and every 6 hours; never pop up over a game
        let mut wait = if std::env::args().any(|a| a == "--tray") { 60 } else { 6 * 3600 };
        std::thread::spawn(move || loop {
            std::thread::sleep(std::time::Duration::from_secs(wait));
            wait = 6 * 3600;
            if let Ok(Some((v, _))) = crate::update::check() {
                while crate::apps::playing() { std::thread::sleep(std::time::Duration::from_secs(30)); }
                show_popup(&v);
                break; // ask once per run
            }
        });
        let _ = std::fs::remove_dir_all(std::env::temp_dir().join("clipper_app"));
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), lpszClassName: CLASS, ..Default::default() });
        let Ok(win) = CreateWindowExW(Default::default(), CLASS, CLASS, WS_POPUP, 0, 0, 0, 0,
            None, None, None, None) else { return true };
        let settings = Settings::load();
        let control = Control { settings, stop: Arc::default(), save: Arc::default(), status: Arc::default() };
        hotkey(win, control.settings.key);
        let mut state = State { control, engine: None, shown: String::new(), seen: None, ticks: 0 };
        state.check();
        STATE.with(|s| *s.borrow_mut() = Some(state));
        let _ = Shell_NotifyIconW(NIM_ADD, &icon_data(win));
        SetTimer(Some(win), 1, 500, None);
        if std::env::args().any(|a| a == "--updated") {
            if let Ok(old) = FindWindowW(None, w!("Monday.Clip")) {
                let _ = PostMessageW(Some(old), WM_CLOSE, WPARAM(0), LPARAM(0));
                std::thread::sleep(std::time::Duration::from_millis(800));
            }
        }
        if !std::env::args().any(|a| a == "--tray") { open_window(); } // quiet at Windows start
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 { DispatchMessageW(&msg); }
    }
    true
}
