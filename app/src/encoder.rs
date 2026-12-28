// Talks to the GPU's H.264 encoder directly through Media Foundation.
use crate::audio::{self, Packet};
use crate::buffer::{self, Buffer};
use crate::Control;
use crate::{Latest, Res};
use std::sync::mpsc::{self, Receiver};
use std::mem::ManuallyDrop;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use windows::core::{GUID, Interface, PWSTR};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::System::Threading::AvSetMmThreadCharacteristicsW;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, COINIT_MULTITHREADED};

pub fn startup() -> Res<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        MFStartup(MF_VERSION, MFSTARTUP_FULL)?;
    }
    Ok(())
}

// Every hardware H.264 encoder on this PC, with its name.
pub fn list() -> Res<Vec<(String, IMFActivate, GUID)>> {
    let mut found = Vec::new();
    for (codec, short) in [(MFVideoFormat_H264, "H.264"), (MFVideoFormat_HEVC, "HEVC")] {
    let output = MFT_REGISTER_TYPE_INFO { guidMajorType: MFMediaType_Video, guidSubtype: codec };
    unsafe {
        let mut array: *mut Option<IMFActivate> = std::ptr::null_mut();
        let mut count = 0u32;
        MFTEnumEx(MFT_CATEGORY_VIDEO_ENCODER, MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SORTANDFILTER,
            None, Some(&output), &mut array, &mut count)?;
        for i in 0..count as usize {
            let Some(act) = std::ptr::read(array.add(i)) else { continue };
            let mut name = PWSTR::null();
            let mut len = 0;
            let label = if act.GetAllocatedString(&MFT_FRIENDLY_NAME_Attribute, &mut name, &mut len).is_ok() {
                let s = name.to_string().unwrap_or_default();
                CoTaskMemFree(Some(name.0 as _));
                s
            } else {
                "Unknown encoder".into()
            };
            found.push((format!("{short}: {label}"), act, codec));
        }
        CoTaskMemFree(Some(array as _));
    }
    }
    Ok(found)
}

fn pair(a: u32, b: u32) -> u64 {
    ((a as u64) << 32) | b as u64
}

fn video_type(subtype: &windows::core::GUID, w: u32, h: u32, fps: u32) -> Res<IMFMediaType> {
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        t.SetGUID(&MF_MT_SUBTYPE, subtype)?;
        t.SetUINT64(&MF_MT_FRAME_SIZE, pair(w, h))?;
        t.SetUINT64(&MF_MT_FRAME_RATE, pair(fps, 1))?;
        t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        Ok(t)
    }
}

// Scales and converts BGRA to NV12 on the GPU.
pub struct Converter {
    device: ID3D11Device,
    video: ID3D11VideoDevice,
    context: ID3D11VideoContext,
    list: ID3D11VideoProcessorEnumerator,
    processor: ID3D11VideoProcessor,
    pub width: u32,
    pub height: u32,
}

