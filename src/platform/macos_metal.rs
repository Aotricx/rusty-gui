//! Native Metal scene renderer and compatibility pixmap presenter.

use super::macos::{
    Bool, Id, NO, NSRect, NSSize, Sel, YES, cls, msg_id, msg_void, msg_void_bool, msg_void_id,
    nsstring, objc_msgSend, sel,
};
use crate::{
    Color, CornerRadii, Pixmap, Point, Rect, font,
    renderer::{DirtyRect, GlyphAtlas, GlyphKey, PixelRect},
    scene::{Primitive, Scene},
};
use std::{ffi::c_void, ptr, sync::Arc, time::Instant};

#[link(name = "IOSurface", kind = "framework")]
unsafe extern "C" {
    fn IOSurfaceGetID(surface: Id) -> u32;
    fn IOSurfaceGetSeed(surface: Id) -> u32;
}

#[link(name = "Metal", kind = "framework")]
unsafe extern "C" {
    fn MTLCreateSystemDefaultDevice() -> Id;
}
#[link(name = "QuartzCore", kind = "framework")]
unsafe extern "C" {}

// One shared record for all pipelines. Positions and distances are physical pixels.
// params = border width, shadow extent, line half-width, premultiplied texture flag.
// For a line the four radii slots contain the segment endpoints instead.
#[derive(Default, Clone, Copy)]
#[repr(C, align(16))]
struct Instance {
    bounds: [f32; 4],
    radii: [f32; 4],
    fill: [f32; 4],
    border: [f32; 4],
    clip: [f32; 4],
    params: [f32; 4],
    uv: [f32; 4],
}

const MSL_SOURCE: &str = r#"
#include <metal_stdlib>
using namespace metal;
struct Instance {
    float4 bounds, radii, fill, border, clip, params, uv;
};
struct Vertex {
    float4 pos [[position]];
    float2 tex;
    uint index [[flat]];
};

vertex Vertex unit_quad(uint vid [[vertex_id]], uint iid [[instance_id]],
                        constant Instance* instances [[buffer(0)]],
                        constant float2 &viewport [[buffer(1)]]) {
    constant Instance &i=instances[iid];
    float2 unit=float2(vid & 1u, vid >> 1u);
    float pad=i.params.y;
    float2 p=i.bounds.xy-pad+unit*(i.bounds.zw+2.0f*pad);
    Vertex v;
    v.pos=float4(p/viewport*float2(2,-2)+float2(-1,1),0,1);
    v.tex=mix(i.uv.xy,i.uv.zw,unit);
    v.index=iid;
    return v;
}

inline void clip_pixel(float2 p,float4 clip) {
    if (any(p<clip.xy) || any(p>=clip.zw)) discard_fragment();
}
inline float sdf(float2 p,constant Instance &i) {
    float2 h=i.bounds.zw*0.5f;
    float2 d=p-i.bounds.xy-h;
    float r=d.y<0 ? (d.x<0 ? i.radii.x:i.radii.y) : (d.x<0 ? i.radii.w:i.radii.z);
    r=clamp(r,0.0f,min(h.x,h.y));
    float2 q=abs(d)-h+r;
    return length(max(q,0.0f))+min(max(q.x,q.y),0.0f)-r;
}
inline float4 premul(float4 c,float coverage){
    return float4(c.rgb,1.0f)*(c.a*coverage);
}
fragment float4 clear_fs(Vertex v [[stage_in]],constant Instance* instances [[buffer(0)]]) {
    return premul(instances[v.index].fill,1.0f);
}
fragment float4 quad_fs(Vertex v [[stage_in]],constant Instance* instances [[buffer(0)]]) {
    constant Instance &i=instances[v.index];
    clip_pixel(v.pos.xy,i.clip);
    if(i.params.z>0){
        float2 ab=i.radii.zw-i.radii.xy;
        float2 ap=v.pos.xy-i.radii.xy;
        float t=saturate(dot(ap,ab)/max(dot(ab,ab),1e-8f));
        return premul(i.fill,saturate(0.5f+i.params.z-length(ap-t*ab)));
    }
    float d=sdf(v.pos.xy,i);
    float outer=saturate(0.5f-d);
    float4 fill=premul(i.fill,outer);
    if(i.params.x<=0) return fill;
    float4 border=premul(i.border,min(outer,saturate(d+i.params.x+0.5f)));
    return border+fill*(1.0f-border.a);
}
fragment float4 shadow_fs(Vertex v [[stage_in]],constant Instance* instances [[buffer(0)]]) {
    constant Instance &i=instances[v.index];
    clip_pixel(v.pos.xy,i.clip);
    float d=sdf(v.pos.xy,i);
    float a=i.params.y>0 ? 1.0f-smoothstep(0.0f,i.params.y,d) : saturate(0.5f-d);
    return premul(i.fill,a);
}
fragment float4 glyph_fs(Vertex v [[stage_in]],constant Instance* instances [[buffer(0)]],
                         texture2d<float> mask [[texture(0)]]) {
    constant Instance &i=instances[v.index];
    clip_pixel(v.pos.xy,i.clip);
    constexpr sampler s(coord::normalized,filter::linear,address::clamp_to_edge);
    return premul(i.fill,mask.sample(s,v.tex).r);
}
fragment float4 image_fs(Vertex v [[stage_in]],constant Instance* instances [[buffer(0)]],
                         texture2d<float> tex [[texture(0)]]) {
    constant Instance &i=instances[v.index];
    clip_pixel(v.pos.xy,i.clip);
    constexpr sampler s(coord::normalized,filter::linear,address::clamp_to_edge);
    float4 c=tex.sample(s,v.tex);
    float coverage=saturate(0.5f-sdf(v.pos.xy,i))*i.fill.a;
    return i.params.w>0 ? c*coverage : premul(c,coverage);
}
"#;

const BGRA8: usize = 80;
const RGBA8: usize = 70;
const R8: usize = 10;
const PAGE: u32 = 1024;
const MAX_PAGES: usize = 4;

// ABI signatures are explicit at each call site. Only scalar/object returns here.
macro_rules! send {
    ($obj:expr, $name:literal, $ret:ty $(, $ty:ty => $arg:expr)* $(,)?) => {{
        let f:unsafe extern "C" fn(Id,Sel $(,$ty)*)->$ret=std::mem::transmute(objc_msgSend as *const c_void);
        // Looked up once per call site: a frame sends hundreds of these.
        static SELECTOR:std::sync::OnceLock<usize>=std::sync::OnceLock::new();
        let selector=*SELECTOR.get_or_init(||sel($name) as usize) as Sel;
        f($obj,selector $(,$arg)*)
    }};
}

mod flights;
mod legacy;
use flights::{COUNT, Flights};

// Own exactly one +1 reference. Autoreleased descriptors, encoders and drawables
// stay borrowed inside the AppKit draw callback's autorelease pool.
struct Owned(Id);
impl Owned {
    fn new(id: Id) -> Option<Self> {
        (!id.is_null()).then(|| Self(id))
    }
}
impl Drop for Owned {
    fn drop(&mut self) {
        unsafe {
            msg_void(self.0, sel("release"));
        }
    }
}

unsafe fn attachment(descriptor: Id) -> Id {
    unsafe {
        send!(msg_id(descriptor, sel("colorAttachments")), "objectAtIndexedSubscript:", Id, usize => 0)
    }
}

fn pipeline(device: Id, library: Id, vertex: Id, name: &str) -> Option<Owned> {
    unsafe {
        let fragment =
            Owned::new(send!(library, "newFunctionWithName:", Id, Id => nsstring(name)))?;
        let desc = Owned::new(msg_id(cls("MTLRenderPipelineDescriptor"), sel("new")))?;
        msg_void_id(desc.0, sel("setVertexFunction:"), vertex);
        msg_void_id(desc.0, sel("setFragmentFunction:"), fragment.0);
        let color = attachment(desc.0);
        send!(color, "setPixelFormat:", (), usize => BGRA8);
        msg_void_bool(
            color,
            sel("setBlendingEnabled:"),
            if name == "clear_fs" { NO } else { YES },
        );
        // Premultiplied source-over (One, OneMinusSourceAlpha).
        send!(color, "setSourceRGBBlendFactor:", (), usize => 1);
        send!(color, "setSourceAlphaBlendFactor:", (), usize => 1);
        send!(color, "setDestinationRGBBlendFactor:", (), usize => 5);
        send!(color, "setDestinationAlphaBlendFactor:", (), usize => 5);
        Owned::new(send!(
                device, "newRenderPipelineStateWithDescriptor:error:", Id,
                Id => desc.0, *mut Id => ptr::null_mut()))
    }
}

#[repr(C)]
struct Region {
    origin: [usize; 3],
    size: [usize; 3],
}

// CPU uploads require shared storage on Apple silicon or managed on Intel.
fn cpu_accessible(desc: Id) {
    let storage = if cfg!(target_arch = "aarch64") { 0 } else { 1 };
    unsafe {
        send!(desc, "setStorageMode:", (), usize => storage);
    }
}

