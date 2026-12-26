//! Baseline and progressive JPEG decoding: real encoder output against its source and its lossless transcode, plus hand-built streams.
use rusty_gui::{ImageError, decode_image, decode_jpeg, decode_png};

#[test]
fn decodes_a_subsampled_color_photo_close_to_its_source() {
    let jpeg = decode_image(include_bytes!("fixtures/baseline-40x24.jpg")).unwrap();
    let png = decode_png(include_bytes!("fixtures/baseline-40x24.png")).unwrap();
    assert_eq!((jpeg.width(), jpeg.height()), (40, 24));
    let total: u64 = jpeg
        .rgba()
        .chunks(4)
        .zip(png.rgba().chunks(4))
        .map(|(a, b)| {
            (0..3)
                .map(|i| (a[i] as i32 - b[i] as i32).unsigned_abs() as u64)
                .sum::<u64>()
        })
        .sum();
    let mean = total as f64 / (40. * 24. * 3.);
    assert!(mean < 12., "mean channel error {mean}");
    assert!(jpeg.rgba().chunks(4).all(|p| p[3] == 255));
}

/// Writes bits MSB first with 0xFF stuffing.
struct BitWriter(Vec<u8>, u32, u32);
impl BitWriter {
    fn put(&mut self, value: u32, n: u32) {
        for i in (0..n).rev() {
            self.1 = (self.1 << 1) | ((value >> i) & 1);
            self.2 += 1;
            if self.2 == 8 {
                self.0.push(self.1 as u8);
                if self.1 as u8 == 0xff {
                    self.0.push(0);
                }
                self.1 = 0;
                self.2 = 0;
            }
        }
    }
    fn flush(&mut self) {
        while self.2 != 0 {
            self.put(1, 1);
        }
    }
}
/// Grayscale stream of flat 8x8 blocks, one DC difference each.
fn flat_gray(width: u16, height: u16, levels: &[i32], restart: u16) -> Vec<u8> {
    let mut out = vec![0xff, 0xd8];
    out.extend([0xff, 0xdb, 0, 67, 0]);
    out.extend([8u8; 64]);
    out.extend([0xff, 0xc0, 0, 11, 8]);
    out.extend(height.to_be_bytes());
    out.extend(width.to_be_bytes());
    out.extend([1, 1, 0x11, 0]);
    // DC table: twelve 4-bit codes. AC table: only end-of-block, one bit.
    out.extend([
        0xff, 0xc4, 0, 31, 0x00, 0, 0, 0, 12, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    ]);
    out.extend(0..12u8);
    out.extend([
        0xff, 0xc4, 0, 20, 0x10, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    ]);
    if restart > 0 {
        out.extend([0xff, 0xdd, 0, 4]);
        out.extend(restart.to_be_bytes());
    }
    out.extend([0xff, 0xda, 0, 8, 1, 1, 0, 0, 63, 0]);
    let mut w = BitWriter(Vec::new(), 0, 0);
    let (mut pred, mut rst) = (0, 0u8);
    for (i, &level) in levels.iter().enumerate() {
        if restart > 0 && i > 0 && i % restart as usize == 0 {
            w.flush();
            w.0.extend([0xff, 0xd0 + rst % 8]);
            rst += 1;
            pred = 0;
        }
        let diff = level - pred;
        pred = level;
        let size = 32 - (diff.unsigned_abs()).leading_zeros();
        w.put(size, 4);
        if size > 0 {
            let bits = if diff < 0 {
                (diff - 1) as u32 & ((1 << size) - 1)
            } else {
                diff as u32
            };
            w.put(bits, size);
        }
        w.put(0, 1);
    }
    w.flush();
    out.extend(w.0);
    out.extend([0xff, 0xd9]);
    out
}

