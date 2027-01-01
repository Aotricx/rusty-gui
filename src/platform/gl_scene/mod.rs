//! Only the opaque backdrop crosses back into the existing GDI/X11 compositor.
//! Each UI thread owns a private context and reuses its programs and textures.
//! SAFETY throughout: GL entry points have the signatures in the desktop API,
//! and are called only with their creating context current. Sizes of transfers
//! are checked against the actual tightly packed RGBA slices.
use crate::paint::GlScene;
use std::{
    cell::RefCell,
    ffi::{CStr, CString, c_char, c_void},
    ptr,
};
#[cfg_attr(windows, path = "wgl.rs")]
#[cfg_attr(target_os = "linux", path = "egl.rs")]
mod device;
pub(crate) mod scene3d;
use device::Context;

fn valid_proc(p: *mut c_void) -> bool {
    // Some WGL drivers return a small integer or -1 for an unsupported function.
    (p as usize) > 3 && (p as usize) != usize::MAX
}
fn hardware(renderer: &str) -> bool {
    let name = renderer.to_ascii_lowercase();
    !name.is_empty()
        && ![
            "llvmpipe",
            "softpipe",
            "swiftshader",
            "software",
            "gdi generic",
            "basic render",
            "swrast",
            "lavapipe",
        ]
        .iter()
        .any(|s| name.contains(s))
}
macro_rules! api {
    ($($name:ident($($arg:ty),*) $(-> $out:ty)?;)+)=>{
        #[allow(non_snake_case)]
        struct Gl { $($name:unsafe extern "system" fn($($arg),*) $(->$out)?,)+ }
        impl Gl{
            fn load(context:&Context)->Option<Self>{
                Some(Self{$($name:{
                    let name=CStr::from_bytes_with_nul(concat!("gl",stringify!($name),"\0").as_bytes()).ok()?;
                    let p=context.symbol(name);
                    if !valid_proc(p){return None;}
                    unsafe{std::mem::transmute::<*mut c_void,unsafe extern "system" fn($($arg),*) $(->$out)?>(p)}
                },)+})
            }
        }
    }
}
api! {
    GetString(u32)->*const c_char;
    GetError()->u32;
    GenBuffers(i32,*mut u32);
    BindBuffer(u32,u32);
    BufferData(u32,isize,*const c_void,u32);
    DeleteBuffers(i32,*const u32);
    GenRenderbuffers(i32,*mut u32);
    BindRenderbuffer(u32,u32);
    RenderbufferStorage(u32,u32,i32,i32);
    FramebufferRenderbuffer(u32,u32,u32,u32);
    VertexAttribPointer(u32,i32,u32,u8,i32,*const c_void);
    VertexAttribDivisor(u32,u32);
    EnableVertexAttribArray(u32);
    DisableVertexAttribArray(u32);
    VertexAttrib1f(u32,f32);
    Uniform4fv(i32,i32,*const f32);
    Enable(u32);
    Disable(u32);
    ColorMask(u8,u8,u8,u8);
    DepthMask(u8);
    DepthFunc(u32);
    ClearColor(f32,f32,f32,f32);
    Clear(u32);
    BlendFuncSeparate(u32,u32,u32,u32);
    DrawArraysInstanced(u32,i32,i32,i32);
    GenVertexArrays(i32,*mut u32);
    BindVertexArray(u32);
    GenFramebuffers(i32,*mut u32);
    BindFramebuffer(u32,u32);
    FramebufferTexture2D(u32,u32,u32,u32,i32);
    CheckFramebufferStatus(u32)->u32;
    GenTextures(i32,*mut u32);
    ActiveTexture(u32);
    BindTexture(u32,u32);
    TexParameteri(u32,u32,i32);
    TexImage2D(u32,i32,i32,i32,i32,i32,u32,u32,*const c_void);
    CreateProgram()->u32;
    CreateShader(u32)->u32;
    ShaderSource(u32,i32,*const *const c_char,*const i32);
    CompileShader(u32);
    AttachShader(u32,u32);
    DeleteShader(u32);
    LinkProgram(u32);
    GetProgramiv(u32,u32,*mut i32);
    DeleteProgram(u32);
    UseProgram(u32);
    GetUniformLocation(u32,*const c_char)->i32;
    Uniform1f(i32,f32);
    Uniform1i(i32,i32);
    Uniform2f(i32,f32,f32);
    Uniform4f(i32,f32,f32,f32,f32);
    Viewport(i32,i32,i32,i32);
    DrawArrays(u32,i32,i32);
    ReadPixels(i32,i32,i32,i32,u32,u32,*mut c_void);
}
const TEXTURE: u32 = 0x0de1;
const FRAMEBUFFER: u32 = 0x8d40;
const RGBA: u32 = 0x1908;
const UBYTE: u32 = 0x1401;
const VERTEX: &str = "#version 330 core
void main(){ vec2 v=vec2((gl_VertexID<<1)&2,gl_VertexID&2); gl_Position=vec4(v*2.-1.,0.,1.); }";
const HEADER: &str = "#version 330 core
#define constant const
#define float2 vec2
";
const COMPOSE: &str = include_str!("compose.glsl");
impl Gl {
    fn program(&self, body: &str) -> Option<u32> {
        self.link(VERTEX, &format!("{HEADER}{body}"))
    }
    fn link(&self, vertex: &str, fragment: &str) -> Option<u32> {
        let frag = CString::new(fragment).ok()?;
        let vert = CString::new(vertex).ok()?;
        unsafe {
            let program = (self.CreateProgram)();
            for (kind, text) in [(0x8b31, vert), (0x8b30, frag)] {
                let part = (self.CreateShader)(kind);
                (self.ShaderSource)(part, 1, &text.as_ptr(), ptr::null());
                (self.CompileShader)(part);
                (self.AttachShader)(program, part);
                (self.DeleteShader)(part);
            }
            (self.LinkProgram)(program);
            let mut ok = 0;
            (self.GetProgramiv)(program, 0x8b82, &mut ok);
            if ok == 0 {
                (self.DeleteProgram)(program);
                return None;
            }
            Some(program)
        }
    }
    fn location(&self, program: u32, name: &CStr) -> i32 {
        unsafe { (self.GetUniformLocation)(program, name.as_ptr()) }
    }
    fn draw(&self) {
        unsafe {
            (self.DrawArrays)(4, 0, 3);
        }
    }
}

