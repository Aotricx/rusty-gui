//! The players of the operating systems and of browsers behind [`Player`](crate::media::Player).
use crate::media::{Playback, PlayerSource as Source};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_arch = "wasm32")]
mod web;
#[cfg(windows)]
mod windows;

/// Opens `source`, or says for the person why that is not possible here.
pub(crate) fn open(source: &Source) -> Result<Box<dyn Playback>, String> {
    #[cfg(target_os = "linux")]
    return linux::Pipeline::open(source).map(|p| Box::new(p) as Box<dyn Playback>);
    #[cfg(target_os = "macos")]
    return macos::Film::open(source).map(|p| Box::new(p) as Box<dyn Playback>);
    #[cfg(target_arch = "wasm32")]
    return Ok(Box::new(web::Element::open(source)));
    #[cfg(windows)]
    return windows::Engine::open(source).map(|p| Box::new(p) as Box<dyn Playback>);
    #[cfg(not(any(
        target_os = "linux",
        target_os = "macos",
        target_arch = "wasm32",
        windows
    )))]
    {
        let _ = source;
        Err("This device has no player for the application.".into())
    }
}

/// The size `of` has inside `into` pixels, never larger than it is, and even as some decoders want
/// it.
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
fn fit(of: (u32, u32), into: (u32, u32)) -> (u32, u32) {
    let (w, h) = (f64::from(of.0.max(1)), f64::from(of.1.max(1)));
    let scale = (f64::from(into.0) / w).min(f64::from(into.1) / h).min(1.);
    let even = |v: f64| (((v * scale) / 2.).round() as u32 * 2).max(2);
    (even(w), even(h))
}

/// Pixels with blue first, in rows `stride` bytes apart, as a picture nothing shows through.
#[cfg(any(target_os = "macos", windows))]
fn picture_of(
    bgra: &[u8],
    stride: usize,
    (w, h): (u32, u32),
) -> Option<std::sync::Arc<crate::image::ImageData>> {
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for row in bgra.chunks(stride.max(1)).take(h as usize) {
        for p in row.get(..w as usize * 4)?.chunks_exact(4) {
            rgba.extend([p[2], p[1], p[0], 255]);
        }
    }
    crate::image::ImageData::new(w, h, rgba).map(std::sync::Arc::new)
}

#[cfg(test)]
mod tests {
    #[cfg(any(target_os = "linux", target_os = "macos", windows))]
    #[test]
    fn a_film_is_decoded_at_the_size_it_is_shown() {
        assert_eq!(super::fit((1920, 1080), (640, 640)), (640, 360));
        assert_eq!(super::fit((320, 180), (4000, 4000)), (320, 180));
        assert_eq!(super::fit((1080, 1920), (501, 501)), (282, 502));
        assert_eq!(super::fit((4000, 1), (10, 10)), (10, 2));
    }
}
