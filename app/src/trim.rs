// Cuts a clip without re-encoding. The start moves back to the nearest keyframe.
use crate::Res;
use std::path::{Path, PathBuf};
use windows::core::{GUID, HSTRING};
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

pub fn trim(path: &Path, from: f32, to: f32) -> Res<PathBuf> {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let mut out = path.with_file_name(format!("{stem} (trim).mp4"));
    let mut n = 2;
    while out.exists() { out = path.with_file_name(format!("{stem} (trim {n}).mp4")); n += 1; }
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        MFStartup(MF_VERSION, MFSTARTUP_FULL)?;
        let reader = MFCreateSourceReaderFromURL(&HSTRING::from(path.as_os_str()), None)?;
        let writer = MFCreateSinkWriterFromURL(&HSTRING::from(out.as_os_str()), None, None)?;
        let mut streams = Vec::new();
        while let Ok(kind) = reader.GetNativeMediaType(streams.len() as u32, 0) {
            let id = writer.AddStream(&kind)?;
            writer.SetInputMediaType(id, &kind, None)?; // same format = straight copy
            streams.push((id, false)); // (output stream, finished)
        }
        writer.BeginWriting()?;
        reader.SetCurrentPosition(&GUID::zeroed(), &PROPVARIANT::from((from as f64 * 1e7) as i64))?;
        let end = (to as f64 * 1e7) as i64;
        let mut base = None;
        while streams.iter().any(|s| !s.1) {
            let (mut stream, mut flags, mut time, mut sample) = (0u32, 0u32, 0i64, None);
            reader.ReadSample(MF_SOURCE_READER_ANY_STREAM.0 as u32, 0, Some(&mut stream), Some(&mut flags),
                Some(&mut time), Some(&mut sample))?;
            let Some(slot) = streams.get_mut(stream as usize) else { break };
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 || time >= end { slot.1 = true; }
            if let (false, Some(sample)) = (slot.1, sample) {
                let base = *base.get_or_insert(time);
                if time >= base {
                    sample.SetSampleTime(time - base)?;
                    writer.WriteSample(slot.0, &sample)?;
                }
            }
        }
        writer.Finalize()?;
    }
    Ok(out)
}

// clip length in seconds
pub fn length(path: &Path) -> Res<f32> {
    use windows::Storage::StorageFile;
    let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path.as_os_str()))?.join()?;
    Ok(file.Properties()?.GetVideoPropertiesAsync()?.join()?.Duration()?.Duration as f32 / 1e7)
}