thread_local! {
    static HOST: RefCell<Option<Host>>=RefCell::new(Host::new());
    #[cfg(test)]
    static ALLOW_SOFTWARE:std::cell::Cell<bool>=const {std::cell::Cell::new(false)};
}
#[cfg(test)]
pub(crate) fn allow_test_renderer() {
    ALLOW_SOFTWARE.set(true);
}

pub(crate) fn render(scene: &GlScene<'_>, pixels: &mut Vec<u8>) -> bool {
    let (w, h) = scene.size;
    if w == 0 || h == 0 || w > 8192 || h > 8192 || w * h > 16_777_216 {
        return false;
    }
    HOST.with_borrow_mut(|slot| {
        let Some(host) = slot else {
            return false;
        };
        if !host.context.bind() {
            return false;
        }
        let result = host.draw(scene, pixels);
        host.context.release();
        if result.is_none() {
            *slot = None;
        }
        result.is_some()
    })
}
struct Host {
    context: Context,
    gl: Gl,
    textures: [u32; 7],
    sizes: [(u32, u32); 7],
    images: [Option<u64>; 3],
    program: u32,
    source: &'static str,
    compose: u32,
    slow: u8,
    budget: f32,
}
impl Host {
    fn new() -> Option<Self> {
        let context = Context::new()?;
        if !context.bind() {
            return None;
        }
        let init = (|| {
            let gl = Gl::load(&context)?;
            unsafe {
                let p = (gl.GetString)(0x1f01);
                if p.is_null() {
                    return None;
                }
                let name = CStr::from_ptr(p).to_string_lossy();
                #[cfg(test)]
                eprintln!("GL scene device: {name}");
                if !hardware(&name) {
                    #[cfg(test)]
                    if !ALLOW_SOFTWARE.get() {
                        return None;
                    }
                    #[cfg(not(test))]
                    return None;
                }
                let compose = gl.program(COMPOSE)?;
                let mut vao = 0;
                (gl.GenVertexArrays)(1, &mut vao);
                (gl.BindVertexArray)(vao);
                let mut fb = 0;
                (gl.GenFramebuffers)(1, &mut fb);
                (gl.BindFramebuffer)(FRAMEBUFFER, fb);
                let mut textures = [0; 7];
                (gl.GenTextures)(7, textures.as_mut_ptr());
                for (i, t) in textures.iter().enumerate() {
                    (gl.ActiveTexture)(0x84c0 + i as u32);
                    (gl.BindTexture)(TEXTURE, *t);
                    for (param, value) in [
                        (0x2801, 0x2601),
                        (0x2800, 0x2601),
                        (0x2802, 0x812f),
                        (0x2803, 0x812f),
                    ] {
                        (gl.TexParameteri)(TEXTURE, param, value);
                    }
                }
                if (gl.GetError)() != 0 {
                    return None;
                }
                Some((gl, textures, compose))
            }
        })();
        context.release();
        let (gl, textures, compose) = init?;
        Some(Self {
            context,
            gl,
            textures,
            compose,
            sizes: [(0, 0); 7],
            images: [None; 3],
            program: 0,
            source: "",
            slow: 0,
            budget: 960_000.,
        })
    }

