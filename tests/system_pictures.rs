//! WebP and AVIF through the system's decoder, and what never reaches it.
use rusty_gui::{ImageError, platform::pictures};

const WEBP: &[u8] = include_bytes!("fixtures/corners-24x16.webp");
const AVIF: &[u8] = include_bytes!("fixtures/corners-24x16.avif");
const MANY: usize = 64_000_000;

#[test]
fn other_formats_never_reach_the_system() {
    for bytes in [
        &b""[..],
        b"RIFF",
        b"RIFF....WAVEfmt ",
        b"\x89PNG\r\n\x1a\n0000",
        b"GIF89a000000",
        b"%PDF-1.7 0000",
        b"....ftypheic....",
        b"II*\0........",
    ] {
        assert!(!pictures::is_system_picture(bytes));
        assert_eq!(
            pictures::decode(bytes, MANY).err(),
            Some(ImageError::Unsupported)
        );
    }
    assert!(pictures::is_system_picture(WEBP) && pictures::is_system_picture(AVIF));
    let own = rusty_gui::png::encode_png(1, 1, &[9, 8, 7, 255]);
    assert_eq!(
        pictures::decode_any(&own, MANY).expect("png").rgba(),
        [9, 8, 7, 255]
    );
    assert_eq!(
        pictures::decode_any(WEBP, MANY).is_ok(),
        pictures::decode(WEBP, MANY).is_ok()
    );
}

/// Whether this system can decode the format. macOS always can. Elsewhere it depends on what is
/// installed, and without a decoder the answer has to be `Unsupported` so that the app can say it.
/// `PICTURES_REQUIRED` says that the computer has a decoder for WebP, so nothing is left out quietly.
fn readable(bytes: &[u8]) -> bool {
    cfg!(target_os = "macos")
        || (bytes == WEBP && std::env::var_os("PICTURES_REQUIRED").is_some())
        || pictures::decode(bytes, MANY).err() != Some(ImageError::Unsupported)
}

mod decoded {
    use super::*;

    const LOSSY: &[u8] = include_bytes!("fixtures/corners-lossy-24x16.webp");
    const MOVING: &[u8] = include_bytes!("fixtures/two-frames-24x16.webp");
    /// 38 bytes that claim 80 million pixels.
    const HUGE: &[u8] = include_bytes!("fixtures/huge-16000x5000.webp");

    fn near(got: &[u8], want: [u8; 4], by: u8) -> bool {
        got.iter().zip(want).all(|(a, b)| a.abs_diff(b) <= by)
    }

    #[test]
    fn pictures_have_their_colors_the_right_way_up_and_clear_parts() {
        // The decoder of Windows takes the colors of every AVIF for those of HDTV (BT.709), whatever
        // the file says: 220, 30, 20 becomes 237, 48, 17. It leaves out transparency.
        let avif = if cfg!(windows) { 24 } else { 6 };
        for (bytes, by, name) in [(WEBP, 2, "webp"), (AVIF, avif, "avif")] {
            if !readable(bytes) {
                continue;
            }
            let clear = if cfg!(windows) && name == "avif" {
                255
            } else {
                128
            };
            let image = pictures::decode(bytes, MANY).expect(name);
            assert_eq!((image.width(), image.height()), (24, 16), "{name}");
            let at = |x: usize, y: usize| &image.rgba()[(y * 24 + x) * 4..][..4];
            assert!(
                near(at(3, 2), [220, 30, 20, 255], by),
                "{name} {:?}",
                at(3, 2)
            );
            assert!(
                near(at(20, 2), [20, 160, 60, 255], by),
                "{name} {:?}",
                at(20, 2)
            );
            assert!(
                near(at(9, 13), [0, 0, 255, clear], by),
                "{name} {:?}",
                at(9, 13)
            );
        }
        if !readable(WEBP) {
            return;
        }
        let lossy = pictures::decode(LOSSY, MANY).expect("lossy");
        assert!(lossy.rgba().iter().skip(3).step_by(4).all(|a| *a == 255));
    }

    #[test]
    fn a_moving_picture_shows_its_first_frame() {
        if !readable(WEBP) {
            return;
        }
        let image = pictures::decode(MOVING, MANY).expect("frame");
        assert!(near(&image.rgba()[..4], [200, 0, 0, 255], 2));
    }

    #[test]
    fn the_size_is_refused_before_anything_is_decoded() {
        let start = std::time::Instant::now();
        assert_eq!(
            pictures::decode(HUGE, usize::MAX).err(),
            Some(ImageError::TooLarge)
        );
        assert_eq!(
            pictures::decode(HUGE, MANY).err(),
            Some(ImageError::TooLarge)
        );
        assert_eq!(
            pictures::decode(WEBP, 24 * 16 - 1).err(),
            Some(ImageError::TooLarge)
        );
        if readable(WEBP) {
            assert_eq!(pictures::decode(WEBP, 24 * 16).err(), None);
        }
        assert!(start.elapsed().as_secs() < 5, "{:?}", start.elapsed());
    }

    #[test]
    fn broken_files_are_refused() {
        for (bytes, name) in [
            (WEBP, "webp"),
            (LOSSY, "lossy"),
            (AVIF, "avif"),
            (MOVING, "moving"),
        ] {
            for end in 12..bytes.len() {
                let _ = pictures::decode(&bytes[..end], MANY);
            }
            assert!(
                pictures::decode(&bytes[..bytes.len() / 2], MANY).is_err(),
                "{name}"
            );
            // One wrong byte at a time ends in an error or a picture inside the limit.
            for at in 12..bytes.len() {
                let mut bad = bytes.to_vec();
                bad[at] ^= 0xff;
                if let Ok(image) = pictures::decode(&bad, 1_000_000) {
                    assert!(image.width() as usize * image.height() as usize <= 1_000_000);
                }
            }
        }
        // Another format behind the signature of an AVIF picture.
        let mut hidden = b"\0\0\0\x20ftypavif".to_vec();
        hidden.extend(include_bytes!("fixtures/baseline-40x24.jpg"));
        assert!(pictures::decode(&hidden, MANY).is_err());
    }
}
