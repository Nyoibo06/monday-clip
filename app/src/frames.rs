// Short queue of pictures, already scaled to NV12 so each one is small.
use crate::{encoder::Converter, Res};
use std::collections::VecDeque;
use windows::Win32::Graphics::Direct3D11::*;

pub struct Ring {
    pub device: ID3D11Device,
    pub width: u32,
    pub height: u32,
    conv: Converter,
    staging: ID3D11Texture2D, // one full-size copy of the screen
    pool: Vec<ID3D11Texture2D>,
    next: usize,
    queue: VecDeque<(i64, usize, u64)>, // capture time, texture, picture number
    keep: usize,
    min_gap: i64,
    count: u64,
    last_used: u64,
}

// The device has its multithread lock on, and the ring is only used behind a Mutex.
unsafe impl Send for Ring {}

impl Ring {
    pub fn new(device: &ID3D11Device, source: &ID3D11Texture2D, max_height: u32, fps: u32) -> Res<Self> {
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        unsafe { source.GetDesc(&mut desc) };
        desc.BindFlags = (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32;
        desc.MiscFlags = 0;
        let mut staging = None;
        unsafe { device.CreateTexture2D(&desc, None, Some(&mut staging))? };
        let staging = staging.ok_or("no texture")?;
        let conv = Converter::new(device, &staging, max_height)?;
        let keep = if fps > 60 { 22 } else { 14 }; // room for the 100 ms delay
        let pool = (0..keep + 1).map(|_| conv.nv12()).collect::<Res<Vec<_>>>()?;
        Ok(Ring { device: device.clone(), width: conv.width, height: conv.height, conv, staging, pool,
            next: 0, queue: VecDeque::new(), keep, min_gap: 4_000_000 / fps as i64,
            count: 0, last_used: u64::MAX })
    }

    pub fn push(&mut self, context: &ID3D11DeviceContext, source: &ID3D11Texture2D, time: i64) -> Res<()> {
        // high refresh screens: two pictures per video frame are plenty
        if self.queue.back().is_some_and(|b| time - b.0 < self.min_gap) { return Ok(()); }
        unsafe { context.CopyResource(&self.staging, source) };
        self.conv.blt(&self.staging, &self.pool[self.next])?;
        unsafe { context.Flush() };
        self.queue.push_back((time, self.next, self.count));
        self.count += 1;
        self.next = (self.next + 1) % self.pool.len();
        while self.queue.len() > self.keep { self.queue.pop_front(); }
        Ok(())
    }

    // A private copy of the picture closest to `target`, safe for the encoder to hold.
    pub fn pick(&mut self, target: i64, step: i64) -> Res<(ID3D11Texture2D, bool)> {
        while self.queue.len() > 1 && (self.queue[1].0 - target).abs() <= (self.queue[0].0 - target).abs() {
            self.queue.pop_front();
        }
        // about to repeat? use the next picture if it is only slightly ahead
        if self.queue.front().is_some_and(|f| f.2 == self.last_used)
            && self.queue.len() > 1 && self.queue[1].0 <= target + step * 3 / 4 {
            self.queue.pop_front();
        }
        let &(_, index, number) = self.queue.front().ok_or("no pictures")?;
        let repeat = number == self.last_used;
        self.last_used = number;
        let copy = self.conv.nv12()?;
        unsafe {
            let context = self.device.GetImmediateContext()?;
            context.CopyResource(&copy, &self.pool[index]);
            context.Flush();
        }
        Ok((copy, repeat))
    }
}
