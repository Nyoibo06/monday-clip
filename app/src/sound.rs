// Puts audio packets at the right time in the MP4 and encodes them to AAC.
use crate::audio::{BLOCK, RATE};
use crate::Res;
use windows::Win32::Media::MediaFoundation::*;

pub struct Track {
    stream: u32,
    frames: u64, // audio frames written so far
    pub packets: u32,
    pub silence: u64,
}

fn audio_type(subtype: &windows::core::GUID, bytes_per_second: u32) -> Res<IMFMediaType> {
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        t.SetGUID(&MF_MT_SUBTYPE, subtype)?;
        t.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
        t.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, RATE)?;
        t.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2)?;
        t.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, bytes_per_second)?;
        Ok(t)
    }
}

// 100 ns units <-> audio frames
fn frames_at(time: i64) -> i64 {
    (time as i128 * RATE as i128 / 10_000_000) as i64
}

fn time_at(frames: u64) -> i64 {
    (frames as i128 * 10_000_000 / RATE as i128) as i64
}

impl Track {
    // Must be called before BeginWriting.
    pub fn add(writer: &IMFSinkWriter) -> Res<Self> {
        unsafe {
            let stream = writer.AddStream(&audio_type(&MFAudioFormat_AAC, 24_000)?)?; // 192 kbps
            let pcm = audio_type(&MFAudioFormat_PCM, RATE * BLOCK as u32)?;
            pcm.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, BLOCK as u32)?;
            writer.SetInputMediaType(stream, &pcm, None)?;
            Ok(Track { stream, frames: 0, packets: 0, silence: 0 })
        }
    }

    fn write(&mut self, writer: &IMFSinkWriter, pcm: &[u8]) -> Res<()> {
        if pcm.is_empty() {
            return Ok(());
        }
        let count = (pcm.len() / BLOCK) as u64;
        unsafe {
            let buffer = MFCreateMemoryBuffer(pcm.len() as u32)?;
            let mut data = std::ptr::null_mut();
            buffer.Lock(&mut data, None, None)?;
            std::ptr::copy_nonoverlapping(pcm.as_ptr(), data, pcm.len());
            buffer.Unlock()?;
            buffer.SetCurrentLength(pcm.len() as u32)?;
            let sample = MFCreateSample()?;
            sample.AddBuffer(&buffer)?;
            sample.SetSampleTime(time_at(self.frames))?;
            sample.SetSampleDuration(time_at(self.frames + count) - time_at(self.frames))?;
            writer.WriteSample(self.stream, &sample)?;
        }
        self.frames += count;
        Ok(())
    }

    fn fill_to(&mut self, writer: &IMFSinkWriter, target: u64) -> Res<()> {
        while self.frames < target {
            let count = (target - self.frames).min(480); // 10 ms pieces
            self.write(writer, &vec![0; count as usize * BLOCK])?;
            self.silence += count;
        }
        Ok(())
    }

    // `time` is measured from the first video frame.
    pub fn push(&mut self, writer: &IMFSinkWriter, time: i64, pcm: &[u8], end: i64) -> Res<()> {
        self.packets += 1;
        let at = frames_at(time);
        let count = (pcm.len() / BLOCK) as i64;
        // Windows sends nothing while the PC is quiet: fill real gaps with silence.
        if at - self.frames as i64 > RATE as i64 / 50 {
            self.fill_to(writer, at.min(frames_at(end)) as u64)?;
        }
        let skip = (-at).clamp(0, count); // sound from before the video started
        let room = (frames_at(end) - self.frames as i64).clamp(0, count - skip);
        self.write(writer, &pcm[skip as usize * BLOCK..(skip + room) as usize * BLOCK])
    }

    pub fn finish(&mut self, writer: &IMFSinkWriter, end: i64) -> Res<()> {
        self.fill_to(writer, frames_at(end) as u64)
    }
}
