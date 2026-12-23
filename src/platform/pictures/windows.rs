//! The Windows Imaging Component. Windows 11 and most Windows 10 come with its WebP decoder. The
//! one for AVIF is a free extension of the Microsoft Store. Windows Server knows both formats by
//! name, but has nothing behind the names that could decode them.
use crate::image::{
    ImageData,
    ImageError::{self, Invalid, TooLarge, Unsupported},
};
use std::ffi::c_void;
use std::ptr::{null, null_mut};

type Hresult = i32;

#[repr(C)]
#[derive(PartialEq)]
struct Guid(u32, u16, u16, [u8; 8]);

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
/// `GUID_WICPixelFormat32bppRGBA`: straight alpha.
const RGBA: Guid = Guid(
    0xf5c7_ad2d,
    0x6a8d,
    0x43dd,
    [0xa7, 0xa8, 0xa2, 0x99, 0x35, 0x26, 0x1a, 0xe9],
);
const CONTAINER_WEBP: Guid = Guid(
    0xe094_b0e2,
    0x67f2,
    0x45b3,
    [0xb0, 0xea, 0x11, 0x53, 0x37, 0xca, 0x7c, 0xf3],
);
/// AVIF counts as this one.
const CONTAINER_HEIF: Guid = Guid(
    0xe1e6_2521,
    0x6787,
    0x405b,
    [0xa3, 0x39, 0x50, 0x07, 0x15, 0xb5, 0x76, 0x3f],
);

const CLSCTX_INPROC_SERVER: u32 = 1;
const DECODE_ON_DEMAND: u32 = 0;
const COMPONENT_NOT_FOUND: u32 = 0x8898_2f50;
const UNKNOWN_FORMAT: u32 = 0x8898_2f07;
/// The decoder is registered and cannot start. Windows Server 2022 and 2025 answer this for every
/// WebP and AVIF file, good or broken.
const COMPONENT_CANNOT_START: u32 = 0x8898_2f8b;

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
#[link(name = "windowscodecs")]
unsafe extern "system" {
    fn WICConvertBitmapSource(
        format: *const Guid,
        source: *mut c_void,
        out: *mut *mut c_void,
    ) -> Hresult;
}

/// Leaves COM as this thread had it.
struct Scope(bool);
impl Scope {
    fn enter() -> Self {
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
struct Com(*mut c_void);
impl Com {
    /// # Safety
    /// `make` writes an interface pointer when it succeeds.
    unsafe fn new(make: impl FnOnce(*mut *mut c_void) -> Hresult) -> Result<Self, ImageError> {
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
    unsafe fn method<F: Copy>(&self, index: usize) -> F {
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

/// `Unsupported` when this computer has no working decoder, `Invalid` when the file is at fault.
fn ok(answer: Hresult) -> Result<(), ImageError> {
    match answer as u32 {
        COMPONENT_NOT_FOUND | UNKNOWN_FORMAT | COMPONENT_CANNOT_START => Err(Unsupported),
        _ if answer < 0 => Err(Invalid),
        _ => Ok(()),
    }
}

pub(super) fn decode(bytes: &[u8], max_pixels: usize) -> Result<ImageData, ImageError> {
    type Get = unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> Hresult;
    type FromMemory = unsafe extern "system" fn(*mut c_void, *const u8, u32) -> Hresult;
    type Decoder = unsafe extern "system" fn(
        *mut c_void,
        *mut c_void,
        *const Guid,
        u32,
        *mut *mut c_void,
    ) -> Hresult;
    type Container = unsafe extern "system" fn(*mut c_void, *mut Guid) -> Hresult;
    type Frame = unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> Hresult;
    type Size = unsafe extern "system" fn(*mut c_void, *mut u32, *mut u32) -> Hresult;
    type Copy = unsafe extern "system" fn(*mut c_void, *const c_void, u32, u32, *mut u8) -> Hresult;

    let wanted = if bytes.starts_with(b"RIFF") {
        CONTAINER_WEBP
    } else {
        CONTAINER_HEIF
    };
    let length = u32::try_from(bytes.len()).map_err(|_| TooLarge)?;
    let _scope = Scope::enter();
    // SAFETY: every index and signature is the one of `wincodec.h`. `bytes` outlives the stream,
    // which is released at the end of this function, before `_scope`.
    unsafe {
        let factory = Com::new(|out| {
            CoCreateInstance(
                &CLSID_FACTORY,
                null_mut(),
                CLSCTX_INPROC_SERVER,
                &IID_FACTORY,
                out,
            )
        })?;
        let create_stream: Get = factory.method(14);
        let stream = Com::new(|out| create_stream(factory.0, out))?;
        let from_memory: FromMemory = stream.method(16);
        ok(from_memory(stream.0, bytes.as_ptr(), length))?;
        let create_decoder: Decoder = factory.method(4);
        let decoder =
            Com::new(|out| create_decoder(factory.0, stream.0, null(), DECODE_ON_DEMAND, out))?;
        let mut found = Guid(0, 0, 0, [0; 8]);
        let container: Container = decoder.method(5);
        ok(container(decoder.0, &raw mut found))?;
        if found != wanted {
            return Err(Invalid);
        }
        let get_frame: Frame = decoder.method(13);
        let frame = Com::new(|out| get_frame(decoder.0, 0, out))?;
        let (mut width, mut height) = (0, 0);
        let size: Size = frame.method(3);
        ok(size(frame.0, &raw mut width, &raw mut height))?;
        let len = ImageData::byte_len(width, height).ok_or(TooLarge)?;
        if len / 4 > max_pixels {
            return Err(TooLarge);
        }
        let size = u32::try_from(len).map_err(|_| TooLarge)?;
        let source = Com::new(|out| WICConvertBitmapSource(&RGBA, frame.0, out))?;
        let mut pixels = Vec::new();
        pixels.try_reserve_exact(len).map_err(|_| TooLarge)?;
        pixels.resize(len, 0u8);
        let copy: Copy = source.method(7);
        ok(copy(source.0, null(), width * 4, size, pixels.as_mut_ptr()))?;
        ImageData::new(width, height, pixels).ok_or(Invalid)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_decoder_is_told_apart_from_a_broken_file() {
        for (answer, want) in [
            (0u32, Ok(())),
            (0x8898_2f50, Err(Unsupported)),
            (0x8898_2f07, Err(Unsupported)),
            // Windows Server 2022 and 2025, for good files too.
            (0x8898_2f8b, Err(Unsupported)),
            // Windows 11 with both decoders, for files that were cut or changed.
            (0xc00d_36be, Err(Invalid)),
            (0xc00d_36b4, Err(Invalid)),
            (0x8000_ffff, Err(Invalid)),
            (0x8007_0057, Err(Invalid)),
            (0x8000_4003, Err(Invalid)),
            (0x8898_2f81, Err(Invalid)),
        ] {
            assert_eq!(ok(answer as Hresult), want, "{answer:#010x}");
        }
    }
}
