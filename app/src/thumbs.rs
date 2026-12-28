// Clip thumbnails from Windows itself, loaded on a background thread.
use eframe::egui;
use std::{collections::HashMap, path::PathBuf, sync::mpsc};
use windows::core::{GUID, HSTRING};
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::Shell::*;

type Key = (PathBuf, u64, u32); // + wanted width // path + size, so a file still being written is retried

pub struct Thumbs {
    ask: mpsc::Sender<Key>,
    got: mpsc::Receiver<(Key, Option<egui::ColorImage>, Option<u64>)>,
    cache: HashMap<Key, (Option<egui::TextureHandle>, u64)>, // picture, last used
    clock: u64,
    lengths: HashMap<PathBuf, u64>, // seconds
}

// Windows already knows how long each video is.
unsafe fn seconds(path: &PathBuf) -> windows::core::Result<u64> {
    let item: IShellItem2 = SHCreateItemFromParsingName(&HSTRING::from(path.as_os_str()), None)?;
    let duration = PROPERTYKEY { fmtid: GUID::from_u128(0x64440490_4c8b_11d1_8b70_080036b11a03), pid: 3 };
    Ok((item.GetUInt64(&duration)? + 5_000_000) / 10_000_000)
}

unsafe fn load(path: &PathBuf, width: i32) -> windows::core::Result<Option<egui::ColorImage>> {
    let item: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(path.as_os_str()), None)?;
    let bitmap = item.GetImage(SIZE { cx: width, cy: width * 9 / 16 }, SIIGBF_THUMBNAILONLY)?;
    let mut info = BITMAP::default();
    GetObjectW(bitmap.into(), size_of::<BITMAP>() as i32, Some(&mut info as *mut _ as _));
    let (w, h) = (info.bmWidth, info.bmHeight.abs());
    let mut header = BITMAPINFO::default();
    header.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w,
        biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() };
    let mut pixels = vec![0u8; (w * h * 4) as usize];
    let dc = CreateCompatibleDC(None);
    let rows = GetDIBits(dc, bitmap, 0, h as u32, Some(pixels.as_mut_ptr() as _), &mut header, DIB_RGB_COLORS);
    let _ = DeleteDC(dc);
    let _ = DeleteObject(bitmap.into());
    for p in pixels.chunks_exact_mut(4) { p.swap(0, 2); p[3] = 255; }
    Ok((rows > 0).then(|| egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &pixels)))
}

impl Thumbs {
    pub fn new(ctx: egui::Context) -> Self {
        let (ask, requests) = mpsc::channel::<Key>();
        let (send, got) = mpsc::channel();
        std::thread::spawn(move || unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            for key in requests {
                let image = load(&key.0, key.2 as i32).ok().flatten();
                let secs = seconds(&key.0).ok();
                if send.send((key, image, secs)).is_err() { break; }
                ctx.request_repaint();
            }
        });
        Thumbs { ask, got, cache: HashMap::new(), clock: 0, lengths: HashMap::new() }
    }

    pub fn secs(&self, path: &PathBuf) -> Option<u64> { self.lengths.get(path).copied() }

    pub fn get(&mut self, ctx: &egui::Context, key: (PathBuf, u64)) -> Option<egui::TextureHandle> {
        self.fetch(ctx, (key.0, key.1, 256))
    }

    // sharper picture for the large latest clip
    pub fn get_big(&mut self, ctx: &egui::Context, key: (PathBuf, u64)) -> Option<egui::TextureHandle> {
        self.fetch(ctx, (key.0, key.1, 960))
    }

    fn fetch(&mut self, ctx: &egui::Context, key: Key) -> Option<egui::TextureHandle> {
        self.clock += 1;
        while let Ok((k, image, secs)) = self.got.try_recv() {
            if let Some(secs) = secs { self.lengths.insert(k.0.clone(), secs); }
            let texture = image.map(|i| ctx.load_texture("thumb", i, egui::TextureOptions::LINEAR));
            if let Some(slot) = self.cache.get_mut(&k) { slot.0 = texture; }
        }
        if !self.cache.contains_key(&key) {
            // drop only the one unused the longest, never everything at once
            if self.cache.len() >= 48 {
                if let Some(old) = self.cache.iter().min_by_key(|e| e.1 .1).map(|e| e.0.clone()) { self.cache.remove(&old); }
            }
            self.cache.insert(key.clone(), (None, self.clock));
            let _ = self.ask.send(key.clone());
        }
        let slot = self.cache.get_mut(&key)?;
        slot.1 = self.clock;
        slot.0.clone()
    }
}
