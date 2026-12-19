//! Baseline JPEG decoding: a real encoder's output against its source, plus hand-built streams.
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

#[test]
fn rejects_truncated_progressive_and_garbage_input() {
    let good = flat_gray(8, 8, &[5], 0);
    assert_eq!(
        decode_jpeg(&good[..good.len() - 12]).unwrap_err(),
        ImageError::Invalid
    );
    let mut progressive = good.clone();
    let at = progressive
        .windows(2)
        .position(|w| w == [0xff, 0xc0])
        .unwrap();
    progressive[at + 1] = 0xc2;
    assert_eq!(
        decode_jpeg(&progressive).unwrap_err(),
        ImageError::Unsupported
    );
    assert!(decode_jpeg(b"\xff\xd8\xff\xd9").is_err());
    assert!(decode_jpeg(&[0xff, 0xd8, 0xff]).is_err());
}
