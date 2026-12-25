//! Asks macOS and iOS for the video decoders that not every device has.
use crate::media::Decoders;

const VP9: u32 = u32::from_be_bytes(*b"vp09");
const AV1: u32 = u32::from_be_bytes(*b"av01");

#[link(name = "VideoToolbox", kind = "framework")]
unsafe extern "C" {
    #[cfg(target_os = "macos")]
    fn VTRegisterSupplementalVideoDecoderIfAvailable(codec: u32);
    fn VTIsHardwareDecodeSupported(codec: u32) -> u8;
}

pub(crate) fn decoders() -> Decoders {
    // iOS has the first one only since 26.2, so the host of the phone calls it there.
    // SAFETY: both take a number, have no other conditions and may be called from any thread.
    // Asking twice changes nothing.
    let has = unsafe {
        #[cfg(target_os = "macos")]
        {
            VTRegisterSupplementalVideoDecoderIfAvailable(VP9);
            VTRegisterSupplementalVideoDecoderIfAvailable(AV1);
        }
        [VP9, AV1].map(|codec| VTIsHardwareDecodeSupported(codec) != 0)
    };
    // Macs with an Intel processor decode VP9 with a program of the system.
    Decoders {
        vp9: has[0] || cfg!(target_os = "macos"),
        av1: has[1],
        // Tried with the file itself, see `recode`.
        av1_recoded: true,
        vp8: true,
    }
}
