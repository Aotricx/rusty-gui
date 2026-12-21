//! Animated sunset. Run live or with `--snapshot <path.png> [--light]`.
use rusty_gui::{platform::headless::HeadlessHost, prelude::*};

// A tiny original pixel-art loop. All coordinates below are source pixels.
fn sunset(t: &Theme) -> Vec<u8> {
    let mut gif = b"GIF89a\xa0\x00\x5a\x00\x82\x00\x00".to_vec();
    let violet = data_color(t, 6);
    let orange = data_color(t, 1);
    let (ink, light) = if t.mode == ThemeMode::Light {
        (t.palette.text, t.palette.bg)
    } else {
        (t.palette.bg, t.palette.text)
    };
    for c in [
        violet.mix(ink, 0.32),
        violet.mix(orange, 0.43),
        orange,
        data_color(t, 3).mix(light, 0.65),
        violet.mix(ink, 0.58),
        violet.mix(ink, 0.8),
        ink,
        data_color(t, 0).mix(ink, 0.38),
    ] {
        gif.extend([c.r, c.g, c.b]);
    }
    gif.extend(b"\x21\xff\x0bNETSCAPE2.0\x03\x01\x00\x00\x00");
    for frame in 0..32 {
        gif.extend([33, 249, 4, 4, 10, 0, 0, 0]);
        gif.extend([44, 0, 0, 0, 0, 160, 0, 90, 0, 0, 3]);
        let mut data = Vec::new();
        for y in 0..90i32 {
            for x in 0..160i32 {
                let dx = x - 91;
                let far = (27 + (x - 38).abs() * 2 / 3).min(28 + (x - 141).abs() / 2);
                let near = (33 + x / 3).min(39 + (159 - x) * 2 / 5);
                let ripple = (x + frame + y * y) % 32;
                let index = if y >= 59 {
                    let wave = ((y * 3 + frame) % 32 - 16).abs() - 8;
                    if (dx + wave).abs() < 8 + (y % 5) && y % 3 != 1 {
                        if y % 3 == 0 { 3 } else { 2 }
                    } else if ripple < 6 && y % 3 == 1 {
                        1
                    } else if y < 70 {
                        7
                    } else {
                        4
                    }
                } else if y >= near {
                    6
                } else if y >= far + 7 {
                    5
                } else if y >= far {
                    4
                } else if dx * dx + (y - 38).pow(2) <= 16 * 16 {
                    3
                } else if y > 43 {
                    2
                } else if y > 21 {
                    1
                } else {
                    0
                };
                // Each literal follows a clear code, so both fit into four bits.
                data.push(8 | index << 4);
            }
        }
        data.push(9);
        for block in data.chunks(255) {
            gif.push(block.len() as u8);
            gif.extend(block);
        }
        gif.push(0);
    }
    gif.push(59);
    gif
}

fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args().collect();
    let theme = if args.iter().any(|arg| arg == "--light") {
        Theme::default_light()
    } else {
        Theme::default_dark()
    };
    let image = AnimatedImage::new(sunset(&theme))
        .map_err(|e| e.to_string())?
        .with_alt("Sunset reflected in a rippling alpine lake");
    let (width, height) = (530, 320);
    if let Some(i) = args.iter().position(|arg| arg == "--snapshot") {
        let path = args.get(i + 1).ok_or("Missing snapshot path")?;
        let mut host = HeadlessHost::new(image, theme, width, height, 2., false);
        let findings = host.audit();
        if !findings.is_empty() {
            return Err(format!("{findings:?}"));
        }
        host.render_to_png(path).map_err(|e| e.to_string())?;
        Ok(())
    } else {
        run_window(
            WindowConfig::desktop("Animated GIF", width, height, theme),
            image,
        )
    }
}