    fn texture(&mut self, index: usize, size: (u32, u32), data: Option<&[u8]>) -> Option<()> {
        let (w, h) = size;
        if data.is_none() && self.sizes[index] == size {
            return Some(());
        }
        if data.is_some_and(|bytes| bytes.len() != w as usize * h as usize * 4) {
            return None;
        }
        unsafe {
            (self.gl.ActiveTexture)(0x84c0 + index as u32);
            (self.gl.TexImage2D)(
                TEXTURE,
                0,
                0x8058,
                w as i32,
                h as i32,
                0,
                RGBA,
                UBYTE,
                data.map_or(ptr::null(), |b| b.as_ptr().cast()),
            );
        }
        self.sizes[index] = size;
        Some(())
    }
    fn target(&mut self, index: usize, size: (u32, u32)) -> Option<()> {
        self.texture(index, size, None)?;
        let gl = &self.gl;
        unsafe {
            (gl.FramebufferTexture2D)(FRAMEBUFFER, 0x8ce0, TEXTURE, self.textures[index], 0);
            (gl.Viewport)(0, 0, size.0 as i32, size.1 as i32);
            ((gl.CheckFramebufferStatus)(FRAMEBUFFER) == 0x8cd5).then_some(())
        }
    }

    fn draw(&mut self, s: &GlScene<'_>, pixels: &mut Vec<u8>) -> Option<()> {
        if !std::ptr::eq(self.source, s.source) {
            if self.program != 0 {
                unsafe {
                    (self.gl.DeleteProgram)(self.program);
                }
            }
            self.program = self.gl.program(s.source)?;
            self.source = s.source;
            self.slow = 0;
            self.budget = 960_000.;
        }
        for (unit, img) in s
            .inputs
            .iter()
            .copied()
            .enumerate()
            .chain(s.overlay.map(|i| (2, i)))
        {
            let id = img.texture_id().0;
            if self.images[unit] != Some(id) {
                self.texture(unit, (img.width(), img.height()), Some(img.rgba()))?;
                self.images[unit] = Some(id);
            }
        }
        let (w, h) = s.size;
        let area = (w * h) as f32;
        let size = |scale: f32| {
            (
                ((w as f32 * scale).round() as u32).max(1),
                ((h as f32 * scale).round() as u32).max(1),
            )
        };
        let start = std::time::Instant::now();
        let sharp = size((self.budget / area).sqrt().min(1.));
        self.target(3, sharp)?;
        let gl = &self.gl;
        let loc = |name| gl.location(self.program, name);
        unsafe {
            (gl.UseProgram)(self.program);
            (gl.Uniform2f)(loc(c"extent"), sharp.0 as f32, sharp.1 as f32);
            (gl.Uniform1f)(loc(c"moment"), s.time);
            (gl.Uniform1i)(loc(c"dark"), s.dark.into());
            (gl.Uniform1i)(loc(c"pigment"), 0);
            (gl.Uniform1i)(loc(c"strokes"), 1);
            gl.draw();
            (gl.UseProgram)(self.compose);
            let loc = |name| gl.location(self.compose, name);
            (gl.Uniform1i)(loc(c"picture"), 3);
            (gl.Uniform1i)(loc(c"artwork"), 2);
            (gl.Uniform1i)(loc(c"overlay"), s.overlay.is_some().into());
        }
        if !s.panes.is_empty() {
            let small = size((32768. / area).sqrt().min(0.2));
            let radius = (4. + 0.28 * s.strength as f32) * s.scale / 3.;
            let tint = (0.01 + (s.strength / 20) as f32) * if s.dark { -1. } else { 1. };
            for (pass, dx, dy, t) in [
                (0, radius / w as f32, 0., 0.),
                (1, 0., radius / h as f32, tint),
            ] {
                self.target(4 + pass, small)?;
                let gl = &self.gl;
                let loc = |name| gl.location(self.compose, name);
                unsafe {
                    (gl.Uniform2f)(loc(c"extent"), small.0 as f32, small.1 as f32);
                    (gl.Uniform2f)(loc(c"delta"), dx, dy);
                    (gl.Uniform1i)(loc(c"passKind"), pass as i32);
                    (gl.Uniform1f)(loc(c"tint"), t);
                    (gl.Uniform1i)(loc(c"sheet"), 3 + pass as i32);
                    gl.draw();
                }
            }
        }
        self.target(6, s.size)?;
        let gl = &self.gl;
        let loc = |name| gl.location(self.compose, name);
        unsafe {
            (gl.Uniform2f)(loc(c"extent"), w as f32, h as f32);
            (gl.Uniform1i)(loc(c"sheet"), 5);
            (gl.Uniform1i)(loc(c"passKind"), 2);
            gl.draw();
            (gl.Uniform1i)(loc(c"passKind"), 3);
            for &(r, c) in s.panes {
                let k = s.scale;
                let x = (r.x * k).floor();
                let y = (r.y * k).floor();
                (gl.Viewport)(
                    x as i32,
                    y as i32,
                    (r.right() * k - x).ceil() as i32,
                    (r.bottom() * k - y).ceil() as i32,
                );
                (gl.Uniform4f)(
                    loc(c"pane"),
                    (r.x + r.width * 0.5) * k,
                    (r.y + r.height * 0.5) * k,
                    r.width * k * 0.5,
                    r.height * k * 0.5,
                );
                (gl.Uniform4f)(
                    loc(c"corners"),
                    c.top_left * k,
                    c.top_right * k,
                    c.bottom_left * k,
                    c.bottom_right * k,
                );
                gl.draw();
            }
            pixels.resize((w * h * 4) as usize, 0);
            (gl.ReadPixels)(
                0,
                0,
                w as i32,
                h as i32,
                RGBA,
                UBYTE,
                pixels.as_mut_ptr().cast(),
            );
            if (gl.GetError)() != 0 {
                return None;
            }
        }
        if super::frame_stats::level() > 0 {
            use crate::renderer::textures::TextureBytes;
            let [a, b, overlay, scene, rows, sheet, backing] = self.sizes.map(TextureBytes::rgba);
            TextureBytes {
                backing,
                scene,
                art: a + b + overlay,
                frost: rows + sheet,
                ..Default::default()
            }
            .report("gl");
        }
        // Include the readback in the budget. Ignore isolated stalls on
        // shader compilation or a resize and keep the full-size final pass.
        if start.elapsed().as_millis() >= 8 {
            self.slow += 1;
            if self.slow >= 3 {
                self.budget = (self.budget.min(area) * 0.65).max(96_000.);
                self.slow = 0;
            }
        } else {
            self.slow = 0;
        }
        Some(())
    }
}

#[test]
fn gl_scene_rejects_software_and_missing_driver_functions() {
    for name in [
        "llvmpipe (LLVM 18)",
        "GDI Generic",
        "Microsoft Basic Render Driver",
        "SwiftShader",
        "softpipe",
    ] {
        assert!(!hardware(name));
    }
    assert!(hardware("Intel(R) UHD Graphics"));
    for n in [0, 1, 2, 3, usize::MAX] {
        assert!(!valid_proc(n as *mut c_void));
    }
}