fn texture(device: Id, format: usize, w: u32, h: u32) -> Option<Owned> {
    // Stay within the baseline Metal texture limit even for malformed images.
    if w == 0 || h == 0 || w > 8192 || h > 8192 {
        return None;
    }
    unsafe {
        let desc = send!(
            cls("MTLTextureDescriptor"), "texture2DDescriptorWithPixelFormat:width:height:mipmapped:", Id,
            usize => format, usize => w as usize, usize => h as usize, Bool => NO);
        cpu_accessible(desc);
        Owned::new(send!(device, "newTextureWithDescriptor:", Id, Id => desc))
    }
}

fn upload(texture: Id, rect: DirtyRect, bytes: &[u8], stride: usize, bpp: usize) -> Option<()> {
    if rect.width == 0
        || rect.height == 0
        || bpp == 0
        || (rect.x.checked_add(rect.width)? as usize).checked_mul(bpp)? > stride
    {
        return None;
    }
    let start = (rect.y as usize)
        .checked_mul(stride)?
        .checked_add(rect.x as usize * bpp)?;
    let end = start
        .checked_add((rect.height as usize - 1).checked_mul(stride)?)?
        .checked_add(rect.width as usize * bpp)?;
    let data = bytes.get(start..end)?;
    let region = Region {
        origin: [rect.x as usize, rect.y as usize, 0],
        size: [rect.width as usize, rect.height as usize, 1],
    };
    unsafe {
        send!(
            texture, "replaceRegion:mipmapLevel:withBytes:bytesPerRow:", (),
            Region => region, usize => 0, *const u8 => data.as_ptr(), usize => stride);
    }
    Some(())
}

fn rgba_texture(device: Id, w: u32, h: u32, bytes: &[u8]) -> Option<Owned> {
    if crate::scene::ImageData::byte_len(w, h) != Some(bytes.len()) {
        return None;
    }
    let tex = texture(device, RGBA8, w, h)?;
    upload(
        tex.0,
        DirtyRect {
            x: 0,
            y: 0,
            width: w,
            height: h,
        },
        bytes,
        w as usize * 4,
        4,
    )?;
    Some(tex)
}

/// The program of a shader scene: its source wrapped with a full-screen triangle and a fragment
/// entry that calls the scene's `scene_pixel` and draws it opaque.
fn scene_source(msl: &str) -> String {
    format!(
        "#include <metal_stdlib>\nusing namespace metal;\n{msl}\n\
         struct SceneParams {{ float2 size; float time; float pad; }};\n\
         vertex float4 scene_vs(uint vid [[vertex_id]]) {{\n\
             return float4(vid==1u ? 3.0f : -1.0f, vid==2u ? 3.0f : -1.0f, 0.0f, 1.0f);\n\
         }}\n\
         fragment float4 scene_fs(float4 pos [[position]], constant SceneParams &s [[buffer(0)]]) {{\n\
             float3 c=scene_pixel(float2(pos.x, s.size.y-pos.y), s.size, s.time);\n\
             return float4(saturate(c), 1.0f);\n\
         }}\n"
    )
}

/// Compiles a shader scene to an opaque render pipeline, or `None` when Metal rejects it.
fn scene_pipeline(device: Id, msl: &str) -> Option<Owned> {
    unsafe {
        let library = Owned::new(send!(device, "newLibraryWithSource:options:error:", Id,
            Id => nsstring(&scene_source(msl)), Id => ptr::null_mut(), *mut Id => ptr::null_mut()))?;
        let vertex =
            Owned::new(send!(library.0, "newFunctionWithName:", Id, Id => nsstring("scene_vs")))?;
        let fragment =
            Owned::new(send!(library.0, "newFunctionWithName:", Id, Id => nsstring("scene_fs")))?;
        let desc = Owned::new(msg_id(cls("MTLRenderPipelineDescriptor"), sel("new")))?;
        msg_void_id(desc.0, sel("setVertexFunction:"), vertex.0);
        msg_void_id(desc.0, sel("setFragmentFunction:"), fragment.0);
        send!(attachment(desc.0), "setPixelFormat:", (), usize => BGRA8);
        Owned::new(send!(
            device, "newRenderPipelineStateWithDescriptor:error:", Id,
            Id => desc.0, *mut Id => ptr::null_mut()))
    }
}

/// A GPU-private texture a scene renders into and the compositor samples.
fn scene_texture(device: Id, w: u32, h: u32) -> Option<Owned> {
    if w == 0 || h == 0 || w > 8192 || h > 8192 {
        return None;
    }
    unsafe {
        let desc = send!(
            cls("MTLTextureDescriptor"), "texture2DDescriptorWithPixelFormat:width:height:mipmapped:", Id,
            usize => BGRA8, usize => w as usize, usize => h as usize, Bool => NO);
        send!(desc, "setUsage:", (), usize => 5); // ShaderRead | RenderTarget
        send!(desc, "setStorageMode:", (), usize => 2); // Private
        Owned::new(send!(device, "newTextureWithDescriptor:", Id, Id => desc))
    }
}

/// Draws `pipeline` over all of `target` (`size` pixels) at `time` seconds.
fn encode_scene(command: Id, pipeline: Id, target: Id, size: [f32; 2], time: f32) -> Option<()> {
    unsafe {
        let desc = msg_id(cls("MTLRenderPassDescriptor"), sel("renderPassDescriptor"));
        let color = attachment(desc);
        msg_void_id(color, sel("setTexture:"), target);
        send!(color, "setLoadAction:", (), usize => 0); // DontCare: every pixel is drawn
        send!(color, "setStoreAction:", (), usize => 1); // Store
        let encoder = send!(command, "renderCommandEncoderWithDescriptor:", Id, Id => desc);
        if encoder.is_null() {
            return None;
        }
        let params = [size[0], size[1], time, 0.0];
        msg_void_id(encoder, sel("setRenderPipelineState:"), pipeline);
        send!(encoder, "setFragmentBytes:length:atIndex:", (),
            *const f32 => params.as_ptr(), usize => 16, usize => 0);
        send!(encoder, "drawPrimitives:vertexStart:vertexCount:", (),
            usize => 3, usize => 0, usize => 3); // Triangle
        msg_void(encoder, sel("endEncoding"));
    }
    Some(())
}

/// Renders `scene` once at `w` by `h` pixels and `time` seconds on the system GPU and reads it
/// back as RGBA8 (row 0 is the top). `None` without a Metal device or when the program is
/// rejected.
pub(crate) fn render_scene_rgba(
    scene: &crate::paint::GpuScene,
    w: u32,
    h: u32,
    time: f32,
) -> Option<Vec<u8>> {
    if w == 0 || h == 0 || w > 8192 || h > 8192 {
        return None;
    }
    unsafe {
        let pool = Owned::new(msg_id(cls("NSAutoreleasePool"), sel("new")))?;
        let result = (|| {
            let device = Owned::new(MTLCreateSystemDefaultDevice())?;
            let program = scene_pipeline(device.0, scene.msl)?;
            let queue = Owned::new(msg_id(device.0, sel("newCommandQueue")))?;
            let desc = send!(
                cls("MTLTextureDescriptor"), "texture2DDescriptorWithPixelFormat:width:height:mipmapped:", Id,
                usize => BGRA8, usize => w as usize, usize => h as usize, Bool => NO);
            cpu_accessible(desc);
            send!(desc, "setUsage:", (), usize => 5);
            let target = Owned::new(send!(device.0, "newTextureWithDescriptor:", Id, Id => desc))?;
            let command = msg_id(queue.0, sel("commandBuffer"));
            encode_scene(command, program.0, target.0, [w as f32, h as f32], time)?;
            if send!(target.0, "storageMode", usize) == 1 {
                let blit = msg_id(command, sel("blitCommandEncoder"));
                msg_void_id(blit, sel("synchronizeResource:"), target.0);
                msg_void(blit, sel("endEncoding"));
            }
            msg_void(command, sel("commit"));
            msg_void(command, sel("waitUntilCompleted"));
            if send!(command, "status", usize) != 4 {
                return None;
            }
            let mut bytes = vec![0u8; w as usize * h as usize * 4];
            send!(
                target.0, "getBytes:bytesPerRow:fromRegion:mipmapLevel:", (),
                *mut u8 => bytes.as_mut_ptr(), usize => w as usize * 4,
                Region => Region { origin: [0, 0, 0], size: [w as usize, h as usize, 1] },
                usize => 0);
            for px in bytes.chunks_exact_mut(4) {
                px.swap(0, 2); // BGRA to RGBA
            }
            Some(bytes)
        })();
        drop(pool);
        result
    }
}
/// Uploads `data` as an associated-alpha texture: interpolation must never blend the hidden
/// RGB of transparent pixels.
fn image_texture(device: Id, data: &crate::scene::ImageData) -> Option<Owned> {
    let mut pixels = std::borrow::Cow::Borrowed(data.rgba());
    if pixels.chunks_exact(4).any(|p| p[3] != 255) {
        for pixel in pixels.to_mut().chunks_exact_mut(4) {
            let a = u16::from(pixel[3]);
            for ch in &mut pixel[..3] {
                *ch = ((u16::from(*ch) * a + 127) / 255) as u8;
            }
        }
    }
    rgba_texture(device, data.width(), data.height(), &pixels)
}