#[test]
fn decodes_hand_built_gray_blocks_with_prediction_and_restarts() {
    let levels = [0, 40, -60, 100, -128, 127];
    for restart in [0, 2] {
        let image = decode_jpeg(&flat_gray(24, 16, &levels, restart)).unwrap();
        assert_eq!((image.width(), image.height()), (24, 16));
        for (i, &level) in levels.iter().enumerate() {
            let (bx, by) = (i % 3, i / 3);
            let p = ((by * 8 + 3) * 24 + bx * 8 + 3) * 4;
            let want = (128 + level).clamp(0, 255) as u8;
            assert_eq!(
                &image.rgba()[p..p + 4],
                &[want, want, want, 255],
                "block {i} restart {restart}"
            );
        }
    }
}

#[test]
fn crops_partial_edge_blocks() {
    let image = decode_jpeg(&flat_gray(13, 9, &[10, 20, 30, 40], 0)).unwrap();
    assert_eq!((image.width(), image.height()), (13, 9));
    assert_eq!(image.rgba()[((8 * 13) + 12) * 4], 168);
}

/// A lossless baseline-to-progressive transcode holds identical coefficients, so both
/// decodes must agree exactly; this pins spectral selection and successive approximation.
#[test]
fn progressive_decodes_exactly_like_its_baseline_twin() {
    let pairs: [(&[u8], &[u8]); 4] = [
        (
            include_bytes!("fixtures/baseline-40x24.jpg"),
            include_bytes!("fixtures/progressive-40x24.jpg"),
        ),
        (
            include_bytes!("fixtures/baseline-444-40x24.jpg"),
            include_bytes!("fixtures/progressive-444-restart-40x24.jpg"),
        ),
        (
            include_bytes!("fixtures/baseline-gray-40x24.jpg"),
            include_bytes!("fixtures/progressive-gray-40x24.jpg"),
        ),
        (
            include_bytes!("fixtures/baseline-37x21.jpg"),
            include_bytes!("fixtures/progressive-37x21.jpg"),
        ),
    ];
    for (i, (baseline, progressive)) in pairs.iter().enumerate() {
        let a = decode_jpeg(baseline).unwrap();
        let b = decode_jpeg(progressive).unwrap();
        assert_eq!((a.width(), a.height()), (b.width(), b.height()), "pair {i}");
        assert_eq!(a.rgba(), b.rgba(), "pair {i}");
    }
}

#[test]
fn edge_sizes_and_grayscale_keep_their_dimensions() {
    let odd = decode_image(include_bytes!("fixtures/progressive-37x21.jpg")).unwrap();
    assert_eq!((odd.width(), odd.height()), (37, 21));
    let gray = decode_jpeg(include_bytes!("fixtures/progressive-gray-40x24.jpg")).unwrap();
    assert!(gray.rgba().chunks(4).all(|p| p[0] == p[1] && p[1] == p[2]));
}

/// A phone stores what its sensor saw and writes beside it how the person held it.
#[test]
fn a_photo_is_shown_the_way_the_phone_was_held() {
    let file = include_bytes!("fixtures/progressive-37x21.jpg");
    let stored = decode_jpeg(file).unwrap();
    let (w, h) = (37, 21);
    // The note of the camera, in both byte orders, before everything else in the file.
    let held = |value: u8, big: bool| {
        let mut note = b"Exif\0\0".to_vec();
        note.extend(if big {
            [
                b"MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0",
                &[value, 0, 0][..],
            ]
            .concat()
        } else {
            [
                b"II\x2a\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0",
                &[value, 0, 0, 0][..],
            ]
            .concat()
        });
        let length = (note.len() as u16 + 2).to_be_bytes();
        let file = [&file[..2], &[0xff, 0xe1], &length, &note, &file[2..]].concat();
        decode_image(&file).unwrap()
    };
    // Where the stored pixel at `x`, `y` is seen.
    type Place = fn(usize, usize) -> (usize, usize);
    let places: [Place; 8] = [
        |x, y| (x, y),
        |x, y| (36 - x, y),
        |x, y| (36 - x, 20 - y),
        |x, y| (x, 20 - y),
        |x, y| (y, x),
        |x, y| (20 - y, x),
        |x, y| (20 - y, 36 - x),
        |x, y| (y, 36 - x),
    ];
    for (value, place) in (1..).zip(places) {
        for big in [false, true] {
            let shown = held(value, big);
            let size = if value < 5 { (w, h) } else { (h, w) };
            assert_eq!(
                (shown.width() as usize, shown.height() as usize),
                size,
                "{value}"
            );
            for (at, pixel) in stored.rgba().chunks(4).enumerate() {
                let (x, y) = place(at % w, at / w);
                let to = (y * size.0 + x) * 4;
                assert_eq!(&shown.rgba()[to..to + 4], pixel, "{value} at {at}");
            }
        }
    }
    // A value that means nothing leaves the picture as it is.
    assert_eq!(held(9, true).rgba(), stored.rgba());
}

