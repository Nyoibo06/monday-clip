// The "clipped" sound. It lives inside the exe.
use windows::core::PCWSTR;
use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};

static SOUND: &[u8] = include_bytes!("../chime.wav");

pub fn play() {
    unsafe {
        let _ = PlaySoundW(PCWSTR(SOUND.as_ptr() as *const u16), None, SND_MEMORY | SND_ASYNC | SND_NODEFAULT);
    }
}
