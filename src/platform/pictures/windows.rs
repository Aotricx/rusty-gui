//! The Windows Imaging Component. Windows 11 and most Windows 10 come with its WebP decoder. The
//! one for AVIF is a free extension of the Microsoft Store. Windows Server knows both formats by
//! name, but has nothing behind the names that could decode them.
use super::com::{Com, Guid, Hresult, Scope, factory};
use crate::image::{
    ImageData,
    ImageError::{self, Invalid, TooLarge, Unsupported},
};
use std::ffi::c_void;
use std::ptr::null;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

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

const DECODE_ON_DEMAND: u32 = 0;
const COMPONENT_NOT_FOUND: u32 = 0x8898_2f50;
const UNKNOWN_FORMAT: u32 = 0x8898_2f07;
/// The decoder is registered and cannot start. Windows Server 2022 and 2025 answer this for every
/// WebP and AVIF file, good or broken.
const COMPONENT_CANNOT_START: u32 = 0x8898_2f8b;

#[link(name = "windowscodecs")]
unsafe extern "system" {
    fn WICConvertBitmapSource(
        format: *const Guid,
        source: *mut c_void,
        out: *mut *mut c_void,
    ) -> Hresult;
}

/// `Unsupported` when this computer has no working decoder, `Invalid` when the file is at fault.
pub(super) fn ok(answer: Hresult) -> Result<(), ImageError> {
    match answer as u32 {
        COMPONENT_NOT_FOUND | UNKNOWN_FORMAT | COMPONENT_CANNOT_START => Err(Unsupported),
        _ if answer < 0 => Err(Invalid),
        _ => Ok(()),
    }
}

/// The decoders are apps of the Microsoft Store. While Windows starts one for the first time, it
/// says for a moment that there is none. So the first such answer for a format is asked again a few
/// times; after that an answer counts at once, and a computer without a decoder waits only once.
static ASKED_AGAIN: [Mutex<bool>; 2] = [Mutex::new(false), Mutex::new(false)];

pub(super) fn decode(bytes: &[u8], max_pixels: usize) -> Result<ImageData, ImageError> {
    let format = &ASKED_AGAIN[usize::from(bytes.starts_with(b"RIFF"))];
    patiently(format, || decode_once(bytes, max_pixels))
}

fn patiently<T>(
    asked_again: &Mutex<bool>,
    mut ask: impl FnMut() -> Result<T, ImageError>,
) -> Result<T, ImageError> {
    let settled = || *asked_again.lock().unwrap_or_else(PoisonError::into_inner);
    let before = settled();
    let mut answer = ask();
    if before || !matches!(answer, Err(Unsupported)) {
        return answer;
    }
    // Pictures that come at the same time wait here for the same start.
    let mut done = asked_again.lock().unwrap_or_else(PoisonError::into_inner);
    let waits: &[u64] = if *done { &[0] } else { &[50, 200, 750] };
    for wait in waits {
        std::thread::sleep(Duration::from_millis(*wait));
        answer = ask();
        if !matches!(answer, Err(Unsupported)) {
            break;
        }
    }
    *done = true;
    answer
}

fn decode_once(bytes: &[u8], max_pixels: usize) -> Result<ImageData, ImageError> {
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
        let factory = factory()?;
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
    fn a_decoder_that_is_still_starting_is_asked_again_only_the_first_time() {
        let asked_again = Mutex::new(false);
        let mut answers = vec![Ok(7), Err(Unsupported), Err(Unsupported)];
        let got = patiently(&asked_again, || answers.pop().unwrap_or(Err(Invalid)));
        assert_eq!(got, Ok(7));
        let mut times = 0;
        let got: Result<(), _> = patiently(&asked_again, || {
            times += 1;
            Err(Unsupported)
        });
        assert_eq!((got, times), (Err(Unsupported), 1));
    }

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