fn color(c: Color) -> [f32; 4] {
    [c.r, c.g, c.b, c.a].map(|v| f32::from(v) / 255.)
}
fn corners(r: CornerRadii, s: f32) -> [f32; 4] {
    [r.top_left, r.top_right, r.bottom_right, r.bottom_left].map(|v| v * s)
}
fn bounds(r: Rect, p: Point, s: f32) -> [f32; 4] {
    [r.x + p.x, r.y + p.y, r.width, r.height].map(|v| v * s)
}

#[derive(PartialEq, Eq, Copy, Clone)]
enum Kind {
    Clear,
    Quad,
    Shadow,
    Glyph(usize),
    Image(usize),
}
struct Batch {
    kind: Kind,
    instances: Vec<Instance>,
}
#[derive(Default)]
struct DrawList {
    batches: Vec<Batch>,
    /// Texture ids referenced by `Kind::Image`; kept alive by the renderer or image cache.
    images: Vec<Id>,
    /// Number of draw instances skipped texture re-uploads for (cache hits).
    cache_hits: usize,
}
impl DrawList {
    fn image(&mut self, texture: Id, instance: Instance) {
        let index = self.images.len();
        self.images.push(texture);
        self.push(Kind::Image(index), instance);
    }

    fn push(&mut self, kind: Kind, i: Instance) {
        if let Some(batch) = self.batches.last_mut() {
            if batch.kind == kind {
                batch.instances.push(i);
                return;
            }
        }
        self.batches.push(Batch {
            kind,
            instances: vec![i],
        });
    }
}

/// Immutable image textures shared by every frame slot, keyed by the image allocation. The
/// `Arc` is held so the key address cannot be reused by a different image while cached.
#[derive(Default)]
struct ImageCache {
    entries: std::collections::HashMap<usize, (std::sync::Arc<crate::scene::ImageData>, Owned)>,
    bytes: usize,
}
const IMAGE_CACHE_BYTES: usize = 128 << 20;

// Each slot has its own mutable textures. Reuse only after completion. The
// command buffer retains immutable resources until the GPU finishes with them.
struct Frame {
    atlas: GlyphAtlas,
    masks: Vec<Owned>,
}
impl Default for Frame {
    fn default() -> Self {
        Self {
            atlas: GlyphAtlas::new(PAGE, PAGE, MAX_PAGES),
            masks: Vec::new(),
        }
    }
}

impl Frame {
    /// Appends atlas glyph instances for one TrueType span whose line box starts at `origin`
    /// (physical position derived with `scale`). `None` asks the caller to use the CPU path.
    #[allow(clippy::too_many_arguments)]
    fn glyphs(
        &mut self,
        list: &mut DrawList,
        used: &mut [Option<u64>; MAX_PAGES],
        mut i: Instance,
        text: &str,
        origin: Point,
        run: &crate::scene::TextRun,
        scale: f32,
    ) -> Option<()> {
        let shaped = font::shape_truetype_line(text, run.font_size, scale, run.weight)?;
        for (ch, sg) in text.chars().zip(shaped) {
            let g = &sg.raster;
            if g.width == 0 || g.height == 0 {
                continue;
            }
            let key = GlyphKey {
                face: 0,
                glyph: ch as u32,
                physical_size: ((run.font_size * scale).max(1.) * 10.).round() as u32,
                weight: run.weight,
                subpixel_bin: 0,
            };
            let region = self.atlas.insert(key, g.width, g.height, &g.coverage)?;
            // A single scene larger than the budget must replay on the CPU,
            // never draw earlier instances with a recycled page.
            let generation = used[region.page].get_or_insert(region.generation);
            if *generation != region.generation {
                return None;
            }
            i.bounds = [
                (origin.x * scale + sg.x_px).round() + g.offset_x as f32,
                (origin.y * scale + sg.baseline_y_px).round() + g.offset_y as f32,
                g.width as f32,
                g.height as f32,
            ];
            i.uv = region.uv;
            list.push(Kind::Glyph(region.page), i);
        }
        Some(())
    }

    fn prepare(
        &mut self,
        device: Id,
        cache: &mut ImageCache,
        scene: &Scene,
        scale: f32,
        viewport: [f32; 2],
        dirty: &[PixelRect],
    ) -> Option<DrawList> {
        let mut list = DrawList::default();
        let mut used = [None; MAX_PAGES];
        let mut images = std::collections::HashMap::new();
        // Evict only between frames: encoded passes retain the textures they bind.
        if cache.bytes > IMAGE_CACHE_BYTES {
            cache.entries.clear();
            cache.bytes = 0;
        }
        // Z-order independent draw order: non-overlapping primitives of one kind end up
        // adjacent and merge into a single instanced draw.
        let plan = scene.render_plan();
        for &command_index in &plan.order {
            let cmd = &scene.commands[command_index];
            if cmd.bounds.is_empty()
                || (!dirty.is_empty()
                    && !dirty.iter().any(|r| {
                        cmd.bounds.x * scale < (r.x + r.width) as f32
                            && cmd.bounds.y * scale < (r.y + r.height) as f32
                            && cmd.bounds.right() * scale > r.x as f32
                            && cmd.bounds.bottom() * scale > r.y as f32
                    }))
            {
                continue;
            }
            let p = scene.transform_offset(cmd.transform);
            let clip = scene
                .clip_rect(cmd.clip)
                .map_or([0., 0., viewport[0], viewport[1]], |r| {
                    [r.x, r.y, r.right(), r.bottom()].map(|v| v * scale)
                });
            let mut i = Instance {
                clip,
                ..Default::default()
            };
            let kind = match &cmd.primitive {
                Primitive::Quad(q) => {
                    i.bounds = bounds(q.bounds, p, scale);
                    i.radii = corners(q.radii, scale);
                    i.fill = color(q.fill);
                    i.border = color(q.border);
                    if q.border_width > 0. {
                        i.params[0] = (q.border_width * scale).max(1.);
                    }
                    Kind::Quad
                }
                Primitive::Shadow(sh) => {
                    let offset = Point::new(p.x + sh.offset.x, p.y + sh.offset.y);
                    i.bounds = bounds(sh.bounds.inflate(sh.spread), offset, scale);
                    i.radii = corners(sh.radii, scale).map(|r| (r + sh.spread * scale).max(0.));
                    i.fill = color(sh.color);
                    i.params[1] = (sh.blur_radius * scale).max(0.);
                    Kind::Shadow
                }
                Primitive::Circle(c) => {
                    let r = c.radius * scale;
                    i.bounds = [
                        (c.center.x + p.x) * scale - r,
                        (c.center.y + p.y) * scale - r,
                        2. * r,
                        2. * r,
                    ];
                    i.radii = [r; 4];
                    i.fill = color(c.color);
                    Kind::Quad
                }
                Primitive::Line(l) => {
                    i.bounds = bounds(cmd.bounds, Point::ZERO, scale);
                    i.radii =
                        [l.a.x + p.x, l.a.y + p.y, l.b.x + p.x, l.b.y + p.y].map(|v| v * scale);
                    i.params[2] = (l.width * scale * 0.5).max(0.5);
                    i.fill = color(l.color);
                    Kind::Quad
                }
                Primitive::Image(image) => {
                    let data = &image.data;
                    if data.is_empty() {
                        continue;
                    }
                    // The same immutable image may appear hundreds of times in a scene and
                    // across frames: upload once, then reuse the texture.
                    let key = std::sync::Arc::as_ptr(data) as usize;
                    let index = if let Some(&index) = images.get(&key) {
                        index
                    } else {
                        let index = list.images.len();
                        if data.width() > 8192 || data.height() > 8192 {
                            return None;
                        }
                        if let Some((_, texture)) = cache.entries.get(&key) {
                            list.cache_hits += 1;
                            list.images.push(texture.0);
                        } else {
                            let texture = image_texture(device, data)?;
                            list.images.push(texture.0);
                            cache.bytes += data.rgba().len();
                            cache
                                .entries
                                .insert(key, (std::sync::Arc::clone(data), texture));
                        }
                        images.insert(key, index);
                        index
                    };
                    i.bounds = bounds(image.bounds, p, scale);
                    i.radii = corners(image.radii, scale);
                    i.params[3] = 1.;
                    i.fill = [1., 1., 1., image.opacity];
                    let map = image.mapped_rect();
                    i.uv = if map.is_empty() {
                        [0., 0., 1., 1.]
                    } else {
                        let (dst, w, h) = (image.bounds, map.width, map.height);
                        [
                            (dst.x - map.x) / w,
                            (dst.y - map.y) / h,
                            (dst.right() - map.x) / w,
                            (dst.bottom() - map.y) / h,
                        ]
                    };
                    Kind::Image(index)
                }
                Primitive::TextRun(run) => {
                    i.fill = color(run.color);
                    let origin = Point::new(run.origin.x + p.x, run.origin.y + p.y);
                    if font::needs_fallback(&run.text) {
                        // Mixed CoreText/TrueType line: color bitmaps become cached image
                        // quads, remaining spans go through the glyph atlas.
                        let pieces = font::fallback_pieces(
                            &run.text,
                            origin,
                            run.font_size,
                            run.weight,
                            run.color,
                            scale,
                        )?;
                        for piece in pieces {
                            match piece {
                                font::FallbackPiece::Text { span, x } => self.glyphs(
                                    &mut list,
                                    &mut used,
                                    i,
                                    span,
                                    Point::new(x, origin.y),
                                    run,
                                    scale,
                                )?,
                                font::FallbackPiece::Bitmap { rect, data } => {
                                    let key = std::sync::Arc::as_ptr(&data) as usize;
                                    let index = if let Some(&index) = images.get(&key) {
                                        index
                                    } else {
                                        let index = list.images.len();
                                        if let Some((_, texture)) = cache.entries.get(&key) {
                                            list.cache_hits += 1;
                                            list.images.push(texture.0);
                                        } else {
                                            let texture = image_texture(device, &data)?;
                                            list.images.push(texture.0);
                                            cache.bytes += data.rgba().len();
                                            cache.entries.insert(
                                                key,
                                                (std::sync::Arc::clone(&data), texture),
                                            );
                                        }
                                        images.insert(key, index);
                                        index
                                    };
                                    let mut quad = Instance {
                                        clip,
                                        ..Default::default()
                                    };
                                    quad.bounds = bounds(rect, Point::ZERO, scale);
                                    quad.params[3] = 1.;
                                    quad.fill = [1., 1., 1., f32::from(run.color.a) / 255.];
                                    quad.uv = [0., 0., 1., 1.];
                                    list.push(Kind::Image(index), quad);
                                }
                            }
                        }
                        continue;
                    }
                    self.glyphs(&mut list, &mut used, i, &run.text, origin, run, scale)?;
                    continue;
                }
            };
            list.push(kind, i);
        }
        for (index, generation) in used.iter().enumerate() {
            let page = self.atlas.pages().get(index);
            if let Some(expected) = generation {
                if page?.generation() != *expected {
                    return None;
                }
            }
            let Some(page) = page else {
                break;
            };
            if self.masks.len() == index {
                self.masks.push(texture(device, R8, PAGE, PAGE)?);
            }
            if let Some(rect) = page.dirty() {
                upload(self.masks[index].0, rect, page.pixels(), PAGE as usize, 1)?;
                self.atlas.take_dirty(index);
            }
        }
        Some(list)
    }
}

