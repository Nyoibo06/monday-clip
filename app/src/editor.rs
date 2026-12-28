// Visual trim: live preview, a strip of pictures and two handles.
use crate::ui::{chip, clock, semi, DIM};
use crate::Res;
use eframe::egui::{self, Color32, ColorImage, Rect, TextureHandle};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};
use windows::core::{GUID, HSTRING};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CoInitializeEx, StructuredStorage::PROPVARIANT, COINIT_MULTITHREADED};

const SHOTS: usize = 10;

enum Ask { Show(f32), Play(f32, f32), Stop }
enum Got { Strip(usize, ColorImage), Frame(f32, ColorImage), Ended }

struct Decoder { reader: IMFSourceReader, w: usize, h: usize, stride: i32 }

impl Decoder {
    unsafe fn open(path: &PathBuf) -> Res<Self> {
        let mut attrs = None;
        MFCreateAttributes(&mut attrs, 1)?;
        let attrs = attrs.ok_or("no attributes")?;
        attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1)?;
        let reader = MFCreateSourceReaderFromURL(&HSTRING::from(path.as_os_str()), &attrs)?;
        let video = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
        let native = reader.GetNativeMediaType(video, 0)?.GetUINT64(&MF_MT_FRAME_SIZE)?;
        let (sw, sh) = ((native >> 32) as usize, (native & 0xFFFF_FFFF) as usize);
        let w = 640.min(sw) & !1;
        let h = (w * sh / sw.max(1)) & !1;
        let kind = MFCreateMediaType()?;
        kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        kind.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
        kind.SetUINT64(&MF_MT_FRAME_SIZE, (w as u64) << 32 | h as u64)?;
        reader.SetCurrentMediaType(video, None, &kind)?;
        let stride = reader.GetCurrentMediaType(video)?.GetUINT32(&MF_MT_DEFAULT_STRIDE).map_or(w as i32 * 4, |v| v as i32);
        Ok(Decoder { reader, w, h, stride })
    }

    unsafe fn seek(&self, secs: f32) -> Res<()> {
        self.reader.SetCurrentPosition(&GUID::zeroed(), &PROPVARIANT::from((secs as f64 * 1e7) as i64))?;
        Ok(())
    }

    // next picture and its time, None at the end
    unsafe fn next(&self) -> Res<Option<(f32, IMFSample)>> {
        loop {
            let (mut flags, mut time, mut sample) = (0u32, 0i64, None);
            self.reader.ReadSample(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32, 0, None, Some(&mut flags),
                Some(&mut time), Some(&mut sample))?;
            if let Some(sample) = sample { return Ok(Some((time as f32 / 1e7, sample))); }
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 { return Ok(None); }
        }
    }

    unsafe fn image(&self, sample: &IMFSample) -> Res<ColorImage> {
        let buffer = sample.ConvertToContiguousBuffer()?;
        let (mut ptr, mut len) = (std::ptr::null_mut(), 0u32);
        buffer.Lock(&mut ptr, None, Some(&mut len))?;
        let data = std::slice::from_raw_parts(ptr, len as usize);
        let row = self.stride.unsigned_abs() as usize;
        let mut rgba = Vec::with_capacity(self.w * self.h * 4);
        for y in 0..self.h {
            let at = if self.stride < 0 { self.h - 1 - y } else { y } * row;
            let Some(line) = data.get(at..at + self.w * 4) else { break };
            for p in line.chunks_exact(4) { rgba.extend_from_slice(&[p[2], p[1], p[0], 255]); }
        }
        buffer.Unlock()?;
        rgba.resize(self.w * self.h * 4, 0);
        Ok(ColorImage::from_rgba_unmultiplied([self.w, self.h], &rgba))
    }
}

