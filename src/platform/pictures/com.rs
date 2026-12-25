//! What Windows calls by COM: identifiers, interfaces and the imaging factory.
use super::windows::ok;
use crate::image::ImageError::{self, Invalid};
use std::{
    ffi::c_void,
    ptr::{null, null_mut},
};

pub(crate) type Hresult = i32;

#[repr(C)]
#[derive(PartialEq)]
pub(crate) struct Guid(pub u32, pub u16, pub u16, pub [u8; 8]);

const CLSID_FACTORY: Guid = Guid(
    0xcaca_f262,
    0x9370,
    0x4615,
    [0xa1, 0x3b, 0x9f, 0x55, 0x39, 0xda, 0x4c, 0x0a],
);
const IID_FACTORY: Guid = Guid(
    0xec5e_c8a9,
    0xc395,
    0x4314,
    [0x9c, 0x77, 0x54, 0xd7, 0xa9, 0x35, 0xff, 0x70],
);
const CLSCTX_INPROC_SERVER: u32 = 1;

#[link(name = "ole32")]
unsafe extern "system" {
    fn CoInitializeEx(reserved: *const c_void, flags: u32) -> Hresult;
    fn CoUninitialize();
    fn CoCreateInstance(
        class: *const Guid,
        outer: *mut c_void,
        context: u32,
        iid: *const Guid,
        out: *mut *mut c_void,
    ) -> Hresult;
}

/// One object of a registered class. Its thread is inside a [`Scope`].
///
/// # Safety
/// The caller uses it as the interface `iid` says.
pub(crate) unsafe fn create(class: &Guid, iid: &Guid) -> Result<Com, ImageError> {
    // SAFETY: identifiers of the caller and a place for the interface.
    unsafe { Com::new(|out| CoCreateInstance(class, null_mut(), CLSCTX_INPROC_SERVER, iid, out)) }
}
/// `IWICImagingFactory`.
pub(crate) fn factory() -> Result<Com, ImageError> {
    // SAFETY: the class and interface of `wincodec.h`.
    unsafe { create(&CLSID_FACTORY, &IID_FACTORY) }
}

/// Leaves COM as this thread had it.
pub(crate) struct Scope(bool);
impl Scope {
    pub fn enter() -> Self {
        // SAFETY: balanced on drop. A thread with another model keeps it, which works as well.
        Self(unsafe { CoInitializeEx(null(), 0) } >= 0)
    }
}
impl Drop for Scope {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: once for the successful call above.
            unsafe { CoUninitialize() };
        }
    }
}

/// An interface pointer that is released on drop.
pub(crate) struct Com(pub *mut c_void);
impl Com {
    /// # Safety
    /// `make` writes an interface pointer when it succeeds.
    pub unsafe fn new(make: impl FnOnce(*mut *mut c_void) -> Hresult) -> Result<Self, ImageError> {
        let mut out = null_mut();
        let answer = make(&raw mut out);
        let com = Self(out);
        ok(answer)?;
        if out.is_null() { Err(Invalid) } else { Ok(com) }
    }
    /// The function at `index` of the table, where `QueryInterface`, `AddRef` and `Release` are 0
    /// to 2.
    ///
    /// # Safety
    /// `F` is the signature of that function, with the interface first.
    pub unsafe fn method<F: Copy>(&self, index: usize) -> F {
        // SAFETY: a live interface begins with a pointer to its table.
        unsafe {
            let table = *self.0.cast::<*const *const c_void>();
            std::mem::transmute_copy::<*const c_void, F>(&*table.add(index))
        }
    }
}
impl Drop for Com {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: the one reference this value owns.
            unsafe {
                let release: unsafe extern "system" fn(*mut c_void) -> u32 = self.method(2);
                release(self.0);
            }
        }
    }
}
