// Game audio (WASAPI loopback). Each packet carries the same clock the video uses.
use crate::Res;
use windows::core::HSTRING;
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Duration;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};

pub const RATE: u32 = 48_000;
pub const BLOCK: usize = 4; // 16-bit stereo

pub struct Packet {
    pub time: i64, // 100 ns units
    pub pcm: Vec<u8>,
}

// "Now" on the audio clock, in 100 ns units.
pub fn now() -> i64 {
    let (mut count, mut freq) = (0i64, 0i64);
    unsafe {
        let _ = QueryPerformanceCounter(&mut count);
        let _ = QueryPerformanceFrequency(&mut freq);
    }
    (count as i128 * 10_000_000 / freq.max(1) as i128) as i64
}

// speakers = true records what you hear, false records the default microphone.
fn open(speakers: bool, game: Option<u32>, mic_id: &str) -> Res<(IAudioClient, IAudioCaptureClient)> {
    unsafe {
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let device = if !speakers && !mic_id.is_empty() {
            devices.GetDevice(&HSTRING::from(mic_id))?
        } else {
            devices.GetDefaultAudioEndpoint(if speakers { eRender } else { eCapture }, eConsole)?
        };
        let client: IAudioClient = match game {
            Some(pid) => crate::gameaudio::activate(pid)?,
            None => device.Activate(CLSCTX_ALL, None)?,
        };
        let format = WAVEFORMATEX { wFormatTag: 1, nChannels: 2, nSamplesPerSec: RATE,
            nAvgBytesPerSec: RATE * BLOCK as u32, nBlockAlign: BLOCK as u16, wBitsPerSample: 16, cbSize: 0 };
        let mut flags = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        if speakers { flags |= AUDCLNT_STREAMFLAGS_LOOPBACK; }
        client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 10_000_000, 0, &format, None)?;
        let capture: IAudioCaptureClient = client.GetService()?;
        client.Start()?;
        Ok((client, capture))
    }
}

struct Source { _client: IAudioClient, capture: IAudioCaptureClient, gain: f32, next: i64 }

fn frame_at(time: i64) -> i64 { (time as i128 * RATE as i128 / 10_000_000) as i64 }

// Adds everything a device has captured into the mix, at the right time.
fn read(src: &mut Source, mix: &mut VecDeque<i32>, base: i64) -> Res<()> {
    unsafe {
        while src.capture.GetNextPacketSize()? > 0 {
            let (mut data, mut frames, mut flags, mut time) = (std::ptr::null_mut(), 0u32, 0u32, 0u64);
            src.capture.GetBuffer(&mut data, &mut frames, &mut flags, None, Some(&mut time))?;
            // some process captures report no clock, so fall back to "now"
            let mut time = time as i64;
            if (now() - time).abs() > 10_000_000 { time = now() - frames as i64 * 10_000_000 / RATE as i64; }
            let mut at = frame_at(time);
            if (at - src.next).abs() < RATE as i64 / 50 { at = src.next; } // ignore tiny clock jitter
            src.next = at + frames as i64;
            if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 == 0 {
                let bytes = std::slice::from_raw_parts(data, frames as usize * BLOCK);
                for (i, b) in bytes.chunks_exact(2).enumerate() {
                    let index = (at - base) * 2 + i as i64;
                    if index < 0 { continue; }
                    let index = index as usize;
                    if index >= mix.len() { mix.resize(index + 1, 0); }
                    mix[index] += (i16::from_le_bytes([b[0], b[1]]) as f32 * src.gain) as i32;
                }
            }
            src.capture.ReleaseBuffer(frames)?;
        }
    }
    Ok(())
}

// Sends one continuous stream in 10 ms blocks: game sound plus mic (mic_volume 0 = off).
// Sends one continuous stream in 10 ms blocks. game = "" means all PC sound.
pub fn run(tx: mpsc::Sender<Packet>, stop: Arc<AtomicBool>, mic_volume: u32, game: String, mic_id: String) -> Res<()> {
    unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
    let source = |(client, capture), gain| Source { _client: client, capture, gain, next: 0 };
    let mut sound = if game.is_empty() { Some(source(open(true, None, "")?, 1.0)) } else { None };
    let mut mic = None;
    if mic_volume > 0 {
        match open(false, None, &mic_id) {
            Ok(m) => mic = Some(source(m, mic_volume as f32 / 100.0)),
            Err(_) => crate::toast::show("Mic not available"),
        }
    }
    let (mut pid, mut checked, mut warned) = (None, None::<std::time::Instant>, false);
    let mut mix = VecDeque::new();
    let mut base = frame_at(now());
    const PIECE: usize = 480;
    while !stop.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(20));
        // follow the game: it may start later or restart
        if !game.is_empty() && checked.is_none_or(|t| t.elapsed().as_secs() >= 2) {
            checked = Some(std::time::Instant::now());
            let found = if game.eq_ignore_ascii_case("explorer.exe") { None } else { crate::apps::find(&game) };
            if found != pid || (found.is_some() && sound.is_none()) {
                pid = found;
                sound = found.and_then(|p| open(true, Some(p), "").ok()).map(|c| source(c, 1.0));
                // never fall back to all PC sound, that would record Discord
                if sound.is_none() && !warned {
                    warned = true;
                    crate::toast::show("No game sound yet");
                }
            }
        }
        if let Some(s) = sound.as_mut() {
            if read(s, &mut mix, base).is_err() { sound = None; }
        }
        if let Some(m) = mic.as_mut() {
            if read(m, &mut mix, base).is_err() { mic = None; }
        }
        // wait 80 ms so both devices have delivered this moment
        while base + PIECE as i64 <= frame_at(now() - 800_000) {
            if mix.len() < PIECE * 2 { mix.resize(PIECE * 2, 0); }
            let pcm = mix.drain(..PIECE * 2)
                .flat_map(|v: i32| (v.clamp(-32768, 32767) as i16).to_le_bytes()).collect();
            let _ = tx.send(Packet { time: (base as i128 * 10_000_000 / RATE as i128) as i64, pcm });
            base += PIECE as i64;
        }
    }
    Ok(())
}

// (device id, name) of every active microphone.
pub fn mics() -> Vec<(String, String)> {
    let list = || -> Res<Vec<(String, String)>> {
        unsafe {
            let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let all = devices.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE)?;
            let mut out = Vec::new();
            for i in 0..all.GetCount()? {
                let device = all.Item(i)?;
                let raw = device.GetId()?;
                let id = raw.to_string()?;
                CoTaskMemFree(Some(raw.0 as _));
                let name = device.OpenPropertyStore(STGM_READ)?.GetValue(&PKEY_Device_FriendlyName)?;
                out.push((id, name.to_string()));
            }
            Ok(out)
        }
    };
    // own thread, so COM setup doesn't clash with the window's
    std::thread::scope(|s| s.spawn(|| {
        unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
        list().unwrap_or_default()
    }).join().unwrap_or_default())
}
