// Rolling buffer of encoded video on disk, so RAM stays small.
use crate::{sound::Track, Control, Res};
use std::{collections::VecDeque, fs, io::{BufWriter, Write}, path::PathBuf, sync::Arc};
use windows::core::HSTRING;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

struct Item { video: bool, key: bool, time: i64, len: usize }

pub struct Chunk { path: PathBuf, items: Vec<Item> }

// The file goes away once neither the buffer nor a running save needs it.
impl Drop for Chunk {
    fn drop(&mut self) { let _ = fs::remove_file(&self.path); }
}

pub struct Buffer { chunks: VecDeque<Arc<Chunk>>, open: Chunk, file: BufWriter<fs::File>, id: u64, keep: i64, dir: PathBuf }

fn create(dir: &PathBuf, id: u64) -> Res<(Chunk, BufWriter<fs::File>)> {
    let path = dir.join(format!("{id}.bin"));
    let file = BufWriter::with_capacity(256 * 1024, fs::File::create(&path)?);
    Ok((Chunk { path, items: Vec::new() }, file))
}

impl Buffer {
    pub fn new(secs: u32) -> Res<Self> {
        let dir = std::env::temp_dir().join("clipper_app").join(crate::audio::now().to_string());
        fs::create_dir_all(&dir)?;
        let (open, file) = create(&dir, 0)?;
        Ok(Buffer { chunks: VecDeque::new(), open, file, id: 0, keep: secs as i64 * 10_000_000, dir })
    }

    fn rotate(&mut self) -> Res<()> {
        self.file.flush()?; // the saver reads this file from disk
        self.id += 1;
        let (next, file) = create(&self.dir, self.id)?;
        self.file = file;
        self.chunks.push_back(Arc::new(std::mem::replace(&mut self.open, next)));
        Ok(())
    }

    pub fn push(&mut self, video: bool, time: i64, key: bool, data: &[u8]) -> Res<()> {
        if video && key && !self.open.items.is_empty() {
            self.rotate()?;
            // drop chunks that are completely older than the clip length
            while self.chunks.len() > 1 && self.chunks[1].items.iter().all(|i| i.time < time - self.keep) {
                self.chunks.pop_front();
            }
        }
        self.file.write_all(data)?;
        self.open.items.push(Item { video, key, time, len: data.len() });
        Ok(())
    }

    pub fn snapshot(&mut self) -> Res<Vec<Arc<Chunk>>> {
        self.rotate()?;
        Ok(self.chunks.iter().cloned().collect())
    }
}

struct Job(Vec<Arc<Chunk>>, IMFMediaType);
unsafe impl Send for Job {}

pub fn save(chunks: Vec<Arc<Chunk>>, format: IMFMediaType, step: i64, c: &Control) {
    let job = Job(chunks, format);
    let c = c.clone();
    std::thread::spawn(move || {
        let job = job;
        let before = c.status.lock().unwrap().clone();
        c.say("Saving clip...");
        crate::toast::show("Saving clip...");
        crate::chime::play();
        match write(&job, step, &c) {
            Ok(()) => { crate::toast::show("Clip saved"); }
            Err(e) => { crate::log::add(&format!("save error: {e}")); crate::toast::show("Clip failed"); }
        }
        c.say(before);
    });
}

fn write(job: &Job, step: i64, c: &Control) -> Res<()> {
    let videos = || job.0.iter().flat_map(|k| k.items.iter()).filter(|i| i.video);
    let last = videos().map(|i| i.time).max().ok_or("nothing recorded yet")?;
    let from = last - c.settings.clip_secs as i64 * 10_000_000;
    // a clip has to start on a keyframe
    let t0 = videos().find(|i| i.key && i.time >= from).or_else(|| videos().find(|i| i.key))
        .ok_or("nothing recorded yet")?.time;
    let end = last + step - t0;
    fs::create_dir_all(&c.settings.folder)?;
    let out = crate::share::clip_path(&PathBuf::from(&c.settings.folder));
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let mut attrs = None;
        MFCreateAttributes(&mut attrs, 1)?;
        let attrs = attrs.ok_or("no attributes")?;
        attrs.SetUINT32(&MF_SINK_WRITER_DISABLE_THROTTLING, 1)?;
        let writer = MFCreateSinkWriterFromURL(&HSTRING::from(out.as_os_str()), None, &attrs)?;
        let video = writer.AddStream(&job.1)?;
        writer.SetInputMediaType(video, &job.1, None)?;
        let mut sound = Track::add(&writer)?;
        writer.BeginWriting()?;
        for chunk in &job.0 {
            let data = fs::read(&chunk.path)?;
            let mut at = 0;
            for item in &chunk.items {
                let bytes = &data[at..at + item.len];
                at += item.len;
                let time = item.time - t0;
                if !item.video {
                    sound.push(&writer, time, bytes, end)?;
                } else if time >= 0 {
                    let buffer = MFCreateMemoryBuffer(bytes.len() as u32)?;
                    let mut ptr = std::ptr::null_mut();
                    buffer.Lock(&mut ptr, None, None)?;
                    std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len());
                    buffer.Unlock()?;
                    buffer.SetCurrentLength(bytes.len() as u32)?;
                    let sample = MFCreateSample()?;
                    sample.AddBuffer(&buffer)?;
                    sample.SetSampleTime(time)?;
                    sample.SetSampleDuration(step)?;
                    if item.key { sample.SetUINT32(&MFSampleExtension_CleanPoint, 1)?; }
                    writer.WriteSample(video, &sample)?;
                }
            }
        }
        sound.finish(&writer, end)?;
        writer.Finalize()?;
    }
    Ok(())
}
