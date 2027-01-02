//! Desktop GL uses the same private EGL/WGL context setup as shader scenes.
//! X11 and GDI composite CPU pixels, so only a changed view is transferred.
//! SAFETY: entry points use the desktop GL ABI. All calls are on the owning
//! thread with the context bound. The framebuffer and transfer lengths agree.
use super::*;
use crate::{
    scene::ImageData,
    widgets::scene3d::native::{Frame, Pass},
};
use std::{
    collections::HashMap,
    sync::{Arc, Weak},
};
const BUFFER: u32 = 0x8892;
const RENDERBUFFER: u32 = 0x8d41;
struct Device {
    host: Host,
    depth: u32,
    shader: u32,
    location: i32,
    buffers: HashMap<usize, (Weak<()>, u32)>,
}
// On systems without a usable driver, remember that result instead of
// creating another pbuffer (or hidden WGL window) for every pointer move.
thread_local! {static GPU:RefCell<Option<Device>>=RefCell::new(Device::new());}
#[cfg(test)]
pub(crate) fn available() -> bool {
    Host::new().is_some()
}
pub(crate) fn render(frame: &Frame<'_>) -> Option<ImageData> {
    let (w, h) = frame.size;
    if w > 8192 || h > 8192 {
        return None;
    }
    ImageData::byte_len(w, h)?;
    GPU.with_borrow_mut(|slot| {
        let device = slot.as_mut()?;
        if !device.host.context.bind() {
            return None;
        }
        let image = device.paint(frame);
        device.host.context.release();
        if image.is_none() {
            *slot = None;
            *slot = Device::new();
        }
        image
    })
}
impl Device {
    fn new() -> Option<Self> {
        let host = Host::new()?;
        if !host.context.bind() {
            return None;
        }
        let setup = (|| {
            let gl = &host.gl;
            let shader = gl.link(include_str!("scene3d.vert"), include_str!("scene3d.frag"))?;
            let location = gl.location(shader, c"u[0]");
            let mut depth = 0;
            unsafe {
                (gl.GenRenderbuffers)(1, &mut depth);
                (gl.BindRenderbuffer)(RENDERBUFFER, depth);
                (gl.UseProgram)(shader);
                (gl.EnableVertexAttribArray)(0);
                (gl.EnableVertexAttribArray)(1);
                (gl.BlendFuncSeparate)(0x302, 0x303, 0, 1);
                (depth != 0 && location >= 0 && (gl.GetError)() == 0)
                    .then_some((depth, shader, location))
            }
        })();
        host.context.release();
        let (depth, shader, location) = setup?;
        Some(Self {
            host,
            depth,
            shader,
            location,
            buffers: HashMap::new(),
        })
    }
    fn paint(&mut self, f: &Frame<'_>) -> Option<ImageData> {
        let (w, h) = f.size;
        let changed = self.host.sizes[6] != f.size;
        if changed {
            // Detach the old depth buffer before validating a differently
            // sized color target, including on older Windows drivers.
            unsafe {
                (self.host.gl.FramebufferRenderbuffer)(FRAMEBUFFER, 0x8d00, RENDERBUFFER, 0);
            }
        }
        self.host.target(6, f.size)?;
        let gl = &self.host.gl;
        let mut transient = Vec::new();
        let mut buffers = Vec::new();
        let allocated = std::cell::Cell::new(changed);
        let upload = |data: &[u8]| -> Option<u32> {
            let mut id = 0;
            unsafe {
                (gl.GenBuffers)(1, &mut id);
                (gl.BindBuffer)(BUFFER, id);
                (gl.BufferData)(BUFFER, data.len() as isize, data.as_ptr().cast(), 0x88e4);
                allocated.set(true);
                (id != 0).then_some(id)
            }
        };
        self.buffers.retain(|_, (key, id)| {
            if key.strong_count() > 0 {
                return true;
            }
            unsafe {
                (gl.DeleteBuffers)(1, id);
            }
            false
        });
        for batch in &f.batches {
            let geometry = || {
                let data = batch.vertices()?;
                // Six initialized floats per vertex, no padding. GL copies
                // them synchronously before the local storage is released.
                let bytes =
                    unsafe { std::slice::from_raw_parts(data.as_ptr().cast(), data.len() * 24) };
                upload(bytes)
            };
            let vertex = if let Some(key) = batch.key() {
                let id = Arc::as_ptr(key) as usize;
                if let std::collections::hash_map::Entry::Vacant(slot) = self.buffers.entry(id) {
                    slot.insert((Arc::downgrade(key), geometry()?));
                }
                self.buffers[&id].1
            } else {
                let id = geometry()?;
                transient.push(id);
                id
            };
            let flags = if batch.flags.is_empty() {
                None
            } else {
                let id = upload(&batch.flags)?;
                transient.push(id);
                Some(id)
            };
            buffers.push((vertex, flags));
        }
        let mut pixels = Vec::new();
        let bytes = ImageData::byte_len(w, h)?;
        pixels.try_reserve_exact(bytes).ok()?;
        pixels.resize(bytes, 0u8);
        unsafe {
            if changed {
                (gl.RenderbufferStorage)(RENDERBUFFER, 0x81a6, w as i32, h as i32);
                (gl.FramebufferRenderbuffer)(FRAMEBUFFER, 0x8d00, RENDERBUFFER, self.depth);
                if (gl.CheckFramebufferStatus)(FRAMEBUFFER) != 0x8cd5 {
                    return None;
                }
            }
            // Validate the whole batch before using any newly allocated buffer.
            if allocated.get() && (gl.GetError)() != 0 {
                return None;
            }
            (gl.UseProgram)(self.shader);
            (gl.DepthMask)(1);
            (gl.ColorMask)(1, 1, 1, 1);
            let c = f.background;
            let [r, g, b] = [c.r, c.g, c.b].map(|v| v as f32 / 255.);
            (gl.ClearColor)(r, g, b, 1.);
            (gl.Clear)(0x4100);
            (gl.Enable)(0xb71);
            f.draw(|j, pass| {
                let b = &f.batches[j];
                let mut u = b.uniforms;
                u[19][0] = pass.code();
                (gl.Uniform4fv)(self.location, 20, u.as_ptr().cast());
                let mask = u8::from(pass != Pass::Depth);
                (gl.ColorMask)(mask, mask, mask, mask);
                (gl.DepthMask)(u8::from(matches!(pass, Pass::Surface | Pass::Depth)));
                (gl.DepthFunc)(match pass {
                    Pass::Grid => 0x207,
                    Pass::Surface | Pass::Depth => 0x201,
                    Pass::Blend => 0x202,
                    Pass::Hidden => 0x204,
                    Pass::Edge => 0x203,
                });
                if pass == Pass::Blend {
                    (gl.Enable)(0xbe2)
                } else {
                    (gl.Disable)(0xbe2)
                }
                let (vertex, flags) = buffers[j];
                let line = pass.line();
                let offset = if line { b.faces } else { 0 };
                (gl.BindBuffer)(BUFFER, vertex);
                for k in 0..2 {
                    (gl.VertexAttribDivisor)(k, u32::from(line));
                    (gl.VertexAttribPointer)(
                        k,
                        3,
                        0x1406,
                        0,
                        24,
                        (24 * offset + k as usize * 12) as *const c_void,
                    );
                }
                if let Some(flags) = flags {
                    (gl.BindBuffer)(BUFFER, flags);
                    (gl.EnableVertexAttribArray)(2);
                    (gl.VertexAttribDivisor)(2, u32::from(line));
                    (gl.VertexAttribPointer)(2, 1, UBYTE, 0, 0, offset as *const c_void);
                } else {
                    (gl.DisableVertexAttribArray)(2);
                    (gl.VertexAttrib1f)(2, 0.);
                }
                if line {
                    (gl.DrawArraysInstanced)(5, 0, 4, i32::try_from(b.lines).ok()?);
                } else {
                    (gl.DrawArrays)(4, 0, i32::try_from(b.faces).ok()?);
                }
                Some(())
            })?;
            (gl.DeleteBuffers)(i32::try_from(transient.len()).ok()?, transient.as_ptr());
            (gl.ReadPixels)(
                0,
                0,
                w as i32,
                h as i32,
                RGBA,
                UBYTE,
                pixels.as_mut_ptr().cast(),
            );
        }
        ImageData::new(w, h, pixels)
    }
}