impl Converter {
    pub fn new(device: &ID3D11Device, source: &ID3D11Texture2D, max_height: u32) -> Res<Self> {
        unsafe {
            let mut src = D3D11_TEXTURE2D_DESC::default();
            source.GetDesc(&mut src);
            let height = src.Height.min(max_height) & !1;
            let width = (height * src.Width / src.Height) & !1;
            let video: ID3D11VideoDevice = device.cast()?;
            let context: ID3D11VideoContext = device.GetImmediateContext()?.cast()?;
            let desc = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
                InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
                InputWidth: src.Width,
                InputHeight: src.Height,
                OutputWidth: width,
                OutputHeight: height,
                Usage: D3D11_VIDEO_USAGE_OPTIMAL_QUALITY,
                ..Default::default()
            };
            let list = video.CreateVideoProcessorEnumerator(&desc)?;
            let processor = video.CreateVideoProcessor(&list, 0)?;
            context.VideoProcessorSetStreamAutoProcessingMode(&processor, 0, false);
            // Output: BT.709, limited range (normal video colors).
            context.VideoProcessorSetOutputColorSpace(&processor,
                &D3D11_VIDEO_PROCESSOR_COLOR_SPACE { _bitfield: (1 << 2) | (1 << 4) });
            Ok(Converter { device: device.clone(), video, context, list, processor, width, height })
        }
    }

    pub fn nv12(&self) -> Res<ID3D11Texture2D> {
        let desc = D3D11_TEXTURE2D_DESC { Width: self.width, Height: self.height, MipLevels: 1, ArraySize: 1,
            Format: DXGI_FORMAT_NV12, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT, BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32, CPUAccessFlags: 0, MiscFlags: 0 };
        let mut texture = None;
        unsafe { self.device.CreateTexture2D(&desc, None, Some(&mut texture))? };
        Ok(texture.ok_or("no NV12 texture")?)
    }

    // Scales `source` into `target` on the GPU.
    pub fn blt(&self, source: &ID3D11Texture2D, target: &ID3D11Texture2D) -> Res<()> {
        unsafe {
            let in_desc = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
                ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D, ..Default::default() };
            let mut input = None;
            self.video.CreateVideoProcessorInputView(source, &self.list, &in_desc, Some(&mut input))?;
            let out_desc = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
                ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D, ..Default::default() };
            let mut view = None;
            self.video.CreateVideoProcessorOutputView(target, &self.list, &out_desc, Some(&mut view))?;
            let mut stream = D3D11_VIDEO_PROCESSOR_STREAM { Enable: true.into(),
                pInputSurface: ManuallyDrop::new(input), ..Default::default() };
            let done = self.context.VideoProcessorBlt(&self.processor, view.as_ref().ok_or("no view")?, 0,
                std::slice::from_ref(&stream));
            ManuallyDrop::drop(&mut stream.pInputSurface);
            done?;
        }
        Ok(())
    }
}

fn grab(latest: Arc<Latest>, out: mpsc::SyncSender<(u64, ID3D11Texture2D)>,
    stop: Arc<AtomicBool>, start: i64, step: i64) -> Res<()> {
    // ask Windows to schedule this thread like a capture thread, so ticks stay on time
    let mut task = 0;
    let _ = unsafe { AvSetMmThreadCharacteristicsW(windows::core::w!("Capture"), &mut task) };
    for tick in 0u64.. {
        if stop.load(Ordering::Relaxed) { break; }
        let target = start + tick as i64 * step;
        let due = target + 1_000_000; // 100 ms of room for late frames
        let now = audio::now();
        if due > now { std::thread::sleep(Duration::from_nanos((due - now) as u64 * 100)); }
        let (texture, _) = latest.ring.lock().unwrap().as_mut().ok_or("no pictures")?.pick(target, step)?;
        match out.try_send((tick, texture)) {
            Ok(()) => {}
            Err(mpsc::TrySendError::Full(_)) => {}
            Err(mpsc::TrySendError::Disconnected(_)) => break,
        }
    }
    Ok(())
}

