//! A private pbuffer. No swap chain, no changes to X11 windows or their visuals.
//! SAFETY: all EGL entry points have their EGL 1.5 ABI. Lists end in EGL_NONE,
//! output slots are writable and handles stay on the creating thread.
use crate::platform::synth::dl::dynamic_api;
use std::ffi::{CStr, c_char, c_void};
type Handle = *mut c_void;
const NONE: i32 = 0x3038;
dynamic_api! {
    struct Egl in [c"libEGL.so.1"] {
        eglGetDisplay: fn(Handle)->Handle;
        eglInitialize: fn(Handle,*mut i32,*mut i32)->u32;
        eglChooseConfig: fn(Handle,*const i32,*mut Handle,i32,*mut i32)->u32;
        eglBindAPI: fn(u32)->u32;
        eglQueryAPI: fn()->u32;
        eglGetCurrentContext: fn()->Handle;
        eglCreatePbufferSurface: fn(Handle,Handle,*const i32)->Handle;
        eglCreateContext: fn(Handle,Handle,Handle,*const i32)->Handle;
        eglMakeCurrent: fn(Handle,Handle,Handle,Handle)->u32;
        eglDestroyContext: fn(Handle,Handle)->u32;
        eglDestroySurface: fn(Handle,Handle)->u32;
        eglGetProcAddress: fn(*const c_char)->Handle;
    }
}
pub(super) struct Context {
    api: Egl,
    display: Handle,
    surface: Handle,
    context: Handle,
}
impl Context {
    pub(super) fn new() -> Option<Self> {
        use std::ptr::null_mut as null;
        let api = Egl::load().ok()?;
        unsafe {
            if !(api.eglGetCurrentContext)().is_null() {
                return None;
            }
            // An offscreen host without DISPLAY uses Mesa's surfaceless platform. Live
            // windows use their X display via EGL_DEFAULT_DISPLAY.
            let display = if std::env::var_os("DISPLAY").is_none() {
                let get: unsafe extern "C" fn(u32, Handle, *const isize) -> Handle =
                    api._library.symbol(c"eglGetPlatformDisplay")?;
                get(0x31dd, null(), std::ptr::null())
            } else {
                (api.eglGetDisplay)(null())
            };
            if display.is_null() || (api.eglInitialize)(display, null(), null()) == 0 {
                return None;
            }
            // EGLDisplay can be shared with another library. Release only our own objects.
            let config = [0x3033, 1, 0x3040, 8, 0x3024, 8, 0x3023, 8, 0x3022, 8, NONE];
            let mut chosen = null();
            let mut n = 0;
            if (api.eglChooseConfig)(display, config.as_ptr(), &mut chosen, 1, &mut n) == 0
                || n != 1
            {
                return None;
            }
            let size = [0x3057, 1, 0x3056, 1, NONE];
            let surface = (api.eglCreatePbufferSurface)(display, chosen, size.as_ptr());
            if surface.is_null() {
                return None;
            }
            let mut this = Self {
                api,
                display,
                surface,
                context: null(),
            };
            let old = (this.api.eglQueryAPI)();
            if (this.api.eglBindAPI)(0x30a2) == 0 {
                return None;
            }
            let version = [0x3098, 3, 0x30fb, 3, 0x30fd, 1, NONE];
            this.context = (this.api.eglCreateContext)(display, chosen, null(), version.as_ptr());
            (this.api.eglBindAPI)(old);
            if this.context.is_null() {
                return None;
            }
            Some(this)
        }
    }
    pub(super) fn bind(&self) -> bool {
        unsafe {
            (self.api.eglGetCurrentContext)().is_null()
                && (self.api.eglMakeCurrent)(self.display, self.surface, self.surface, self.context)
                    != 0
        }
    }
    pub(super) fn release(&self) {
        let null = std::ptr::null_mut();
        unsafe {
            (self.api.eglMakeCurrent)(self.display, null, null, null);
        }
    }
    pub(super) fn symbol(&self, name: &CStr) -> Handle {
        unsafe { (self.api.eglGetProcAddress)(name.as_ptr()) }
    }
}
impl Drop for Context {
    fn drop(&mut self) {
        unsafe {
            if !self.context.is_null() {
                (self.api.eglDestroyContext)(self.display, self.context);
            }
            (self.api.eglDestroySurface)(self.display, self.surface);
        }
    }
}
