//! Resolve WGL from the system directory only. Use a private hidden STATIC
//! window: setting the pixel format of the actual GDI window is irreversible.
//! SAFETY: declarations follow Win32 and WGL, strings are terminated and
//! handles are acquired and released on the same thread.
use std::ffi::{CStr, c_char, c_void};
use std::ptr::null_mut as null;
type Handle = *mut c_void;
#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryExW(name: *const u16, file: Handle, flags: u32) -> Handle;
    fn GetProcAddress(module: Handle, name: *const c_char) -> *const c_void;
    fn FreeLibrary(module: Handle) -> i32;
}
#[link(name = "user32")]
unsafe extern "system" {
    fn CreateWindowExW(
        ext: u32,
        class: *const u16,
        title: *const u16,
        style: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        parent: isize,
        menu: isize,
        instance: isize,
        param: *const c_void,
    ) -> isize;
    fn GetDC(window: isize) -> isize;
    fn ReleaseDC(window: isize, dc: isize) -> i32;
    fn DestroyWindow(window: isize) -> i32;
}
#[repr(C)]
#[derive(Default)]
struct PixelFormat {
    size: u16,
    version: u16,
    flags: u32,
    kind: u8,
    bits: u8,
    channels: [u8; 18],
    masks: [u32; 3],
}
#[link(name = "gdi32")]
unsafe extern "system" {
    fn ChoosePixelFormat(dc: isize, format: *const PixelFormat) -> i32;
    fn SetPixelFormat(dc: isize, index: i32, format: *const PixelFormat) -> i32;
}
struct Resources {
    module: Handle,
    window: isize,
    dc: isize,
}
impl Drop for Resources {
    fn drop(&mut self) {
        unsafe {
            if self.dc != 0 {
                ReleaseDC(self.window, self.dc);
            }
            if self.window != 0 {
                DestroyWindow(self.window);
            }
            FreeLibrary(self.module);
        }
    }
}
pub(super) struct Context {
    owner: Resources,
    context: Handle,
    current: unsafe extern "system" fn() -> Handle,
    make: unsafe extern "system" fn(isize, Handle) -> i32,
    destroy: unsafe extern "system" fn(Handle) -> i32,
    get: unsafe extern "system" fn(*const c_char) -> Handle,
}
impl Context {
    pub(super) fn new() -> Option<Self> {
        let wide = |name: &str| name.encode_utf16().chain([0]).collect::<Vec<_>>();
        unsafe {
            let module = LoadLibraryExW(wide("opengl32.dll").as_ptr(), null(), 0x800);
            if module.is_null() {
                return None;
            }
            let mut owner = Resources {
                module,
                window: 0,
                dc: 0,
            };
            macro_rules! load {
                ($name:literal,$ty:ty) => {{
                    let p = GetProcAddress(module, $name.as_ptr());
                    if p.is_null() {
                        return None;
                    }
                    std::mem::transmute::<*const c_void, $ty>(p)
                }};
            }
            let current = load!(
                c"wglGetCurrentContext",
                unsafe extern "system" fn() -> Handle
            );
            if !current().is_null() {
                return None;
            }
            let make = load!(
                c"wglMakeCurrent",
                unsafe extern "system" fn(isize, Handle) -> i32
            );
            let destroy = load!(
                c"wglDeleteContext",
                unsafe extern "system" fn(Handle) -> i32
            );
            let get = load!(
                c"wglGetProcAddress",
                unsafe extern "system" fn(*const c_char) -> Handle
            );
            let create = load!(
                c"wglCreateContext",
                unsafe extern "system" fn(isize) -> Handle
            );
            owner.window = CreateWindowExW(
                0,
                wide("STATIC").as_ptr(),
                std::ptr::null(),
                0x80000000,
                0,
                0,
                1,
                1,
                0,
                0,
                0,
                std::ptr::null(),
            );
            if owner.window == 0 {
                return None;
            }
            owner.dc = GetDC(owner.window);
            if owner.dc == 0 {
                return None;
            }
            let format = PixelFormat {
                size: std::mem::size_of::<PixelFormat>() as u16,
                version: 1,
                flags: 4 | 32,
                bits: 24,
                ..Default::default()
            };
            let index = ChoosePixelFormat(owner.dc, &format);
            if index == 0 || SetPixelFormat(owner.dc, index, &format) == 0 {
                return None;
            }
            let context = create(owner.dc);
            if context.is_null() {
                return None;
            }
            Some(Self {
                owner,
                context,
                current,
                make,
                destroy,
                get,
            })
        }
    }
    pub(super) fn bind(&self) -> bool {
        unsafe { (self.current)().is_null() && (self.make)(self.owner.dc, self.context) != 0 }
    }
    pub(super) fn release(&self) {
        unsafe {
            (self.make)(0, null());
        }
    }
    pub(super) fn symbol(&self, name: &CStr) -> Handle {
        unsafe {
            let p = (self.get)(name.as_ptr());
            if super::valid_proc(p) {
                p
            } else {
                GetProcAddress(self.owner.module, name.as_ptr()).cast_mut()
            }
        }
    }
}
impl Drop for Context {
    fn drop(&mut self) {
        unsafe {
            (self.destroy)(self.context);
        }
    }
}