struct Pipelines {
    clear: Owned,
    quad: Owned,
    shadow: Owned,
    glyph: Owned,
    image: Owned,
}

impl Pipelines {
    fn new(device: Id) -> Option<Self> {
        unsafe {
            let library = Owned::new(send!(device, "newLibraryWithSource:options:error:", Id,
                Id => nsstring(MSL_SOURCE), Id => ptr::null_mut(), *mut Id => ptr::null_mut()))?;
            let vertex = Owned::new(
                send!(library.0, "newFunctionWithName:", Id, Id => nsstring("unit_quad")),
            )?;
            let make = |name| pipeline(device, library.0, vertex.0, name);
            Some(Self {
                clear: make("clear_fs")?,
                quad: make("quad_fs")?,
                shadow: make("shadow_fs")?,
                glyph: make("glyph_fs")?,
                image: make("image_fs")?,
            })
        }
    }

    fn encode(&self, pass: Pass<'_>, frame: &Frame, list: &DrawList) -> Option<()> {
        unsafe {
            let desc = msg_id(cls("MTLRenderPassDescriptor"), sel("renderPassDescriptor"));
            let target = attachment(desc);
            msg_void_id(target, sel("setTexture:"), pass.texture);
            send!(target, "setLoadAction:", (), usize => if pass.dirty.is_empty() {2} else {1}); // Clear or Load
            send!(target, "setStoreAction:", (), usize => 1); // Store
            #[repr(C)]
            struct ClearColor([f64; 4]);
            let [r, g, b, a] = color(pass.clear).map(f64::from);
            send!(target, "setClearColor:", (), ClearColor => ClearColor([r*a, g*a, b*a, a]));
            let encoder =
                send!(pass.command, "renderCommandEncoderWithDescriptor:", Id, Id => desc);
            if encoder.is_null() {
                return None;
            }
            send!(
                encoder, "setVertexBytes:length:atIndex:", (),
                *const f32 => pass.size.as_ptr(), usize => 8, usize => 1);
            if pass.dirty.is_empty() {
                self.draw(encoder, frame, list);
            } else {
                // Replace, including alpha. Source-over would leave ghosts
                // behind removed primitives on transparent backgrounds.
                let mut clear = DrawList::default();
                clear.push(
                    Kind::Clear,
                    Instance {
                        bounds: [0., 0., pass.size[0], pass.size[1]],
                        fill: color(pass.clear),
                        ..Default::default()
                    },
                );
                for r in pass.dirty {
                    #[repr(C)]
                    struct Scissor([usize; 4]);
                    let scissor = Scissor([
                        r.x as usize,
                        r.y as usize,
                        r.width as usize,
                        r.height as usize,
                    ]);
                    send!(encoder,"setScissorRect:",(),Scissor => scissor);
                    self.draw(encoder, frame, &clear);
                    self.draw(encoder, frame, list);
                }
            }
            msg_void(encoder, sel("endEncoding"));
        }
        Some(())
    }

    fn draw(&self, encoder: Id, frame: &Frame, list: &DrawList) {
        unsafe {
            for batch in &list.batches {
                let (pipeline, tex) = match batch.kind {
                    Kind::Clear => (self.clear.0, ptr::null_mut()),
                    Kind::Quad => (self.quad.0, ptr::null_mut()),
                    Kind::Shadow => (self.shadow.0, ptr::null_mut()),
                    Kind::Glyph(index) => (self.glyph.0, frame.masks[index].0),
                    Kind::Image(index) => (self.image.0, list.images[index]),
                };
                msg_void_id(encoder, sel("setRenderPipelineState:"), pipeline);
                if !tex.is_null() {
                    send!(encoder, "setFragmentTexture:atIndex:", (), Id => tex, usize => 0);
                }
                // Metal copies small constants immediately. Keep each call below 4 KiB.
                for chunk in batch.instances.chunks(4095 / size_of::<Instance>()) {
                    let bytes = std::mem::size_of_val(chunk);
                    send!(
                        encoder, "setVertexBytes:length:atIndex:", (),
                        *const Instance => chunk.as_ptr(), usize => bytes, usize => 0);
                    send!(
                        encoder, "setFragmentBytes:length:atIndex:", (),
                        *const Instance => chunk.as_ptr(), usize => bytes, usize => 0);
                    send!(encoder, "drawPrimitives:vertexStart:vertexCount:instanceCount:", (),
                        usize => 4, usize => 0, usize => 4, usize => chunk.len()); // Triangle strip
                }
            }
        }
    }
}

struct Pass<'a> {
    // Empty on a full pass. Partial rectangles are disjoint physical scissors.
    dirty: &'a [PixelRect],
    command: Id,
    texture: Id,
    size: [f32; 2],
    clear: Color,
}

// The layer may return a texture in any order. Accumulate missed changes
// per resource, never retaining a drawable. Unknown or evicted keys start
// with a full copy. A full update also invalidates all other keys.
#[derive(Default)]
struct DamageHistory(Vec<(u32, Option<u32>, Vec<PixelRect>)>);

impl DamageHistory {
    fn repair(
        &mut self,
        key: u32,
        seed: Option<u32>,
        full: PixelRect,
        changed: &[PixelRect],
    ) -> Vec<PixelRect> {
        if changed == [full] {
            self.0.clear();
        }
        let mut repair = self
            .0
            .iter()
            .position(|(id, _, _)| *id == key)
            .map(|i| self.0.remove(i))
            .filter(|(_, expected, _)| *expected == seed)
            .map_or_else(|| vec![full], |(_, _, missed)| missed);
        for (_, _, missed) in &mut self.0 {
            for &r in changed {
                r.merge_into(missed);
            }
            // Bound history even for a drawable absent for a long time.
            if missed.len() > 64 {
                *missed = vec![full];
            }
        }
        // The compositor can hold an additional surface beyond the
        // in-flight limit. Keep a bounded LRU independent of slot count.
        if self.0.len() == COUNT + 1 {
            self.0.remove(0);
        }
        self.0
            .push((key, seed.map(|n| n.wrapping_add(1)), Vec::new()));
        for &r in changed {
            r.merge_into(&mut repair);
        }
        repair
    }
}

fn blit_regions(command: Id, source: Id, dest: Id, rects: &[PixelRect]) -> Option<()> {
    #[derive(Clone, Copy)]
    #[repr(C)]
    struct Triple(usize, usize, usize);
    unsafe {
        let blit = msg_id(command, sel("blitCommandEncoder"));
        if blit.is_null() {
            return None;
        }
        for r in rects {
            let origin = Triple(r.x as usize, r.y as usize, 0);
            let size = Triple(r.width as usize, r.height as usize, 1);
            send!(blit,"copyFromTexture:sourceSlice:sourceLevel:sourceOrigin:sourceSize:toTexture:destinationSlice:destinationLevel:destinationOrigin:",(),
                Id => source, usize => 0, usize => 0, Triple => origin, Triple => size,
                Id => dest, usize => 0, usize => 0, Triple => origin);
        }
        msg_void(blit, sel("endEncoding"));
    }
    Some(())
}

#[derive(Default)]
struct Uploads {
    slots: [Option<Owned>; COUNT],
    history: DamageHistory,
}