// Runs on its own thread and stops when the editor is closed.
fn work(path: PathBuf, length: f32, asks: Receiver<Ask>, out: Sender<Got>, ctx: egui::Context) -> Res<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        MFStartup(MF_VERSION, MFSTARTUP_FULL)?;
        let d = Decoder::open(&path)?;
        let send = |g: Got| { let ok = out.send(g).is_ok(); ctx.request_repaint(); ok };
        let show = |t: f32| -> Res<()> {
            d.seek(t)?;
            while let Some((at, sample)) = d.next()? {
                if at >= t - 0.02 { send(Got::Frame(at, d.image(&sample)?)); break; }
            }
            Ok(())
        };
        show(0.0)?;
        let mut pending: Option<Ask> = None;
        let mut next_shot = 0;
        loop {
            let mut ask = match pending.take().or_else(|| asks.try_recv().ok()) {
                Some(a) => a,
                None if next_shot < SHOTS => {
                    d.seek(length * next_shot as f32 / SHOTS as f32)?;
                    if let Some((_, sample)) = d.next()? { send(Got::Strip(next_shot, shrink(d.image(&sample)?))); }
                    next_shot += 1;
                    continue;
                }
                None => match asks.recv() { Ok(a) => a, Err(_) => break },
            };
            while let Ok(newer) = asks.try_recv() { ask = newer; } // only the latest matters
            match ask {
                Ask::Show(t) => show(t)?,
                Ask::Stop => {}
                Ask::Play(from, to) => {
                    d.seek(from)?;
                    let mut clock = None;
                    while let Some((at, sample)) = d.next()? {
                        if at < from { continue; }
                        if at > to { break; }
                        let start = *clock.get_or_insert_with(Instant::now);
                        std::thread::sleep(Duration::from_secs_f32(at - from).saturating_sub(start.elapsed()));
                        match asks.try_recv() {
                            Ok(a) => { pending = Some(a); break; }
                            Err(std::sync::mpsc::TryRecvError::Disconnected) => return Ok(()),
                            Err(_) => {}
                        }
                        if !send(Got::Frame(at, d.image(&sample)?)) { return Ok(()); }
                    }
                    if pending.is_none() { send(Got::Ended); }
                }
            }
        }
    }
    Ok(())
}

// timeline pictures are tiny, so keep them tiny in memory too
fn shrink(image: ColorImage) -> ColorImage {
    let [w, h] = image.size;
    let pixels = (0..h / 4).flat_map(|y| (0..w / 4).map(move |x| (x, y))).map(|(x, y)| image.pixels[y * 4 * w + x * 4]).collect();
    ColorImage { size: [w / 4, h / 4], pixels }
}

pub struct Editor {
    path: PathBuf,
    length: f32,
    from: f32,
    to: f32,
    head: f32,
    playing: bool,
    asks: Sender<Ask>,
    got: Receiver<Got>,
    strip: Vec<Option<TextureHandle>>,
    frame: Option<TextureHandle>,
    ready: bool,
}

impl Editor {
    pub fn open(ctx: &egui::Context, path: PathBuf, poster: Option<TextureHandle>) -> Res<Self> {
        let length = crate::trim::length(&path)?;
        let (asks, inbox) = channel();
        let (out, got) = channel();
        let (p, c) = (path.clone(), ctx.clone());
        std::thread::spawn(move || {
            if let Err(e) = work(p, length, inbox, out, c) { crate::log::add(&format!("preview: {e}")); }
        });
        Ok(Editor { path, length, from: 0.0, to: length, head: 0.0, playing: false, asks, got,
            strip: vec![None; SHOTS], frame: poster, ready: false })
    }

