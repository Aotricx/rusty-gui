//! Bounded decoding, media widget probes and encoding limits.
use rusty_gui::{
    Color, Theme,
    image::*,
    platform::headless::HeadlessHost,
    png,
    scene::ImageData,
    widgets::{
        image::{ContentFit, Image},
        qr_code::{ErrorCorrection, QrCode},
    },
};
use std::sync::Arc;

#[test]
fn immutable_buffers_and_portable_pixmaps() {
    assert!(ImageData::new(1, 1, vec![0; 3]).is_none());
    for (w, h) in [(0, 2), (2, 0), (u32::MAX, u32::MAX), (16384, 16384)] {
        let data = ImageData::from_solid(w, h, Color::WHITE);
        assert!(data.is_empty());
        assert_eq!(data.size_bytes(), 0);
    }
    let data = decode_ppm(b"P3\n# header\n1 1 15\n15 0 5").unwrap();
    assert_eq!(data.rgba(), [255, 0, 85, 255]);
    assert_eq!(
        decode_ppm(b"P6\n1 1 255\n #\n").unwrap().rgba(),
        [32, 35, 10, 255]
    );
    assert!(decode_ppm(b"P3 1 1 1 2 0 0").is_err());
    assert!(decode_ppm(b"P6 16777216 1024 255\n").is_err());
}
#[test]
fn png_roundtrip_and_integrity() {
    let rgba = vec![17; 257 * 130 * 4];
    let bytes = png::encode_rgba(257, 130, &rgba);
    let decoded = decode_png(&bytes).unwrap();
    assert_eq!((decoded.width(), decoded.height()), (257, 130));
    assert_eq!(decoded.rgba(), rgba);
    // The screenshot tool of some phones cuts a picture and leaves the end of the old file behind.
    let cut = [&bytes[..], &[7; 300]].concat();
    assert_eq!(decode_png(&cut).unwrap().rgba(), rgba);
    let mut small = png::encode_rgba(1, 1, &[1, 2, 3, 4]);
    for i in 0..small.len() {
        assert!(decode_png(&small[..i]).is_err());
    }
    small[42] ^= 1;
    assert!(decode_png(&small).is_err());
}
/// A PNG of the given header fields around unpacked, filtered rows.
fn png_of(
    size: [u32; 2],
    depth: u8,
    kind: u8,
    interlaced: bool,
    key: &[u8],
    rows: &[u8],
) -> Vec<u8> {
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut chunk = |tag: &[u8], data: &[u8]| {
        out.extend((data.len() as u32).to_be_bytes());
        let body = [tag, data].concat();
        let crc = body.iter().fold(!0u32, |crc, &b| {
            (0..8).fold(crc ^ u32::from(b), |c, _| {
                (c >> 1) ^ (0xedb8_8320 * (c & 1))
            })
        });
        out.extend(&body);
        out.extend((!crc).to_be_bytes());
    };
    let [w, h] = size.map(u32::to_be_bytes);
    let more = [depth, kind, 0, 0, u8::from(interlaced)];
    chunk(b"IHDR", &[&w[..], &h, &more].concat());
    if kind == 3 {
        chunk(b"PLTE", &[1, 2, 3, 40, 50, 60, 70, 80, 90]);
    }
    if !key.is_empty() {
        chunk(b"tRNS", key);
    }
    let (a, b) = rows.iter().fold((1u32, 0u32), |(a, b), &v| {
        let a = (a + u32::from(v)) % 65_521;
        (a, (b + a) % 65_521)
    });
    let len = (rows.len() as u16).to_le_bytes();
    let head = [0x78, 1, 1, len[0], len[1], !len[0], !len[1]];
    chunk(
        b"IDAT",
        &[&head, rows, &(b << 16 | a).to_be_bytes()].concat(),
    );
    chunk(b"IEND", b"");
    out
}
#[test]
fn png_of_every_sample_size_is_read() {
    // What picture editors and tools that shrink pictures write.
    let gray = |v: u8| [v, v, v, 255];
    for (depth, kind, size, key, rows, wanted) in [
        (
            1,
            0,
            [10, 1],
            &[][..],
            &[0, 0b1010_0000, 0b0100_0000][..],
            { [255, 0, 255, 0, 0, 0, 0, 0, 0, 255].map(gray).concat() },
        ),
        (
            2,
            0,
            [4, 1],
            &[],
            &[0, 0b0001_1011],
            [0, 85, 170, 255].map(gray).concat(),
        ),
        // The second row repeats the one above it.
        (
            4,
            0,
            [2, 2],
            &[],
            &[0, 0x1f, 2, 0],
            [17, 255, 17, 255].map(gray).concat(),
        ),
        (
            4,
            0,
            [2, 1],
            &[0, 15],
            &[0, 0x1f],
            vec![17, 17, 17, 255, 255, 255, 255, 0],
        ),
        (2, 3, [3, 1], &[255, 9], &[0, 0b0110_0000], {
            vec![40, 50, 60, 9, 70, 80, 90, 255, 1, 2, 3, 255]
        }),
        (
            16,
            0,
            [2, 1],
            &[],
            &[0, 0x80, 0x80, 0, 0x7f],
            [128, 0].map(gray).concat(),
        ),
        // Only the whole sample counts as the transparent color.
        (
            16,
            2,
            [2, 1],
            &[1, 1, 2, 2, 3, 3],
            { &[0, 1, 1, 2, 2, 3, 3, 1, 1, 2, 2, 3, 4] },
            vec![1, 2, 3, 0, 1, 2, 3, 255],
        ),
        (16, 4, [1, 1], &[], &[0, 9, 9, 40, 40], vec![9, 9, 9, 40]),
        // Each byte adds to the one a pixel of eight bytes before it.
        (
            16,
            6,
            [2, 1],
            &[],
            { &[1, 1, 1, 2, 2, 3, 3, 4, 4, 1, 1, 1, 1, 1, 1, 1, 1] },
            vec![1, 2, 3, 4, 2, 3, 4, 5],
        ),
    ] {
        let decoded = decode_png(&png_of(size, depth, kind, false, key, rows));
        let decoded = decoded.unwrap_or_else(|e| panic!("depth {depth}, kind {kind}: {e}"));
        assert_eq!(decoded.rgba(), wanted, "depth {depth}, kind {kind}");
    }
    for (depth, kind) in [(4, 2), (16, 3), (3, 0), (0, 0), (32, 6)] {
        let refused = decode_png(&png_of([1, 1], depth, kind, false, &[], &[0; 9]));
        assert_eq!(
            refused,
            Err(ImageError::Unsupported),
            "depth {depth}, kind {kind}"
        );
    }
}
#[test]
fn an_interlaced_png_is_put_together() {
    // The pass each pixel of a block of 8 by 8 comes in, as the format defines it.
    const PASS: [&[u8; 8]; 8] = [
        b"16462646",
        b"77777777",
        b"56565656",
        b"77777777",
        b"36463646",
        b"77777777",
        b"56565656",
        b"77777777",
    ];
    let value = |x: u32, y: u32| (y * 20 + x) as u8;
    for (w, h) in [(1, 1), (3, 2), (4, 5), (8, 8), (19, 11)] {
        for depth in [4, 8, 16] {
            let mut rows = Vec::new();
            for pass in b'1'..=b'7' {
                for y in 0..h {
                    let line = PASS[y as usize % 8];
                    let there = (0..w).filter(|x| line[*x as usize % 8] == pass);
                    let row: Vec<u8> = there.map(|x| value(x, y)).collect();
                    if row.is_empty() {
                        continue;
                    }
                    rows.push(0);
                    match depth {
                        4 => rows.extend(
                            row.chunks(2)
                                .map(|v| (v[0] % 16) << 4 | v.get(1).map_or(0, |v| v % 16)),
                        ),
                        8 => rows.extend(row),
                        _ => rows.extend(row.iter().flat_map(|&v| [v, v])),
                    }
                }
            }
            let decoded = decode_png(&png_of([w, h], depth, 0, true, &[], &rows)).unwrap();
            let found: Vec<u8> = decoded.rgba().chunks(4).map(|p| p[0]).collect();
            let at = |(x, y)| {
                if depth == 4 {
                    value(x, y) % 16 * 17
                } else {
                    value(x, y)
                }
            };
            let wanted: Vec<u8> = (0..h)
                .flat_map(|y| (0..w).map(move |x| (x, y)))
                .map(at)
                .collect();
            assert_eq!(found, wanted, "{w} by {h}, depth {depth}");
        }
    }
}
#[test]
fn bmp_rows_padding_and_alpha() {
    for depth in [24, 32] {
        let mut bmp = vec![0; 62];
        bmp[..2].copy_from_slice(b"BM");
        for (off, v) in [
            (2, 62u32),
            (10, 54),
            (14, 40),
            (18, 1),
            (22, 2),
            (26, 1),
            (28, depth),
        ] {
            bmp[off..off + 4].copy_from_slice(&v.to_le_bytes());
        }
        bmp[54..].copy_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8]);
        let result = decode_bmp(&bmp).unwrap();
        assert_eq!(
            result.rgba(),
            if depth == 24 {
                [7, 6, 5, 255, 3, 2, 1, 255]
            } else {
                [7, 6, 5, 8, 3, 2, 1, 4]
            }
        );
        for i in 0..bmp.len() {
            assert!(decode_bmp(&bmp[..i]).is_err());
        }
    }
}
#[test]
fn media_probes() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            for mode in [
                ContentFit::Contain,
                ContentFit::Cover,
                ContentFit::Fill,
                ContentFit::ScaleDown,
                ContentFit::None,
            ] {
                let image = Image::new(Arc::new(ImageData::from_solid(320, 130, Color::WHITE)))
                    .with_fit(mode)
                    .with_alt("Snow")
                    .with_opacity(0.5);
                let mut h = HeadlessHost::new(image, theme.clone(), 240, 180, 1.5, compact);
                assert!(h.audit().is_empty());
                let pix = h.render();
                assert_ne!(pix.pixel(180, 135), theme.palette.bg);
            }
            let qr = QrCode::new("https://example.com").unwrap();
            let (dark, light) = qr.colors(&theme);
            assert!(dark.contrast_ratio(light) >= 4.5);
            let mut h = HeadlessHost::new(qr, theme.clone(), 240, 180, 1.5, compact);
            assert!(h.audit().is_empty());
            let p = h.render();
            assert!(p.data.chunks_exact(4).all(|v| {
                [dark, light, theme.palette.bg]
                    .iter()
                    .any(|c| v == [c.r, c.g, c.b, 255])
            }));
        }
    }
}
// Independent byte fixtures generated with standard zlib, including backreferences.
#[test]
fn png_color_models_filters_and_deflate_limits() {
    let dynamic: &[u8] = &[
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 10, 240, 0, 0, 0, 1, 8,
        0, 0, 0, 0, 39, 95, 36, 118, 0, 0, 0, 34, 73, 68, 65, 84, 120, 156, 237, 197, 193, 17, 0,
        32, 8, 0, 160, 172, 212, 253, 55, 118, 15, 15, 62, 156, 184, 239, 103, 181, 36, 73, 146,
        180, 178, 1, 69, 18, 43, 193, 77, 1, 155, 49, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
    ];

    let decoded = decode_png(dynamic).unwrap();
    for (i, px) in decoded.rgba().chunks_exact(4).enumerate() {
        let v = (i % 7 + 1) as u8;
        assert_eq!(px, [v, v, v, 255]);
    }
    let filtered: &[u8] = &[
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 2, 0, 0, 0, 5, 8, 0,
        0, 0, 0, 74, 216, 98, 64, 0, 0, 0, 23, 73, 68, 65, 84, 120, 156, 99, 224, 226, 97, 228, 98,
        98, 98, 96, 96, 102, 101, 100, 97, 96, 0, 0, 2, 18, 0, 51, 182, 102, 176, 226, 0, 0, 0, 0,
        73, 69, 78, 68, 174, 66, 96, 130,
    ];

    assert_eq!(
        decode_png(filtered).unwrap().rgba(),
        [10, 10, 10, 255, 12, 12, 12, 255].repeat(5)
    );
    let indexed: &[u8] = &[
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 2, 0, 0, 0, 1, 8, 3,
        0, 0, 0, 195, 252, 143, 184, 0, 0, 0, 6, 80, 76, 84, 69, 2, 4, 6, 8, 10, 12, 197, 14, 20,
        193, 0, 0, 0, 1, 116, 82, 78, 83, 16, 93, 81, 200, 2, 0, 0, 0, 11, 73, 68, 65, 84, 120,
        156, 99, 96, 96, 4, 0, 0, 4, 0, 2, 191, 122, 63, 74, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66,
        96, 130,
    ];

    assert_eq!(
        decode_png(indexed).unwrap().rgba(),
        [2, 4, 6, 16, 8, 10, 12, 255]
    );
    let gray_alpha: &[u8] = &[
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 4,
        0, 0, 0, 181, 28, 12, 2, 0, 0, 0, 11, 73, 68, 65, 84, 120, 156, 99, 224, 212, 0, 0, 0, 61,
        0, 50, 174, 137, 125, 134, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
    ];

    assert_eq!(decode_png(gray_alpha).unwrap().rgba(), [9, 9, 9, 40]);
    let rgb: &[u8] = &[
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 2,
        0, 0, 0, 144, 119, 83, 222, 0, 0, 0, 6, 116, 82, 78, 83, 0, 1, 0, 2, 0, 3, 201, 75, 171,
        245, 0, 0, 0, 12, 73, 68, 65, 84, 120, 156, 99, 96, 100, 98, 6, 0, 0, 14, 0, 7, 215, 111,
        228, 120, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
    ];

    assert_eq!(decode_png(rgb).unwrap().rgba(), [1, 2, 3, 0]);
    let bomb: &[u8] = &[
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 0,
        0, 0, 0, 58, 126, 155, 85, 0, 0, 0, 39, 73, 68, 65, 84, 120, 156, 237, 193, 49, 1, 0, 0, 0,
        194, 160, 245, 79, 109, 12, 31, 160, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 128, 183,
        1, 64, 0, 0, 1, 150, 242, 16, 18, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
    ];
    let oversized: &[u8] = &[
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 255, 255, 255, 255, 0, 0, 0,
        1, 8, 0, 0, 0, 0, 37, 55, 73, 22, 0, 0, 0, 10, 73, 68, 65, 84, 120, 156, 99, 96, 0, 0, 0,
        2, 0, 1, 72, 175, 164, 113, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
    ];
    let invalid_filter: &[u8] = &[
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 0,
        0, 0, 0, 58, 126, 155, 85, 0, 0, 0, 10, 73, 68, 65, 84, 120, 156, 99, 101, 0, 0, 0, 12, 0,
        6, 142, 109, 51, 127, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
    ];
    let adler: &[u8] = &[
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 0,
        0, 0, 0, 58, 126, 155, 85, 0, 0, 0, 10, 73, 68, 65, 84, 120, 156, 99, 96, 0, 0, 0, 2, 0, 0,
        63, 168, 148, 231, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
    ];

    for bad in [bomb, oversized, invalid_filter, adler] {
        assert!(decode_png(bad).is_err());
    }
    assert_eq!(decode_png(bomb), Err(ImageError::TooLarge));
}