#[test]
fn truncated_progressive_streams_are_errors_not_panics() {
    let good = include_bytes!("fixtures/progressive-40x24.jpg");
    for cut in (2..good.len()).step_by(37) {
        let _ = decode_jpeg(&good[..cut]);
    }
    assert!(decode_jpeg(&good[..good.len() - 40]).is_err());
}

#[test]
fn corrupted_entropy_data_never_panics() {
    let good = include_bytes!("fixtures/progressive-444-restart-40x24.jpg");
    for at in (200..good.len()).step_by(7) {
        let mut bad = good.to_vec();
        bad[at] ^= 0x5a;
        let _ = decode_jpeg(&bad);
    }
}

#[test]
fn arithmetic_lossless_and_garbage_input_are_rejected() {
    let good = flat_gray(8, 8, &[5], 0);
    assert_eq!(
        decode_jpeg(&good[..good.len() - 12]).unwrap_err(),
        ImageError::Invalid
    );
    for sof in [0xc3u8, 0xc9, 0xca] {
        let mut other = good.clone();
        let at = other.windows(2).position(|w| w == [0xff, 0xc0]).unwrap();
        other[at + 1] = sof;
        assert_eq!(decode_jpeg(&other).unwrap_err(), ImageError::Unsupported);
    }
    assert!(decode_jpeg(b"\xff\xd8\xff\xd9").is_err());
    assert!(decode_jpeg(&[0xff, 0xd8, 0xff]).is_err());
}

#[test]
fn a_scan_that_runs_out_of_data_is_not_padded_forever() {
    // Sixty-four blocks declared, eight coded, ending on a byte boundary.
    assert_eq!(
        decode_jpeg(&flat_gray(64, 64, &[0; 8], 0)).unwrap_err(),
        ImageError::Invalid
    );
}

#[test]
fn a_thousand_scans_are_refused() {
    let one = flat_gray(8, 8, &[5], 0);
    let sos = one.windows(2).position(|w| w == [0xff, 0xda]).unwrap();
    let mut many = one[..sos].to_vec();
    for _ in 0..1_000 {
        many.extend_from_slice(&one[sos..one.len() - 2]);
    }
    many.extend([0xff, 0xd9]);
    assert_eq!(decode_jpeg(&many).unwrap_err(), ImageError::TooLarge);
}

#[test]
fn oversized_frames_are_refused_before_decoding() {
    assert_eq!(
        decode_jpeg(&flat_gray(8_000, 7_000, &[0], 0)).unwrap_err(),
        ImageError::TooLarge
    );
}

#[test]
fn an_impossible_dc_size_is_refused() {
    let mut bad = flat_gray(8, 8, &[0], 0);
    let dht = bad.windows(2).position(|w| w == [0xff, 0xc4]).unwrap();
    // The first DC symbol, which the only block uses: fifteen extra bits.
    bad[dht + 21] = 15;
    let end = bad.len() - 2;
    bad.splice(end..end, [0, 0, 0]);
    assert_eq!(decode_jpeg(&bad).unwrap_err(), ImageError::Invalid);
}