// Drawables rotate and have undefined initial contents. Keep a GPU-owned
// target on the same command queue, then blit it to the next drawable.
struct Backing {
    target: Owned,
    size: [u32; 2],
    // Present only when CPU-rendered pixels are the source.
    rgba: Option<Uploads>,
    drawables: DamageHistory,
}

impl Backing {
    fn new(device: Id, width: u32, height: u32, software: bool) -> Option<Self> {
        unsafe {
            let desc = send!(
                cls("MTLTextureDescriptor"), "texture2DDescriptorWithPixelFormat:width:height:mipmapped:", Id,
                usize => BGRA8, usize => width as usize, usize => height as usize, Bool => NO);
            send!(desc, "setStorageMode:", (), usize => 2); // Private
            send!(desc, "setUsage:", (), usize => 4); // RenderTarget
            let target = Owned::new(send!(device,"newTextureWithDescriptor:", Id, Id => desc))?;
            Some(Self {
                drawables: DamageHistory::default(),
                rgba: software.then(Uploads::default),
                target,
                size: [width, height],
            })
        }
    }
}

#[derive(Default, Clone, Copy)]
pub(super) struct PresentTimes {
    pub acquire: u128,
    pub encode: u128,
    /// Explicit GPU wait time (zero for asynchronous presentation).
    pub wait: u128,
    pub present: u128,
    pub commit: u128,
    pub pixels: u64,
}

pub(super) struct MetalRenderer {
    pub(super) times: PresentTimes,
    backing: Option<Backing>,
    device: Owned,
    queue: Owned,
    pipelines: Pipelines,
    layer: Owned,
    frames: [Frame; COUNT],
    flights: Arc<Flights>,
    link: Option<Owned>,
    legacy: Option<legacy::Pending>,
    acquired: Option<legacy::Drawable>,
    geometry: Option<([u32; 2], f32)>,
    images: ImageCache,
    /// The backdrop of the layered frame being prepared, drawn under the foreground texture.
    backdrop: Vec<Backdrop>,
    /// Uploaded backdrop pictures by texture id, newest last.
    pictures: Vec<(u64, Owned)>,
    /// Compiled shader scenes by id; `None` is a program Metal rejected.
    programs: Vec<(&'static str, Option<Owned>)>,
    /// The last frame a shader scene rendered, redrawn only when its inputs change.
    scene_frame: Option<SceneFrame>,
}

/// What the scene texture currently shows.
struct SceneFrame {
    id: &'static str,
    texture: Owned,
    width: u32,
    height: u32,
    time: f32,
}

/// One backdrop call of a layered frame, in physical-independent window coordinates.
enum Backdrop {
    Fill(Rect, CornerRadii, Color),
    Image {
        texture: u64,
        mapping: Rect,
        rect: Rect,
        radii: CornerRadii,
        opacity: f32,
    },
    Scene {
        id: &'static str,
        rect: Rect,
        time: f32,
    },
}

impl crate::paint::BackdropSink for MetalRenderer {
    fn begin(&mut self) {
        self.backdrop.clear();
    }

    fn fill(&mut self, rect: Rect, radii: CornerRadii, color: Color) {
        self.backdrop.push(Backdrop::Fill(rect, radii, color));
    }

    fn image(
        &mut self,
        data: &crate::scene::ImageData,
        mapping: Rect,
        rect: Rect,
        radii: CornerRadii,
        opacity: f32,
    ) {
        let id = data.texture_id().0;
        if !self.pictures.iter().any(|(k, _)| *k == id) {
            // Only a few pictures stay resident: an animated backdrop sends a new one per scene
            // frame. Never drop one this frame still draws, or the whole frame falls back.
            if self.pictures.len() >= 3 {
                let unused = self.pictures.iter().position(|(kept, _)| {
                    !self
                        .backdrop
                        .iter()
                        .any(|op| matches!(op, Backdrop::Image { texture, .. } if texture == kept))
                });
                if let Some(at) = unused {
                    self.pictures.remove(at);
                }
            }
            if let Some(tex) = rgba_texture(self.device.0, data.width(), data.height(), data.rgba())
            {
                self.pictures.push((id, tex));
            }
        }
        self.backdrop.push(Backdrop::Image {
            texture: id,
            mapping,
            rect,
            radii,
            opacity,
        });
    }

    fn scene(&mut self, scene: &crate::paint::GpuScene, rect: Rect, time: f32) -> bool {
        if !self.programs.iter().any(|(id, _)| *id == scene.id) {
            let program = scene_pipeline(self.device.0, scene.msl);
            self.programs.push((scene.id, program));
        }
        let ready = self
            .programs
            .iter()
            .any(|(id, p)| *id == scene.id && p.is_some());
        if ready {
            self.backdrop.push(Backdrop::Scene {
                id: scene.id,
                rect,
                time,
            });
        }
        ready
    }
}

impl MetalRenderer {
    // Safety: view is a live NSView owned by the calling main thread.
    pub(super) unsafe fn attach(view: Id) -> Option<Self> {
        if std::env::var("RUSTY_GUI_RENDERER").as_deref() == Ok("cpu") {
            return None;
        }
        unsafe {
            let device = Owned::new(MTLCreateSystemDefaultDevice())?;
            let queue = Owned::new(msg_id(device.0, sel("newCommandQueue")))?;
            let pipelines = Pipelines::new(device.0)?;
            let layer = Owned::new(msg_id(cls("CAMetalLayer"), sel("new")))?;
            msg_void_id(layer.0, sel("setDevice:"), device.0);
            send!(layer.0, "setPixelFormat:", (), usize => BGRA8);
            msg_void_bool(layer.0, sel("setFramebufferOnly:"), NO);
            msg_void_bool(layer.0, sel("setPresentsWithTransaction:"), NO);
            msg_void_bool(layer.0, sel("setDisplaySyncEnabled:"), YES);
            send!(layer.0,"setMaximumDrawableCount:",(),usize => COUNT);
            msg_void_bool(layer.0, sel("setOpaque:"), NO);
            msg_void_bool(layer.0, sel("setHidden:"), YES);
            // Keep AppKit's own backing layer intact for CoreGraphics fallback.
            msg_void_bool(view, sel("setWantsLayer:"), YES);
            let parent = msg_id(view, sel("layer"));
            if parent.is_null() {
                return None;
            }
            msg_void_id(parent, sel("addSublayer:"), layer.0);
            // Available from macOS 14. Let Core Animation own drawable
            // availability and the display deadline together. The class is
            // missing on older systems, and messaging nil gives no link.
            let link = if super::macos::FramePacing::forced().is_some() {
                None
            } else {
                Owned::new(send!(msg_id(cls("CAMetalDisplayLink"),sel("alloc")),
                    "initWithMetalLayer:",Id, Id => layer.0))
            };
            if let Some(link) = &link {
                msg_void_bool(link.0, sel("setPaused:"), YES);
                msg_void_id(link.0, sel("setDelegate:"), view);
                super::macos::add_display_link(link.0);
            }
            Some(Self {
                flights: Arc::default(),
                link,
                legacy: None,
                acquired: None,
                geometry: None,
                device,
                queue,
                pipelines,
                layer,
                backing: None,
                times: PresentTimes::default(),
                frames: Default::default(),
                images: ImageCache::default(),
                backdrop: Vec::new(),
                pictures: Vec::new(),
                programs: Vec::new(),
                scene_frame: None,
            })
        }
    }

    pub(super) fn display_link(&self) -> Option<Id> {
        self.link.as_ref().map(|l| l.0)
    }

    pub(super) fn request_drawable(&mut self, view: Id) {
        if self.link.is_none() && self.legacy.is_none() && self.geometry.is_some() && self.ready() {
            self.legacy = legacy::acquire(self.layer.0, view);
        }
    }