pub fn run(activate: &IMFActivate, codec: GUID, latest: &Arc<Latest>, packets: Receiver<Packet>, c: &Control) -> Res<()> {
    let wait = Instant::now();
    let (device, w, h) = loop {
        if let Some(ring) = latest.ring.lock().unwrap().as_ref() {
            break (ring.device.clone(), ring.width, ring.height);
        }
        if wait.elapsed() > Duration::from_secs(10) { return Err("screen capture gave no picture".into()); }
        std::thread::sleep(Duration::from_millis(10));
    };
    let set = &c.settings;
    unsafe {
        let dxgi: IDXGIDevice = device.cast()?;
        let _ = dxgi.SetGPUThreadPriority(7);
    }
    unsafe {
        let mft: IMFTransform = activate.ActivateObject()?;
        let attributes = mft.GetAttributes()?;
        attributes.SetUINT32(&MF_TRANSFORM_ASYNC_UNLOCK, 1)?;
        let _ = attributes.SetUINT32(&MF_LOW_LATENCY, 1);
        let (mut token, mut manager) = (0, None);
        MFCreateDXGIDeviceManager(&mut token, &mut manager)?;
        let manager = manager.ok_or("no device manager")?;
        manager.ResetDevice(&device, token)?;
        mft.ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, manager.as_raw() as usize)?;
        let out_type = video_type(&codec, w, h, set.fps)?;
        out_type.SetUINT32(&MF_MT_AVG_BITRATE, set.mbps * 1_000_000)?;
        if codec == MFVideoFormat_H264 {
            out_type.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_High.0 as u32)?;
        }
        out_type.SetUINT32(&MF_MT_MAX_KEYFRAME_SPACING, set.fps * 2)?;
        for (tag, value) in [(&MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0),
            (&MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709.0), (&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0),
            (&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0)] {
            out_type.SetUINT32(tag, value as u32)?;
        }
        // variable bitrate: fast action may use up to 1.5x, calm scenes use less
        if let Ok(codec) = mft.cast::<ICodecAPI>() {
            let rate = set.mbps * 1_000_000;
            for (key, value) in [(&CODECAPI_AVEncCommonRateControlMode, eAVEncCommonRateControlMode_PeakConstrainedVBR.0 as u32),
                (&CODECAPI_AVEncCommonMeanBitRate, rate), (&CODECAPI_AVEncCommonMaxBitRate, rate + rate / 2),
                (&CODECAPI_AVEncCommonQualityVsSpeed, 66)] {
                let _ = codec.SetValue(key, &VARIANT::from(value));
            }
        }
        mft.SetOutputType(0, &out_type, 0)?;
        if let Ok(codec) = mft.cast::<ICodecAPI>() {
            let _ = codec.SetValue(&CODECAPI_AVEncMPVGOPSize, &VARIANT::from(set.fps * 2));
        }
        mft.SetInputType(0, &video_type(&MFVideoFormat_NV12, w, h, set.fps)?, 0)?;
        let events: IMFMediaEventGenerator = mft.cast()?;
        mft.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
        mft.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;

        let step = 10_000_000i64 / set.fps as i64;
        let start = audio::now();
        let (to_encoder, frames) = mpsc::sync_channel(if set.fps > 60 { 16 } else { 10 });
        let grabber = std::thread::spawn({
            let (latest, stop) = (latest.clone(), c.stop.clone());
            move || grab(latest, to_encoder, stop, start, step)
        });
        let mut buf = Buffer::new(set.clip_secs)?;
        let sound = if set.game.is_empty() { "all PC sound" } else { "game sound only" };
        let started = std::time::UNIX_EPOCH.elapsed().map_or(0, |d| d.as_secs());
        c.say(format!("Recording\n{sound}{}\n{started}", if set.mic > 0 { " + mic" } else { "" }));
        loop {
            let event = events.GetEvent(MF_EVENT_FLAG_NONE)?;
            event.GetStatus()?.ok()?;
            let kind = event.GetType()? as i32;
            if kind == METransformNeedInput.0 {
                let Ok((tick, texture)) = frames.recv() else { break };
                let surface = MFCreateDXGISurfaceBuffer(&ID3D11Texture2D::IID, &texture, 0, false)?;
                let sample = MFCreateSample()?;
                sample.AddBuffer(&surface)?;
                sample.SetSampleTime(tick as i64 * step)?;
                sample.SetSampleDuration(step)?;
                mft.ProcessInput(0, &sample, 0)?;
            } else if kind == METransformHaveOutput.0 {
                let mut out = [MFT_OUTPUT_DATA_BUFFER::default()];
                let mut status = 0;
                let got = mft.ProcessOutput(0, &mut out, &mut status);
                let sample = ManuallyDrop::take(&mut out[0].pSample);
                drop(ManuallyDrop::take(&mut out[0].pEvents));
                match got {
                    Err(e) if e.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
                        mft.SetOutputType(0, &mft.GetOutputAvailableType(0, 0)?, 0)?;
                        continue;
                    }
                    other => other?,
                }
                let Some(sample) = sample else { continue };
                let data = sample.ConvertToContiguousBuffer()?;
                let (mut ptr, mut len) = (std::ptr::null_mut(), 0u32);
                data.Lock(&mut ptr, None, Some(&mut len))?;
                let key = sample.GetUINT32(&MFSampleExtension_CleanPoint).unwrap_or(0) == 1;
                let stored = buf.push(true, sample.GetSampleTime()?, key, std::slice::from_raw_parts(ptr, len as usize));
                data.Unlock()?;
                stored?;
                for p in packets.try_iter() {
                    buf.push(false, p.time - start, false, &p.pcm)?;
                }
                if c.save.swap(false, Ordering::Relaxed) {
                    buffer::save(buf.snapshot()?, mft.GetOutputCurrentType(0)?, step, c);
                }
            }
        }
        drop(frames);
        let _ = activate.ShutdownObject();
        grabber.join().map_err(|_| "grabber crashed")??;
    }
    Ok(())
}
