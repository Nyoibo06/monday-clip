// Animated popup, drawn with smooth edges and hidden from recordings.
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::time::{Duration, Instant};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

static NEWEST: AtomicU32 = AtomicU32::new(0); // a new popup replaces the old one

// How much of a pixel is inside a shape, from its signed distance.
fn cover(d: f32) -> f32 { (0.5 - d).clamp(0.0, 1.0) }

fn line(x: f32, y: f32, a: (f32, f32), b: (f32, f32)) -> f32 {
    let (px, py, dx, dy) = (x - a.0, y - a.1, b.0 - a.0, b.1 - a.1);
    let t = ((px * dx + py * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
    (px - dx * t).hypot(py - dy * t)
}

// Draws one frame: a black pill with a small mark and one line of text.
unsafe fn paint(dc: HDC, pixels: &mut [u32], w: i32, h: i32, k: f32, message: &str, t: f32) {
    let failed = message.contains("fail") || message.contains("taken") || message.contains("not ");
    let saved = message.starts_with("Clip saved") || message.contains("copied");
    pixels.fill(0x000A0A0B);
    let draw = 1.0 - (1.0 - (t / 0.35).clamp(0.0, 1.0)).powi(3); // the mark draws itself
    for y in 0..h {
        for x in 0..(44.0 * k) as i32 {
            let (px, py) = ((x as f32 + 0.5) / k - 24.0, (y as f32 + 0.5) / k - 22.0);
            let (d, red) = if saved {
                // short stroke first, then the long one
                let (a, b) = ((draw * 2.5).min(1.0), ((draw - 0.4) / 0.6).clamp(0.0, 1.0));
                let first = line(px, py, (-6.0, 0.5), (-6.0 + 4.5 * a, 0.5 + 4.5 * a));
                let second = if b > 0.0 { line(px, py, (-1.5, 5.0), (-1.5 + 8.5 * b, 5.0 - 9.0 * b)) } else { 99.0 };
                (first.min(second) - 1.1, false)
            } else if failed {
                (line(px, py, (-4.5, -4.5), (4.5, 4.5)).min(line(px, py, (4.5, -4.5), (-4.5, 4.5))) - 1.1, true)
            } else {
                let beat = if message.starts_with("Saving") { (t * 6.0).sin() * 0.8 } else { 0.0 };
                (px.hypot(py) - 4.0 - beat, message.starts_with("Saving"))
            };
            let a = cover(d * k);
            if a > 0.0 {
                let ink: [f32; 3] = if red { [255.0, 68.0, 82.0] } else { [244.0, 244.0, 246.0] };
                let c = ink.map(|v| (10.0 + (v - 10.0) * a) as u32);
                pixels[(y * w + x) as usize] = c[0] << 16 | c[1] << 8 | c[2];
            }
        }
    }
    let mut at = RECT { left: (42.0 * k) as i32, top: 0, right: w, bottom: h - (2.0 * k) as i32 };
    let mut wide: Vec<u16> = message.encode_utf16().collect();
    DrawTextW(dc, &mut wide, &mut at, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
    let _ = GdiFlush();
    // round the ends with smooth, premultiplied alpha
    let r = h as f32 / 2.0;
    for y in 0..h {
        for x in 0..w {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5 - r);
            let a = cover((px - px.clamp(r, w as f32 - r)).hypot(py) - r);
            let c = pixels[(y * w + x) as usize];
            let ch = |shift: u32| (((c >> shift) & 255) as f32 * a) as u32;
            pixels[(y * w + x) as usize] = ((a * 255.0) as u32) << 24 | ch(16) << 16 | ch(8) << 8 | ch(0);
        }
    }
}

static VISIBLE_UNTIL: AtomicU64 = AtomicU64::new(0); // so "Saving" turns into "Saved" in place

fn now_ms() -> u64 { std::time::UNIX_EPOCH.elapsed().map_or(0, |d| d.as_millis() as u64) }

pub fn show(message: impl Into<String>) {
    let message: String = message.into().trim_end_matches('.').to_string();
    crate::log::add(&message);
    let mine = NEWEST.fetch_add(1, Ordering::SeqCst) + 1;
    std::thread::spawn(move || unsafe {
        // without this Windows stretches the popup and it looks blurry
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let k = GetDpiForSystem() as f32 / 96.0;
        let dc = CreateCompatibleDC(None);
        let font = CreateFontW(-(14.5 * k) as i32, 0, 0, 0, 600, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS, ANTIALIASED_QUALITY, 0, w!("Segoe UI Semibold"));
        SelectObject(dc, font.into());
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(dc, COLORREF(0x00F4F2F2));
        let mut measure = SIZE::default();
        let wide: Vec<u16> = message.encode_utf16().collect();
        let _ = GetTextExtentPoint32W(dc, &wide, &mut measure);
        let (w, h) = (measure.cx + (64.0 * k) as i32, (44.0 * k) as i32);

        let mut info = BITMAPINFO::default();
        info.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w,
            biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() };
        let mut bits = std::ptr::null_mut();
        let Ok(bitmap) = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) else { return };
        SelectObject(dc, bitmap.into());
        let pixels = std::slice::from_raw_parts_mut(bits as *mut u32, (w * h) as usize);

        let ex = WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT;
        let Ok(win) = CreateWindowExW(ex, w!("STATIC"), PCWSTR::null(), WS_POPUP, 0, 0, w, h,
            None, None, None, None) else { return };
        let _ = SetWindowDisplayAffinity(win, WDA_EXCLUDEFROMCAPTURE);
        let _ = ShowWindow(win, SW_SHOWNOACTIVATE);
        let x = (GetSystemMetrics(SM_CXSCREEN) - w) / 2;
        let (start, size, zero) = (Instant::now(), SIZE { cx: w, cy: h }, POINT::default());
        let life: f32 = if message.starts_with("Saving") { 6.0 } else { 2.4 };
        let already = VISIBLE_UNTIL.swap(now_ms() + (life * 1000.0) as u64, Ordering::SeqCst) > now_ms();
        loop {
            let t = start.elapsed().as_secs_f32();
            if t > life || NEWEST.load(Ordering::SeqCst) != mine { break; }
            // drops from the top edge, lifts away at the end
            let enter = if already { 1.0 } else { 1.0 - (1.0 - (t / 0.3).min(1.0)).powi(3) };
            let leave = ((life - t) / 0.22).min(1.0);
            paint(dc, pixels, w, h, k, &message, t);
            let at = POINT { x, y: (24.0 * k - 22.0 * k * (1.0 - enter.min(leave))) as i32 };
            let blend = BLENDFUNCTION { BlendOp: 0, BlendFlags: 0, SourceConstantAlpha: (255.0 * enter.min(leave)) as u8, AlphaFormat: 1 };
            let _ = UpdateLayeredWindow(win, None, Some(&at), Some(&size), Some(dc), Some(&zero),
                COLORREF(0), Some(&blend), ULW_ALPHA);
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() { DispatchMessageW(&msg); }
            let moving = t < 0.45 || life - t < 0.3 || message.starts_with("Saving");
            std::thread::sleep(Duration::from_millis(if moving { 16 } else { 80 }));
        }
        let _ = DestroyWindow(win);
        let _ = DeleteDC(dc);
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteObject(font.into());
    });
}