    // Old systems have no update object. Return immediately on a miss.
    pub(super) fn can_draw(&mut self, view: Id, update: Id) -> bool {
        if !self.ready() {
            return false;
        }
        if self.link.is_some() {
            return !update.is_null();
        }
        if let Some(pending) = &self.legacy {
            match pending.take() {
                Ok(drawable) => {
                    self.legacy = None;
                    self.acquired = Some(drawable);
                    return true;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => return false,
                Err(_) => self.legacy = None,
            }
        }
        self.request_drawable(view);
        false
    }

    pub(super) fn release_drawable(&mut self) {
        self.acquired = None;
    }

    pub(super) fn invalidate(&mut self) {
        self.legacy = None;
        self.acquired = None;
        self.backing = None;
        self.scene_frame = None;
    }

    pub(super) fn failed(&self) -> bool {
        self.flights.take_error()
    }

    pub(super) fn ready(&self) -> bool {
        self.flights.available().is_some()
    }

    // Changes precede requesting a display update. On a resize an update
    // already in progress can still have the old dimensions.
    pub(super) fn configure(&mut self, rect: NSRect, pixmap: &Pixmap) -> bool {
        let (w, h, scale) = (pixmap.width, pixmap.height, pixmap.scale_factor);
        let geometry = ([w, h], scale);
        if self.geometry == Some(geometry) {
            return false;
        }
        self.geometry = Some(geometry);
        self.invalidate();
        unsafe {
            let transaction = cls("CATransaction");
            msg_void(transaction, sel("begin"));
            msg_void_bool(transaction, sel("setDisableActions:"), YES);
            let layer = self.layer.0;
            send!(layer, "setFrame:", (), NSRect => rect);
            send!(layer, "setContentsScale:", (), f64 => f64::from(scale));
            send!(layer, "setDrawableSize:", (), NSSize => NSSize{width:f64::from(w), height:f64::from(h)});
            msg_void(transaction, sel("commit"));
        }
        true
    }

    /// Upload only changed foreground pixels. A changed backdrop needs a full
    /// composite, even when no foreground pixels changed.
    pub(super) fn present(
        &mut self,
        scene: Option<&Scene>,
        pixmap: &Pixmap,
        update: Id,
        rects: &[PixelRect],
        backdrop_changed: Option<bool>,
    ) -> bool {
        // If a primitive required software rendering, keep using the same
        // upload texture on partial frames. Retry native drawing on a full
        // invalidation. Mixing the two rasterizers mid-scene creates seams.
        if scene.is_some()
            && self.backing.as_ref().is_some_and(|b| b.rgba.is_some())
            && !rects
                .iter()
                .any(|r| r.width == pixmap.width && r.height == pixmap.height)
        {
            return false;
        }
        // Native resize and fallback switches must not acquire implicit animations.
        unsafe {
            let transaction = cls("CATransaction");
            msg_void(transaction, sel("begin"));
            msg_void_bool(transaction, sel("setDisableActions:"), YES);
            let ok = self
                .submit(scene, pixmap, update, rects, backdrop_changed)
                .is_some();
            if !ok {
                self.backing = None;
                self.scene_frame = None;
            }
            msg_void_bool(self.layer.0, sel("setHidden:"), if ok { NO } else { YES });
            msg_void(transaction, sel("commit"));
            ok
        }
    }

    fn submit(
        &mut self,
        scene: Option<&Scene>,
        pixmap: &Pixmap,
        update: Id,
        rects: &[PixelRect],
        backdrop_changed: Option<bool>,
    ) -> Option<()> {
        self.times = PresentTimes::default();
        let start = (super::frame_stats::level() > 0).then(Instant::now);
        let (w, h) = (pixmap.width, pixmap.height);
        if w == 0 || h == 0 || w > 8192 || h > 8192 {
            return None;
        }
        let size = [w as f32, h as f32];
        let scale = pixmap.scale_factor;
        let reset = self
            .backing
            .as_ref()
            .is_none_or(|b| b.size != [w, h] || b.rgba.is_some() != scene.is_none());
        if reset {
            self.backing = Some(Backing::new(self.device.0, w, h, scene.is_none())?);
        }
        let backing = self.backing.as_mut()?;
        let full = PixelRect {
            x: 0,
            y: 0,
            width: w,
            height: h,
        };
        let rects = if reset {
            std::slice::from_ref(&full)
        } else {
            rects
        };
        let dirty = if backdrop_changed == Some(true) || rects == [full] {
            &[][..]
        } else {
            rects
        };
        let slot = self.flights.available()?;
        let frame = &mut self.frames[slot];
        unsafe {
            // A shader scene to render into its texture before the frame composites it.
            let mut scene_job: Option<(Id, Id, [f32; 2], f32)> = None;
            let (list, clear) = if let Some(scene) = scene {
                (
                    frame.prepare(self.device.0, &mut self.images, scene, scale, size, dirty)?,
                    scene.background,
                )
            } else {
                let mut list = DrawList::default();
                let screen = [0., 0., size[0], size[1]];
                if backdrop_changed.is_some() {
                    // The backdrop first, then the foreground texture over it.
                    let mut used_scene = false;
                    for op in &self.backdrop {
                        let mut i = Instance {
                            clip: screen,
                            ..Default::default()
                        };
                        match op {
                            Backdrop::Fill(rect, radii, fill) => {
                                i.bounds = bounds(*rect, Point::ZERO, scale);
                                i.radii = corners(*radii, scale);
                                i.fill = color(*fill);
                                list.push(Kind::Quad, i);
                            }
                            Backdrop::Image {
                                texture,
                                mapping,
                                rect,
                                radii,
                                opacity,
                            } => {
                                let (_, tex) = self.pictures.iter().find(|(k, _)| k == texture)?;
                                i.bounds = bounds(*rect, Point::ZERO, scale);
                                i.radii = corners(*radii, scale);
                                i.fill = [1., 1., 1., *opacity];
                                i.uv = [
                                    (rect.x - mapping.x) / mapping.width,
                                    (rect.y - mapping.y) / mapping.height,
                                    (rect.right() - mapping.x) / mapping.width,
                                    (rect.bottom() - mapping.y) / mapping.height,
                                ];
                                list.image(tex.0, i);
                            }
                            Backdrop::Scene { id, rect, time } => {
                                // A draw list borrows the sole scene texture until encoding.
                                // Replacing it here would invalidate the earlier image.
                                if used_scene {
                                    return None;
                                }
                                used_scene = true;
                                let (tw, th) = (
                                    (rect.width * scale).round() as u32,
                                    (rect.height * scale).round() as u32,
                                );
                                let program = self
                                    .programs
                                    .iter()
                                    .find(|(k, _)| k == id)
                                    .and_then(|(_, p)| p.as_ref())
                                    .map(|p| p.0)?;
                                let current = matches!(
                                    &self.scene_frame,
                                    Some(f) if f.id == *id && (f.width, f.height) == (tw, th)
                                );
                                if !current {
                                    let texture = scene_texture(self.device.0, tw, th)?;
                                    self.scene_frame = Some(SceneFrame {
                                        id,
                                        texture,
                                        width: tw,
                                        height: th,
                                        time: f32::NAN,
                                    });
                                }
                                let frame_texture = self.scene_frame.as_mut()?;
                                if frame_texture.time.to_bits() != time.to_bits() {
                                    frame_texture.time = *time;
                                    scene_job = Some((
                                        program,
                                        frame_texture.texture.0,
                                        [tw as f32, th as f32],
                                        *time,
                                    ));
                                }
                                i.bounds = bounds(*rect, Point::ZERO, scale);
                                i.params[3] = 1.;
                                i.fill = [1.; 4];
                                i.uv = [0., 0., 1., 1.];
                                list.image(frame_texture.texture.0, i);
                            }
                        }
                    }
                }
                let uploads = backing.rgba.as_mut()?;
                if uploads.slots[slot].is_none() {
                    uploads.slots[slot] = Some(texture(self.device.0, RGBA8, w, h)?);
                }
                let tex = uploads.slots[slot].as_ref()?.0;
                for r in uploads.history.repair(slot as u32, None, full, rects) {
                    upload(
                        tex,
                        DirtyRect {
                            x: r.x,
                            y: r.y,
                            width: r.width,
                            height: r.height,
                        },
                        &pixmap.data,
                        w as usize * 4,
                        4,
                    )?;
                }
                list.image(
                    tex,
                    Instance {
                        bounds: screen,
                        clip: screen,
                        fill: [1.; 4],
                        uv: [0., 0., 1., 1.],
                        ..Default::default()
                    },
                );
                (list, Color::TRANSPARENT)
            };

            let command = msg_id(self.queue.0, sel("commandBuffer"));
            if command.is_null() {
                return None;
            }
            if let Some((program, target, target_size, time)) = scene_job {
                encode_scene(command, program, target, target_size, time)?;
            }
            self.pipelines.encode(
                Pass {
                    command,
                    texture: backing.target.0,
                    dirty,
                    size,
                    clear,
                },
                frame,
                &list,
            )?;
            let acquire = start.map(|_| Instant::now());
            let drawable = match &self.acquired {
                Some(drawable) => drawable.0.0,
                None => msg_id(update, sel("drawable")),
            };
            let dest = msg_id(drawable, sel("texture"));
            self.times.acquire = acquire.map_or(0, |t| t.elapsed().as_micros());
            if dest.is_null()
                || send!(dest, "width", usize) != w as usize
                || send!(dest, "height", usize) != h as usize
            {
                return None;
            }
            // drawableID counts presentations, not storage. A surface
            // normally advances its seed once per write. Rebuild on a
            // missing surface, recycled ID or unexpected seed change.
            let surface = msg_id(dest, sel("iosurface"));
            let repairs = if surface.is_null() {
                backing.drawables = DamageHistory::default();
                vec![full]
            } else {
                let changed = if dirty.is_empty() {
                    std::slice::from_ref(&full)
                } else {
                    dirty
                };
                backing.drawables.repair(
                    IOSurfaceGetID(surface),
                    Some(IOSurfaceGetSeed(surface)),
                    full,
                    changed,
                )
            };
            blit_regions(command, backing.target.0, dest, &repairs)?;

            self.flights.track(command, slot);
            if let Some(start) = start {
                self.times.pixels = repairs.iter().map(PixelRect::area).sum();
                self.times.encode = start.elapsed().as_micros() - self.times.acquire;
            }
            let present = start.map(|_| Instant::now());
            msg_void_id(command, sel("presentDrawable:"), drawable);
            self.times.present = present.map_or(0, |t| t.elapsed().as_micros());
            let commit = start.map(|_| Instant::now());
            msg_void(command, sel("commit"));
            self.times.commit = commit.map_or(0, |t| t.elapsed().as_micros());
        }

        Some(())
    }
}
impl Drop for MetalRenderer {
    fn drop(&mut self) {
        if let Some(link) = self.display_link() {
            unsafe {
                msg_void(link, sel("invalidate"));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::{align_of, offset_of, size_of};

    #[test]
    fn rotated_damage_catches_up_after_skips_resize_and_eviction() {
        let mut history = DamageHistory::default();
        for width in [96, 48, 96] {
            let full = PixelRect {
                x: 0,
                y: 0,
                width,
                height: 4,
            };
            let mut current = vec![0u8; width as usize * 4];
            let mut slots = vec![current.clone(); 5];
            for (n, index) in [0, 1, 2, 0, 2, 1, 3, 4, 2, 1, 0].into_iter().enumerate() {
                let r = PixelRect {
                    x: n as u32 * 2,
                    y: 1,
                    width: 2,
                    height: 1,
                };
                current[width as usize + n * 2..width as usize + n * 2 + 2].fill(n as u8 + 1);
                let changed = if n == 0 { full } else { r };
                let repairs = history.repair(index as u32, None, full, &[changed]);
                if n < 3 {
                    assert_eq!(repairs, [full]);
                }
                if (3..6).contains(&n) {
                    assert!(repairs.iter().map(PixelRect::area).sum::<u64>() < full.area());
                }
                for r in repairs {
                    for y in r.y..r.y + r.height {
                        let start = (y * width + r.x) as usize;
                        let range = start..start + r.width as usize;
                        slots[index][range.clone()].copy_from_slice(&current[range]);
                    }
                }
                assert_eq!(slots[index], current);
            }
        }
    }

    #[test]
    fn recycled_or_purged_surface_needs_a_full_copy() {
        let mut history = DamageHistory::default();
        let full = PixelRect {
            x: 0,
            y: 0,
            width: 50,
            height: 50,
        };
        let edit = PixelRect {
            x: 0,
            y: 0,
            width: 2,
            height: 3,
        };
        for (seed, expected) in [(0, full), (1, edit), (3, full), (0, full), (1, edit)] {
            assert_eq!(history.repair(5, Some(seed), full, &[edit]), [expected]);
        }
    }

    #[test]
    fn busy_slots_skip_until_completion_even_out_of_order() {
        let flights = Flights::default();
        let a = flights.available().unwrap_or_else(|| panic!("no slot"));
        flights.submit(a);
        let b = flights
            .available()
            .unwrap_or_else(|| panic!("no second slot"));
        flights.submit(b);
        let c = flights
            .available()
            .unwrap_or_else(|| panic!("no third slot"));
        flights.submit(c);
        assert_eq!(flights.available(), None);
        flights.complete(b, false);
        assert_eq!(flights.available(), Some(b));
        flights.complete(a, true);
        assert!(flights.take_error());
        assert!(!flights.take_error());
    }

    #[test]
    fn shared_instance_matches_msl_float4_layout() {
        assert_eq!(align_of::<Instance>(), 16);
        assert_eq!(size_of::<Instance>(), 112);
        assert_eq!(offset_of!(Instance, bounds), 0);
        assert_eq!(offset_of!(Instance, radii), 16);
        assert_eq!(offset_of!(Instance, fill), 32);
        assert_eq!(offset_of!(Instance, border), 48);
        assert_eq!(offset_of!(Instance, clip), 64);
        assert_eq!(offset_of!(Instance, params), 80);
        assert_eq!(offset_of!(Instance, uv), 96);
    }

    #[test]
    fn a_shader_scene_renders_bottom_left_origin_pixels_and_bad_source_is_rejected()
    -> Result<(), &'static str> {
        unsafe {
            let _pool = Owned::new(msg_id(cls("NSAutoreleasePool"), sel("new"))).ok_or("pool")?;
            let Some(device) = Owned::new(MTLCreateSystemDefaultDevice()) else {
                eprintln!("Metal device unavailable, skipping GPU test");
                return Ok(());
            };
            assert!(scene_pipeline(device.0, "this is not metal").is_none());
            let program = scene_pipeline(
                device.0,
                "float3 scene_pixel(float2 frag, float2 size, float time) \
                 { return float3(frag.x / size.x, frag.y / size.y, time); }",
            )
            .ok_or("scene program")?;
            let queue = Owned::new(msg_id(device.0, sel("newCommandQueue"))).ok_or("queue")?;
            let desc = send!(
                cls("MTLTextureDescriptor"), "texture2DDescriptorWithPixelFormat:width:height:mipmapped:", Id,
                usize => BGRA8, usize => 8, usize => 4, Bool => NO);
            cpu_accessible(desc);
            send!(desc, "setUsage:", (), usize => 5);
            let target = Owned::new(send!(device.0, "newTextureWithDescriptor:", Id, Id => desc))
                .ok_or("target")?;
            let command = msg_id(queue.0, sel("commandBuffer"));
            encode_scene(command, program.0, target.0, [8., 4.], 0.5).ok_or("encode")?;
            if send!(target.0, "storageMode", usize) == 1 {
                let blit = msg_id(command, sel("blitCommandEncoder"));
                msg_void_id(blit, sel("synchronizeResource:"), target.0);
                msg_void(blit, sel("endEncoding"));
            }
            msg_void(command, sel("commit"));
            msg_void(command, sel("waitUntilCompleted"));
            assert_eq!(send!(command, "status", usize), 4);
            let mut bytes = [0u8; 8 * 4 * 4];
            send!(
                target.0, "getBytes:bytesPerRow:fromRegion:mipmapLevel:", (),
                *mut u8 => bytes.as_mut_ptr(), usize => 32,
                Region => Region { origin: [0, 0, 0], size: [8, 4, 1] }, usize => 0);
            let px = |x: usize, y: usize| {
                let o = y * 32 + x * 4;
                [bytes[o + 2], bytes[o + 1], bytes[o], bytes[o + 3]] // r g b a from BGRA
            };
            // Top-left pixel: x centre 0.5/8, y centre 3.5/4 (the origin is the bottom left).
            assert_eq!(px(0, 0), [16, 223, 128, 255]);
            assert_eq!(px(7, 3), [239, 32, 128, 255]);
        }
        Ok(())
    }

    #[test]
    fn offscreen_metal_renders_clipped_instances_and_coverage() -> Result<(), &'static str> {
        use crate::FontWeight;
        use crate::scene::{ImageData, ImagePrim, Quad, SceneBuilder, Shadow, TextRun};
        use std::sync::Arc;
        unsafe {
            let _pool = Owned::new(msg_id(cls("NSAutoreleasePool"), sel("new"))).ok_or("pool")?;
            let Some(device) = Owned::new(MTLCreateSystemDefaultDevice()) else {
                eprintln!("Metal device unavailable, skipping GPU test");
                return Ok(());
            };
            let device = device.0;
            let pipelines = Pipelines::new(device).ok_or("Metal shader or pipeline compilation")?;
            let queue = Owned::new(msg_id(device, sel("newCommandQueue"))).ok_or("queue")?;
            let desc = send!(
                cls("MTLTextureDescriptor"), "texture2DDescriptorWithPixelFormat:width:height:mipmapped:", Id,
                usize => BGRA8, usize => 64, usize => 64, Bool => NO);
            cpu_accessible(desc);
            send!(desc, "setUsage:", (), usize => 4);
            let output = Owned::new(send!(device, "newTextureWithDescriptor:", Id, Id => desc))
                .ok_or("target")?;
            let mut scene = SceneBuilder::with_background(Color::WHITE);
            scene.with_clip(Rect::new(0., 0., 24., 32.), |s| {
                s.quad(Quad::new(
                    Rect::new(0., 0., 32., 32.),
                    CornerRadii::all(4.),
                    Color::rgb(255, 0, 0),
                    Color::rgb(0, 0, 255),
                    2.,
                ));
                s.quad(Quad::filled(
                    Rect::new(8., 8., 4., 4.),
                    CornerRadii::ZERO,
                    Color::rgba(0, 0, 255, 128),
                ));
            });
            scene.shadow(Shadow::custom(
                Rect::new(48., 8., 8., 8.),
                CornerRadii::all(2.),
                Point::ZERO,
                4.,
                0.,
                Color::rgb(0, 0, 0),
            ));
            scene.image(ImagePrim::new(
                Rect::new(48., 48., 8., 8.),
                CornerRadii::ZERO,
                1.,
                Arc::new(ImageData::from_solid(2, 2, Color::rgb(0, 255, 0))),
            ));
            let edge = ImageData::new(2, 1, vec![255, 0, 0, 255, 0, 255, 0, 0]).ok_or("edge")?;
            scene.with_clip(Rect::new(40., 32., 14., 12.), |b| {
                b.image(ImagePrim::new(
                    Rect::new(40., 32., 16., 12.),
                    CornerRadii::all(5.),
                    0.75,
                    Arc::new(edge),
                ));
            });
            if font::has_system_truetype() {
                scene.text(TextRun::new(
                    "AA",
                    Point::new(0., 32.),
                    16.,
                    FontWeight::Regular,
                    Color::rgb(0, 0, 0),
                ));
            }
            let scene = scene.finish();
            let mut frame = Frame::default();
            let size = [64., 64.];
            let mut cache = ImageCache::default();
            let list = frame
                .prepare(device, &mut cache, &scene, 1., size, &[])
                .ok_or("prepare")?;
            let command = msg_id(queue.0, sel("commandBuffer"));
            pipelines
                .encode(
                    Pass {
                        command,
                        dirty: &[],
                        texture: output.0,
                        size,
                        clear: scene.background,
                    },
                    &frame,
                    &list,
                )
                .ok_or("encode")?;
            if send!(output.0, "storageMode", usize) == 1 {
                let blit = msg_id(command, sel("blitCommandEncoder"));
                msg_void_id(blit, sel("synchronizeResource:"), output.0);
                msg_void(blit, sel("endEncoding"));
            }
            msg_void(command, sel("commit"));
            msg_void(command, sel("waitUntilCompleted"));
            assert_eq!(send!(command, "status", usize), 4);
            let mut bytes = [0u8; 64 * 64 * 4];
            send!(
                output.0, "getBytes:bytesPerRow:fromRegion:mipmapLevel:", (),
                *mut u8 => bytes.as_mut_ptr(), usize => 256,
                Region => Region { origin: [0, 0, 0], size: [64, 64, 1] }, usize => 0);
            let pixel = |x: usize, y: usize| &bytes[y * 256 + x * 4..y * 256 + x * 4 + 4];
            // Compare every pixel of the media and shadow region, including the
            // rounded alpha edge. Allow one UNORM rounding per blend and coverage.
            let mut cpu = Pixmap::new(64, 64, 1.);
            crate::renderer::CpuRenderer::replay_to_canvas(&scene, &mut cpu.canvas());
            for y in 0..64 {
                for x in 40..64 {
                    let c = cpu.pixel(x as u32, y as u32);
                    let gpu = pixel(x, y);
                    assert!(
                        gpu.iter()
                            .zip([c.b, c.g, c.r, c.a])
                            .all(|(&v, e)| v.abs_diff(e) <= 2),
                        "({x},{y}): {gpu:?} vs {c:?}"
                    );
                }
            }
            assert_eq!(pixel(16, 16), [0, 0, 255, 255]);
            assert_eq!(pixel(1, 16), [255, 0, 0, 255]);
            assert_eq!(pixel(0, 0), [255; 4]);
            assert_eq!(pixel(24, 16), [255; 4]);
            assert_eq!(pixel(9, 9), [128, 0, 127, 255]);
            assert_eq!(pixel(50, 50), [0, 255, 0, 255]);
            assert!((1..255).contains(&pixel(46, 12)[0]));
            if font::has_system_truetype() {
                assert_eq!(frame.atlas.stats().hits, 1);
                assert!((32..64).any(|y| (0..32).any(|x| pixel(x, y)[0] < 128)));
            }
            Ok(())
        }
    }

    #[test]
    fn incremental_metal_matches_full_after_movement_and_removal() -> Result<(), &'static str> {
        use crate::renderer::{PhysicalSize, damage_pixel_rects};
        use crate::scene::{DamageTracker, Quad, SceneBuilder};
        unsafe {
            let _pool = Owned::new(msg_id(cls("NSAutoreleasePool"), sel("new"))).ok_or("pool")?;
            let Some(device) = Owned::new(MTLCreateSystemDefaultDevice()) else {
                eprintln!("Metal unavailable");
                return Ok(());
            };
            let device = device.0;
            let queue = Owned::new(msg_id(device, sel("newCommandQueue"))).ok_or("queue")?;
            let pipelines = Pipelines::new(device).ok_or("pipelines")?;
            let target = || {
                let desc = send!(
                    cls("MTLTextureDescriptor"), "texture2DDescriptorWithPixelFormat:width:height:mipmapped:", Id,
                    usize => BGRA8, usize => 192, usize => 128, Bool => NO);
                cpu_accessible(desc);
                send!(desc, "setUsage:", (), usize => 4);
                Owned::new(send!(device, "newTextureWithDescriptor:", Id, Id => desc))
                    .ok_or("target")
            };
            let partial = target()?;
            let reference = target()?;
            let rotated = [target()?, target()?, target()?, target()?];
            let mut history = DamageHistory::default();
            let flights = Arc::new(Flights::default());
            let full = PixelRect {
                x: 0,
                y: 0,
                width: 192,
                height: 128,
            };
            let mut frame = Frame::default();
            let mut cache = ImageCache::default();
            let mut tracker = DamageTracker::new();
            for (i, index) in [0, 1, 2, 3, 1, 0, 2, 3, 1, 0].into_iter().enumerate() {
                let mut b = SceneBuilder::with_background(Color::rgba(20, 30, 120, 90));
                b.quad(Quad::filled(
                    Rect::new(20., 20., 60., 20.),
                    CornerRadii::all(3.),
                    Color::WHITE,
                ));
                if i % 2 == 0 {
                    b.quad(Quad::filled(
                        Rect::new(2., 1., 2., 12.),
                        CornerRadii::ZERO,
                        Color::BLACK,
                    ));
                }
                b.quad(Quad::filled(
                    Rect::new(55. + i as f32 * 3.5, 30., 14., 12.),
                    CornerRadii::all(4.),
                    Color::rgba(120, 20, 35, 128),
                ));
                let scene = b.finish();
                let rects =
                    damage_pixel_rects(&tracker.compute(&scene), 2., PhysicalSize::new(192, 128));
                let mut render =
                    |texture: Id, dirty: &[PixelRect]| -> Result<Vec<u8>, &'static str> {
                        let size = [192., 128.];
                        let list = frame
                            .prepare(device, &mut cache, &scene, 2., size, dirty)
                            .ok_or("prepare")?;
                        let command = msg_id(queue.0, sel("commandBuffer"));
                        pipelines
                            .encode(
                                Pass {
                                    command,
                                    texture,
                                    size,
                                    dirty,
                                    clear: scene.background,
                                },
                                &frame,
                                &list,
                            )
                            .ok_or("encode")?;
                        let texture = if texture == partial.0 {
                            let repair = history.repair(index as u32, None, full, &rects);
                            if i >= rotated.len() {
                                assert_ne!(repair, [full]);
                            }
                            let dest = rotated[index].0;
                            blit_regions(command, texture, dest, &repair).ok_or("rotation")?;
                            dest
                        } else {
                            texture
                        };
                        flights.track(command, 0);
                        if send!(texture, "storageMode", usize) == 1 {
                            let blit = msg_id(command, sel("blitCommandEncoder"));
                            msg_void_id(blit, sel("synchronizeResource:"), texture);
                            msg_void(blit, sel("endEncoding"));
                        }
                        msg_void(command, sel("commit"));
                        msg_void(command, sel("waitUntilCompleted"));
                        assert_eq!(flights.available(), Some(0));
                        assert!(!flights.take_error());
                        assert_eq!(send!(command, "status", usize), 4);
                        let mut pixels = vec![0u8; 192 * 128 * 4];
                        send!(texture,"getBytes:bytesPerRow:fromRegion:mipmapLevel:",(),
                      *mut u8 => pixels.as_mut_ptr(),usize => 192*4,
                      Region => Region{origin:[0,0,0],size:[192,128,1]},usize => 0);
                        Ok(pixels)
                    };
                let got = render(partial.0, if i == 0 { &[] } else { &rects })?;
                let want = render(reference.0, &[])?;
                assert_eq!(
                    got.iter().zip(want).position(|(a, b)| *a != b),
                    None,
                    "frame {i}"
                );
            }
            Ok(())
        }
    }