    // false = close
    pub fn show(&mut self, ui: &mut egui::Ui) -> bool {
        let ctx = &ui.ctx().clone();
        while let Ok(g) = self.got.try_recv() {
            let load = |i| ctx.load_texture("trim", i, egui::TextureOptions::LINEAR);
            match g {
                Got::Strip(i, image) => self.strip[i] = Some(load(image)),
                Got::Frame(at, image) => { self.ready = true; self.head = at; self.frame = Some(load(image)); }
                Got::Ended => self.playing = false,
            }
        }
        let width = ui.available_width() - 4.0;
        let tall = (ui.available_height() - 200.0).min(width * 9.0 / 16.0).max(150.0);
        let mut open = true;
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                if chip(ui, false, "← Back").clicked() { open = false; }
                ui.add_space(8.0);
                ui.label(egui::RichText::new(self.path.file_stem().unwrap_or_default().to_string_lossy()).font(semi(16.0)).color(Color32::WHITE));
            });
            ui.add_space(12.0);
            let (space, _) = ui.allocate_exact_size(egui::vec2(width, tall), egui::Sense::hover());
            let view = Rect::from_center_size(space.center(), egui::vec2(tall * 16.0 / 9.0, tall));
            ui.painter().rect_filled(view, 8.0, Color32::BLACK);
            match &self.frame {
                Some(t) => egui::Image::new(t).rounding(8.0).paint_at(ui, view),
                None => { ui.painter().text(view.center(), egui::Align2::CENTER_CENTER, "Loading preview...", semi(13.0), DIM); }
            }
            if !self.ready { ui.put(Rect::from_center_size(view.center(), egui::vec2(28.0, 28.0)), egui::Spinner::new().size(28.0).color(Color32::WHITE)); }
            ui.add_space(14.0);
            self.timeline(ui, width);
            ui.add_space(10.0);
            // start on the left, length in the middle, end on the right
            let (line, _) = ui.allocate_exact_size(egui::vec2(width, 20.0), egui::Sense::hover());
            let paint = ui.painter();
            paint.text(line.left_center(), egui::Align2::LEFT_CENTER, clock(self.from as u64), semi(14.0), Color32::WHITE);
            paint.text(line.right_center(), egui::Align2::RIGHT_CENTER, clock(self.to as u64), semi(14.0), Color32::WHITE);
            paint.text(line.center(), egui::Align2::CENTER_CENTER, format!("{:.0} s selected", self.to - self.from),
                egui::FontId::proportional(12.5), DIM);
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                if chip(ui, false, if self.playing { "Pause" } else { "Play (no sound)" }).clicked() {
                    self.playing = !self.playing;
                    let _ = self.asks.send(if self.playing { Ask::Play(self.from, self.to) } else { Ask::Stop });
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if chip(ui, true, "Save copy").clicked() {
                        let (p, from, to) = (self.path.clone(), self.from, self.to);
                        std::thread::spawn(move || match crate::trim::trim(&p, from, to) {
                            Ok(_) => crate::toast::show("Trimmed copy saved"),
                            Err(e) => crate::toast::show(format!("Trim failed: {e}")),
                        });
                        open = false;
                    }
                    if chip(ui, false, "Cancel").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) { open = false; }
                });
            });
        });
        open
    }

    fn timeline(&mut self, ui: &mut egui::Ui, width: f32) {
        let (area, drag) = ui.allocate_exact_size(egui::vec2(width, 66.0), egui::Sense::click_and_drag());
        let bar = area.shrink2(egui::vec2(14.0, 6.0));
        let width = bar.width();
        let p = ui.painter().clone();
        p.rect_filled(bar, 6.0, Color32::from_gray(24));
        let each = width / SHOTS as f32;
        for (i, shot) in self.strip.iter().enumerate() {
            let cell = Rect::from_min_size(bar.min + egui::vec2(i as f32 * each, 0.0), egui::vec2(each, bar.height()));
            if let Some(t) = shot {
                p.image(t.id(), cell, Rect::from_min_max(egui::pos2(0.15, 0.0), egui::pos2(0.85, 1.0)), Color32::WHITE);
            } else {
                p.rect_filled(cell.shrink(1.0), 2.0, Color32::from_gray(if i % 2 == 0 { 30 } else { 26 }));
            }
        }
        let length = self.length.max(0.1);
        let x = |t: f32| bar.left() + width * (t / length).clamp(0.0, 1.0);
        // dim what will be cut away
        for (a, b) in [(bar.left(), x(self.from)), (x(self.to), bar.right())] {
            p.rect_filled(Rect::from_x_y_ranges(a..=b, bar.y_range()), 0.0, Color32::from_black_alpha(190));
        }
        for edge in [bar.top(), bar.bottom() - 2.0] {
            p.rect_filled(Rect::from_x_y_ranges(x(self.from)..=x(self.to), edge..=edge + 2.0), 0.0, Color32::WHITE);
        }
        p.rect_filled(Rect::from_x_y_ranges(x(self.head) - 1.0..=x(self.head) + 1.0, bar.y_range()), 0.0, Color32::from_rgb(255, 68, 82));
        for at in [x(self.from), x(self.to)] {
            let grip = Rect::from_center_size(egui::pos2(at, bar.center().y), egui::vec2(16.0, bar.height() + 10.0));
            p.rect_filled(grip, 4.0, Color32::WHITE);
            p.rect_filled(Rect::from_center_size(grip.center(), egui::vec2(2.0, 16.0)), 1.0, Color32::from_gray(90));
        }
        // pick a handle the moment the button goes down, no drag distance needed
        if !(drag.is_pointer_button_down_on() || drag.clicked()) { return; }
        let Some(pos) = drag.interact_pointer_pos() else { return };
        let t = ((pos.x - bar.left()) / width).clamp(0.0, 1.0) * length;
        let id = drag.id.with("grab");
        if ui.input(|i| i.pointer.primary_pressed()) {
            let (a, b) = ((pos.x - x(self.from)).abs(), (pos.x - x(self.to)).abs());
            let pick: u8 = if a.min(b) > 26.0 { 0 } else if a < b || (a == b && pos.x < x(self.from)) { 1 } else { 2 };
            ui.data_mut(|d| d.insert_temp(id, pick));
        }
        if drag.hovered() { ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal); }
        {
            let pick = ui.data(|d| d.get_temp::<u8>(id)).unwrap_or(0);
            let gap = 1.0_f32.min(length);
            match pick {
                1 => self.from = t.min(self.to - gap).max(0.0),
                2 => self.to = t.max(self.from + gap).min(length),
                _ => {}
            }
            let head = match pick { 1 => self.from, 2 => self.to, _ => t };
            if (head - self.head).abs() > 0.03 || self.playing {
                self.head = head;
                self.playing = false;
                let _ = self.asks.send(Ask::Show(head.min(length - 0.1).max(0.0)));
            }
        }
    }
}
