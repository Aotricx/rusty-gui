//! Retained vertex buffers and a depth attachment for orthographic scenes.
//! The existing image compositor samples the finished texture directly.
//! SAFETY: selectors and ownership follow the Metal ABI described in the parent.
//! Buffer lengths and offsets are derived from the same immutable batch.
use super::*;
use crate::{
    scene::ImageData,
    widgets::scene3d::native::{Frame, Pass, Uniforms},
};
use std::{
    cell::RefCell,
    collections::HashMap,
    sync::{OnceLock, Weak},
};
const DEPTH: usize = 252; // MTLPixelFormatDepth32Float

pub(crate) struct Picture {
    texture: Owned,
    size: (u32, u32),
    bytes: OnceLock<Vec<u8>>,
}
// SAFETY: Metal textures are thread-safe. This one has finished all writes
// before publication. Only read-only sampling and synchronized copies follow.
unsafe impl Send for Picture {}
unsafe impl Sync for Picture {}
impl std::fmt::Debug for Picture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Metal").field(&self.size).finish()
    }
}
impl Picture {
    pub(super) fn retain(&self, device: Id) -> Option<Owned> {
        unsafe {
            if msg_id(self.texture.0, sel("device")) != device {
                return None;
            }
            Owned::new(msg_id(self.texture.0, sel("retain")))
        }
    }
    pub(crate) fn pixels(&self) -> &[u8] {
        self.bytes.get_or_init(|| {
            let (w, h) = self.size;
            let mut result = vec![0; w as usize * h as usize * 4];
            unsafe {
                send!(self.texture.0,"getBytes:bytesPerRow:fromRegion:mipmapLevel:",(),
                    *mut u8=>result.as_mut_ptr(),usize=>w as usize*4,
                    Region=>Region{origin:[0;3],size:[w as usize,h as usize,1]},usize=>0);
            }
            result
        })
    }
}
struct Device {
    device: Owned,
    queue: Owned,
    paint: Owned,
    depth: Owned,
    states: [Owned; 5],
    buffers: HashMap<usize, (Weak<()>, Owned)>,
}
impl Device {
    fn new() -> Option<Self> {
        unsafe {
            let device = Owned::new(MTLCreateSystemDefaultDevice())?;
            let queue = Owned::new(msg_id(device.0, sel("newCommandQueue")))?;
            let mut error: Id = ptr::null_mut();
            let library = Owned::new(send!(device.0,"newLibraryWithSource:options:error:",Id,
                Id=>nsstring(include_str!("scene3d.metal")),Id=>ptr::null_mut(),*mut Id=>&mut error));
            if library.is_none() && !error.is_null() {
                let description = msg_id(error, sel("localizedDescription"));
                let message = send!(description, "UTF8String", *const std::ffi::c_char);
                if !message.is_null() {
                    eprintln!(
                        "Metal scene compilation: {}",
                        std::ffi::CStr::from_ptr(message).to_string_lossy()
                    );
                }
            }
            let library = library?;
            let function = |name: &str| {
                Owned::new(send!(library.0,"newFunctionWithName:",Id,Id=>nsstring(name)))
            };
            let vs = function("scene3_vertex")?;
            let fs = function("scene3_fragment")?;
            let pipeline = |write: bool| {
                let desc = Owned::new(msg_id(cls("MTLRenderPipelineDescriptor"), sel("new")))?;
                msg_void_id(desc.0, sel("setVertexFunction:"), vs.0);
                msg_void_id(desc.0, sel("setFragmentFunction:"), fs.0);
                send!(desc.0,"setDepthAttachmentPixelFormat:",(),usize=>DEPTH);
                let c = attachment(desc.0);
                send!(c,"setPixelFormat:",(),usize=>RGBA8);
                if write {
                    msg_void_bool(c, sel("setBlendingEnabled:"), YES);
                    send!(c,"setSourceRGBBlendFactor:",(),usize=>1);
                    send!(c,"setSourceAlphaBlendFactor:",(),usize=>1);
                    send!(c,"setDestinationRGBBlendFactor:",(),usize=>5);
                    send!(c,"setDestinationAlphaBlendFactor:",(),usize=>5);
                } else {
                    send!(c,"setWriteMask:",(),usize=>0);
                }
                Owned::new(
                    send!(device.0,"newRenderPipelineStateWithDescriptor:error:",Id,Id=>desc.0,*mut Id=>ptr::null_mut()),
                )
            };
            let state = |test: usize, writes: bool| {
                let desc = Owned::new(msg_id(cls("MTLDepthStencilDescriptor"), sel("new")))?;
                send!(desc.0,"setDepthCompareFunction:",(),usize=>test);
                msg_void_bool(
                    desc.0,
                    sel("setDepthWriteEnabled:"),
                    if writes { YES } else { NO },
                );
                Owned::new(send!(device.0,"newDepthStencilStateWithDescriptor:",Id,Id=>desc.0))
            };
            let paint = pipeline(true)?;
            let depth = pipeline(false)?;
            let states = [
                state(7, false)?,
                state(1, true)?,
                state(2, false)?,
                state(4, false)?,
                state(3, false)?,
            ];
            Some(Self {
                device,
                queue,
                paint,
                depth,
                states,
                buffers: HashMap::new(),
            })
        }
    }
    fn buffer<T: Copy>(&self, slice: &[T]) -> Option<Owned> {
        let len = std::mem::size_of_val(slice);
        if len == 0 || len > unsafe { send!(self.device.0, "maxBufferLength", usize) } {
            return None;
        }
        unsafe {
            Owned::new(send!(self.device.0,"newBufferWithBytes:length:options:",Id,
            *const T=>slice.as_ptr(),usize=>len,usize=>0))
        }
    }
    fn draw(&mut self, f: &Frame<'_>) -> Option<ImageData> {
        let (w, h) = f.size;
        ImageData::byte_len(w, h)?;
        if w > MAX_SIDE || h > MAX_SIDE {
            return None;
        }
        self.buffers.retain(|_, entry| entry.0.strong_count() > 0);
        let mut transient = vec![];
        let mut buffers = vec![];
        for b in &f.batches {
            let geometry = if let Some(key) = b.key() {
                let id = Arc::as_ptr(key) as usize;
                if !self.buffers.contains_key(&id) {
                    let data = self.buffer(&b.vertices()?)?;
                    self.buffers.insert(id, (Arc::downgrade(key), data));
                }
                self.buffers[&id].1.0
            } else {
                transient.push(self.buffer(&b.vertices()?)?);
                transient.last()?.0
            };
            let flags = if b.flags.is_empty() {
                geometry
            } else {
                transient.push(self.buffer(&b.flags)?);
                transient.last()?.0
            };
            buffers.push((geometry, flags));
        }
        unsafe {
            let target = |format: usize| {
                let desc = send!(cls("MTLTextureDescriptor"),"texture2DDescriptorWithPixelFormat:width:height:mipmapped:",Id,
                    usize=>format,usize=>w as usize,usize=>h as usize,Bool=>NO);
                if format == DEPTH {
                    send!(desc,"setUsage:",(),usize=>4);
                    send!(desc,"setStorageMode:",(),usize=>2);
                } else {
                    cpu_accessible(desc);
                    send!(desc,"setUsage:",(),usize=>5);
                }
                Owned::new(send!(self.device.0,"newTextureWithDescriptor:",Id,Id=>desc))
            };
            let texture = target(RGBA8)?;
            let depth = target(DEPTH)?;
            let pass = msg_id(cls("MTLRenderPassDescriptor"), sel("renderPassDescriptor"));
            let c = attachment(pass);
            let d = msg_id(pass, sel("depthAttachment"));
            msg_void_id(c, sel("setTexture:"), texture.0);
            msg_void_id(d, sel("setTexture:"), depth.0);
            send!(c,"setLoadAction:",(),usize=>2);
            send!(c,"setStoreAction:",(),usize=>1);
            send!(d,"setLoadAction:",(),usize=>2);
            send!(d,"setStoreAction:",(),usize=>0);
            send!(d,"setClearDepth:",(),f64=>1.);
            #[repr(C)]
            struct Clear([f64; 4]);
            send!(c,"setClearColor:",(),Clear=>Clear(color(f.background).map(f64::from)));
            let command = msg_id(self.queue.0, sel("commandBuffer"));
            let enc = send!(command,"renderCommandEncoderWithDescriptor:",Id,Id=>pass);
            if enc.is_null() {
                return None;
            }
            f.draw(|j,pass|{
                let b=&f.batches[j];
                let mut u=b.uniforms;
                u[19][0]=pass.code();
                let state=match pass{
                    Pass::Grid=>0,Pass::Surface|Pass::Depth=>1,Pass::Blend=>2,Pass::Hidden=>3,Pass::Edge=>4,
                };
                let (count, instances, offset, primitive) = if pass.line() {
                    (4, b.lines, b.faces, 4)
                } else {
                    (b.faces, 1, 0, 3)
                };
                u[16][3]=f32::from_bits(u32::try_from(offset).ok()?);
                msg_void_id(enc,sel("setRenderPipelineState:"),if pass==Pass::Depth{self.depth.0}else{self.paint.0});
                msg_void_id(enc,sel("setDepthStencilState:"),self.states[state].0);
                send!(enc,"setVertexBytes:length:atIndex:",(),*const Uniforms=>&u,usize=>size_of::<Uniforms>(),usize=>0);
                send!(enc,"setFragmentBytes:length:atIndex:",(),*const Uniforms=>&u,usize=>size_of::<Uniforms>(),usize=>0);
                send!(enc,"setVertexBuffer:offset:atIndex:",(),Id=>buffers[j].0,usize=>offset*24,usize=>1);
                send!(enc,"setVertexBuffer:offset:atIndex:",(),Id=>buffers[j].1,usize=>0,usize=>2);
                send!(enc,"drawPrimitives:vertexStart:vertexCount:instanceCount:",(),usize=>primitive,usize=>0,usize=>count,usize=>instances);
                Some(())
            })?;
            msg_void(enc, sel("endEncoding"));
            if send!(texture.0, "storageMode", usize) == 1 {
                let blit = msg_id(command, sel("blitCommandEncoder"));
                msg_void_id(blit, sel("synchronizeResource:"), texture.0);
                msg_void(blit, sel("endEncoding"));
            }
            msg_void(command, sel("commit"));
            msg_void(command, sel("waitUntilCompleted"));
            if send!(command, "status", usize) != 4 {
                return None;
            }
            Some(ImageData::metal(
                w,
                h,
                Picture {
                    texture,
                    size: (w, h),
                    bytes: OnceLock::new(),
                },
            ))
        }
    }
}
thread_local! {static GPU:RefCell<Option<Device>>=const{RefCell::new(None)};}
pub(crate) fn render(f: &Frame<'_>) -> Option<ImageData> {
    let _pool = unsafe { Owned::new(msg_id(cls("NSAutoreleasePool"), sel("new"))) }?;
    GPU.with_borrow_mut(|slot| {
        if slot.is_none() {
            *slot = Device::new();
        }
        let result = slot.as_mut()?.draw(f);
        if result.is_none() {
            *slot = None
        }
        result
    })
}