    #[test]
    fn fallback_text_stays_on_the_gpu_and_textures_are_cached() -> Result<(), &'static str> {
        use crate::FontWeight;
        use crate::scene::{SceneBuilder, TextRun};
        unsafe {
            let _pool = Owned::new(msg_id(cls("NSAutoreleasePool"), sel("new"))).ok_or("pool")?;
            let Some(device) = Owned::new(MTLCreateSystemDefaultDevice()) else {
                return Ok(());
            };
            if !font::has_system_truetype() {
                return Ok(());
            }
            let mut b = SceneBuilder::with_background(Color::WHITE);
            b.text(TextRun::new(
                "Rocket \u{1F680} \u{4E16}\u{754C}",
                Point::new(4., 4.),
                20.,
                FontWeight::Regular,
                Color::rgb(0, 0, 0),
            ));
            let scene = b.finish();
            assert!(font::needs_fallback("\u{1F680}"));
            let mut frame = Frame::default();
            let mut cache = ImageCache::default();
            let first = frame
                .prepare(device.0, &mut cache, &scene, 2., [400., 100.], &[])
                .ok_or("fallback text must not decline the frame")?;
            assert!(
                first
                    .batches
                    .iter()
                    .any(|b| matches!(b.kind, Kind::Image(_)))
            );
            let second = frame
                .prepare(device.0, &mut cache, &scene, 2., [400., 100.], &[])
                .ok_or("second prepare")?;
            assert!(
                second.cache_hits > 0,
                "unchanged bitmaps must not be re-uploaded"
            );
            Ok(())
        }
    }
}
