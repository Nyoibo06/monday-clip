// Settings, and starting or stopping the recorder.
use crate::{audio, encoder, frames, Res};
use std::sync::{atomic::{AtomicBool, Ordering}, mpsc, Arc, Mutex};
use std::{thread::JoinHandle, time::Duration};
use windows::Win32::Graphics::Direct3D11::*;
use windows_capture::capture::{Context, GraphicsCaptureApiHandler};
use windows_capture::frame::Frame;
use windows_capture::graphics_capture_api::{GraphicsCaptureApi, InternalCaptureControl};
use windows_capture::monitor::Monitor;
use windows_capture::settings as wc;

pub const CLIP_TIMES: [(u32, &str); 4] = [(30, "30 sec"), (60, "1 min"), (300, "5 min"), (600, "10 min")];

// Hotkeys are stored as (modifiers << 8 | virtual key). F1 is 0x70; F12 is reserved by Windows.
pub const KEYS: [(u32, &str); 17] = [(0x70, "F1"), (0x71, "F2"), (0x72, "F3"), (0x73, "F4"), (0x74, "F5"),
    (0x75, "F6"), (0x76, "F7"), (0x77, "F8"), (0x78, "F9"), (0x79, "F10"), (0x7A, "F11"), (0x2D, "Insert"),
    (0x24, "Home"), (0x23, "End"), (0x21, "Page Up"), (0x22, "Page Down"), (0x13, "Pause")];
pub const MODS: [(u32, &str); 3] = [(2, "Ctrl"), (1, "Alt"), (4, "Shift")];

pub fn key_name(key: u32) -> String {
    let mut name: String = MODS.iter().filter(|m| (key >> 8) & m.0 != 0).map(|m| format!("{}+", m.1)).collect();
    name += KEYS.iter().find(|k| k.0 == key & 0xFF).map_or("?", |k| k.1);
    name
}

#[derive(Clone, PartialEq)]
pub struct Settings { pub clip_secs: u32, pub height: u32, pub fps: u32, pub mbps: u32, pub encoder: usize, pub folder: String, pub key: u32, pub mic: u32, pub game: String, pub mic_id: String, pub watch: String }

fn config() -> String { format!("{}\\clipper_app.txt", std::env::var("APPDATA").unwrap_or_default()) }

impl Settings {
    pub fn load() -> Self {
        let home = std::env::var("USERPROFILE").unwrap_or_default();
        let text = std::fs::read_to_string(config()).unwrap_or_default();
        let v: Vec<&str> = text.lines().collect();
        let num = |i: usize, d: u32| v.get(i).and_then(|s| s.parse().ok()).unwrap_or(d);
        Settings { clip_secs: CLIP_TIMES.iter().map(|t| t.0).min_by_key(|t| t.abs_diff(num(0, 30))).unwrap_or(30),
            key: num(6, 0x77), mic: num(7, 0).min(200), game: v.get(8).map(|s| s.to_string()).unwrap_or_default(),
            mic_id: v.get(9).map(|s| s.to_string()).unwrap_or_default(),
            watch: v.get(10).map(|s| s.to_string()).unwrap_or_default(), height: num(1, 1080), fps: num(2, 60).clamp(30, 120),
            mbps: num(3, 16).clamp(4, 80), encoder: num(4, 0) as usize,
            folder: v.get(5).map(|s| s.to_string()).unwrap_or(format!("{home}\\Videos\\Clips")) }
    }
    pub fn save(&self) {
        let _ = std::fs::write(config(), format!("{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}",
            self.clip_secs, self.height, self.fps, self.mbps, self.encoder, self.folder, self.key, self.mic, self.game, self.mic_id, self.watch));
    }
}

#[derive(Clone)]
pub struct Control { pub settings: Settings, pub stop: Arc<AtomicBool>, pub save: Arc<AtomicBool>, pub status: Arc<Mutex<String>> }

impl Control {
    pub fn say(&self, text: impl Into<String>) {
        let text = text.into();
        crate::log::add(&text);
        *self.status.lock().unwrap() = text;
    }
}

#[derive(Default)]
pub struct Latest { pub ring: Mutex<Option<frames::Ring>> }

struct Grab { max_height: u32, fps: u32, latest: Arc<Latest>, device: ID3D11Device, context: ID3D11DeviceContext }

impl GraphicsCaptureApiHandler for Grab {
    type Flags = (Arc<Latest>, u32, u32);
    type Error = Box<dyn std::error::Error + Send + Sync>;
    fn new(ctx: Context<Self::Flags>) -> Result<Self, Self::Error> {
        let lock: ID3D11Multithread = windows::core::Interface::cast(&ctx.device)?;
        unsafe { let _ = lock.SetMultithreadProtected(true); }
        let (latest, max_height, fps) = ctx.flags;
        Ok(Grab { max_height, fps, latest, device: ctx.device, context: ctx.device_context })
    }
    fn on_frame_arrived(&mut self, frame: &mut Frame, _: InternalCaptureControl) -> Result<(), Self::Error> {
        let time = frame.timestamp()?.Duration;
        let mut slot = self.latest.ring.lock().unwrap();
        if slot.is_none() { *slot = Some(frames::Ring::new(&self.device, frame.as_raw_texture(), self.max_height, self.fps)?); }
        if let Some(ring) = slot.as_mut() { ring.push(&self.context, frame.as_raw_texture(), time)?; }
        Ok(())
    }
}

fn record(c: &Control) -> Res<()> {
    encoder::startup()?;
    let list = encoder::list()?;
    let (_, activate, codec) = list.get(c.settings.encoder).or(list.first()).ok_or("no hardware encoder")?;
    let latest = Arc::new(Latest::default());
    let border = if GraphicsCaptureApi::is_border_settings_supported()? { wc::DrawBorderSettings::WithoutBorder }
        else { wc::DrawBorderSettings::Default };
    let interval = if GraphicsCaptureApi::is_minimum_update_interval_supported()? {
        wc::MinimumUpdateIntervalSettings::Custom(Duration::from_nanos(400_000_000 / c.settings.fps as u64)) }
        else { wc::MinimumUpdateIntervalSettings::Default };
    let capture = Grab::start_free_threaded(wc::Settings::new(Monitor::primary()?,
        wc::CursorCaptureSettings::Default, border, wc::SecondaryWindowSettings::Default, interval,
        wc::DirtyRegionSettings::Default, wc::ColorFormat::Bgra8,
        (latest.clone(), if c.settings.height == 0 { u32::MAX } else { c.settings.height }, c.settings.fps)))?;
    let (tx, packets) = mpsc::channel();
    let (stop, mic, game) = (c.stop.clone(), c.settings.mic, c.settings.game.clone());
    let mic_id = c.settings.mic_id.clone();
    let sound = std::thread::spawn(move || audio::run(tx, stop, mic, game, mic_id));
    let result = encoder::run(activate, *codec, &latest, packets, c);
    c.stop.store(true, Ordering::Relaxed);
    let _ = capture.stop();
    let audio_result = sound.join().map_err(|_| "audio thread crashed")?;
    result.and(audio_result)
}

pub fn start(c: Control) -> JoinHandle<()> {
    std::thread::spawn(move || {
        c.say("Starting...");
        if let Err(e) = record(&c) { c.say(format!("Stopped: {e}")); }
    })
}