#[test]
fn fit_modes_map_before_clipping() {
    use rusty_gui::{Rect, Size};
    let frame = Rect::new(0., 0., 100., 100.);
    let source = Size::new(40., 20.);
    assert_eq!(
        ContentFit::Contain.bounds(source, frame),
        Rect::new(0., 25., 100., 50.)
    );
    assert_eq!(
        ContentFit::Cover.bounds(source, frame),
        Rect::new(-50., 0., 200., 100.)
    );
    assert_eq!(ContentFit::Fill.bounds(source, frame), frame);
    assert_eq!(
        ContentFit::ScaleDown.bounds(source, frame),
        Rect::new(30., 40., 40., 20.)
    );
    assert_eq!(
        ContentFit::None.bounds(Size::new(200., 200.), frame),
        Rect::new(-50., -50., 200., 200.)
    );
}

#[test]
fn bmp_rgba_bitfields() {
    let mut bmp = vec![0; 74];
    bmp[..2].copy_from_slice(b"BM");
    for (offset, value) in [
        (2, 74u32),
        (10, 70),
        (14, 56),
        (18, 1),
        (22, 1),
        (26, 1 | (32 << 16)),
        (30, 3),
        (54, 255),
        (58, 255 << 8),
        (62, 255 << 16),
        (66, 255 << 24),
    ] {
        bmp[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }
    bmp[70..].copy_from_slice(&[11, 22, 33, 44]);
    assert_eq!(decode_bmp(&bmp).unwrap().rgba(), [11, 22, 33, 44]);
    bmp[54] = 0;
    assert!(decode_bmp(&bmp).is_err());
}

// Fingerprints of maximum-capacity symbols independently decoded with a native QR reader.
// Include every module so regressions in placement, interleaving or parity fail this test.
#[test]
fn qr_version_boundaries() {
    use ErrorCorrection::*;
    for (level, capacities, expected) in [
        (
            L,
            [17, 32, 53, 78, 106, 134, 154, 192, 230, 271],
            [
                0x3f312171, 0xf8723b83, 0x97281f05, 0xf8b99ff0, 0xc128d1e3, 0x7c936752, 0xd8fede54,
                0x9a6c48ba, 0xd45171ee, 0x28b1a080,
            ],
        ),
        (
            M,
            [14, 26, 42, 62, 84, 106, 122, 152, 180, 213],
            [
                0x465393d3, 0xdb832ad5, 0x750ea7e5, 0xa16bcd63, 0x70263b8d, 0x09ffc1eb, 0x2ef033dc,
                0x9aad6e7e, 0x8fa57714, 0xa099c356,
            ],
        ),
        (
            Q,
            [11, 20, 32, 46, 60, 74, 86, 108, 130, 151],
            [
                0x7b9e6d81, 0x8f835fd3, 0x292adabb, 0xd9b4ad48, 0x46517f9f, 0x8002402e, 0x31266e56,
                0xe3b8f62c, 0x26dad853, 0x21a9077a,
            ],
        ),
        (
            H,
            [7, 14, 24, 34, 44, 58, 64, 84, 98, 119],
            [
                0x3788ed6b, 0xe758749d, 0x50c8ec6f, 0x00e2f29e, 0x5286a8fd, 0x6e0a53f5, 0x041fd5a6,
                0xae55e4ae, 0x7047e1db, 0x473cd8e6,
            ],
        ),
    ] {
        for (i, capacity) in capacities.into_iter().enumerate() {
            let code = QrCode::encode(&vec![b'a'; capacity], level).unwrap();
            assert_eq!(code.version(), i + 1);
            let n = code.size();
            let hash = (0..n * n).fold(0x811c9dc5u32, |h, k| {
                (h ^ u32::from(code.module(k % n, k / n))).wrapping_mul(0x01000193)
            });
            assert_eq!(hash, expected[i], "{level:?} version {}", i + 1);
        }
        assert!(QrCode::encode(&vec![0; capacities[9] + 1], level).is_err());
    }
}

#[test]
fn a_twelve_megapixel_png_round_trips() {
    let (w, h) = (4_000, 3_000);
    let rgba: Vec<u8> = (0..w * h * 4).map(|i| (i % 251) as u8).collect();
    let bytes = png::encode_rgba(w, h, &rgba);
    assert_eq!(decode_png(&bytes).unwrap().rgba(), rgba);
}

#[test]
fn a_qr_payload_stays_out_of_its_name_and_debug_output() {
    use rusty_gui::{Rect, UiContext, Widget};
    let mut qr = QrCode::new("https://example.com/pair?token=s3cretvalue").unwrap();
    let theme = Theme::default_dark();
    let ctx = UiContext {
        theme: &theme,
        compact: false,
        scale_factor: 2.,
        focused: None,
        focus_visible: false,
    };
    let node = qr.layout(Rect::new(0., 0., 200., 200.), &ctx);
    assert_eq!(node.label, "QR code");
    let debug = format!("{qr:?}");
    assert!(
        !debug.contains("s3cretvalue") && !debug.contains("cells"),
        "{debug}"
    );
}

#[test]
fn a_picture_in_a_narrow_column_keeps_its_shape() {
    use rusty_gui::{Column, Insets, Text, Widget};
    let data = Arc::new(ImageData::from_solid(800, 400, Color::WHITE));
    let picture = Image::new(data);
    let id = picture.id();
    let page = Column::new().push(picture).push(Text::new("Below it"));
    let theme = Theme::default_light();
    let border = theme.border_width();
    let mut host = HeadlessHost::new(page, theme, 400, 700, 1., false).with_padding(Insets::ZERO);
    let page = host.layout();
    let bounds = page.children.iter().find(|n| n.id == id).unwrap().bounds;
    let inner = bounds.inflate(-border);
    assert_eq!(bounds.width, 400.);
    assert!((inner.width / inner.height - 2.).abs() < 0.02, "{inner:?}");
    assert!(host.audit().is_empty());
}
