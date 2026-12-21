//! PNG image clipboard round-trips.

use rusty_gui::clipboard::{Clipboard, MemoryClipboard, SystemClipboard};
use rusty_gui::error::ClipboardError;
use rusty_gui::scene::ImageData;
use rusty_gui::{decode_png, png::encode_png};

fn sample_rgba() -> Vec<u8> {
    (0..4 * 3 * 4).map(|i| (i * 7) as u8).collect()
}

fn sample_png() -> Vec<u8> {
    encode_png(4, 3, &sample_rgba())
}

fn assert_sample(png: &[u8]) {
    let Ok(decoded) = decode_png(png) else {
        panic!("clipboard bytes are not a valid PNG");
    };
    assert_eq!(Some(decoded), ImageData::new(4, 3, sample_rgba()));
}

#[test]
fn memory_clipboard_round_trips_png_bytes() {
    let mut cb = MemoryClipboard::new();
    assert_eq!(cb.read_image().expect("empty"), None);
    let png = sample_png();
    cb.write_image(&png).expect("write");
    let back = cb.read_image().expect("read").expect("image present");
    assert_eq!(back, png);
    assert_sample(&back);
}

#[test]
fn rejects_non_png_data_and_text_replaces_image() {
    let mut cb = MemoryClipboard::new();
    assert!(matches!(
        cb.write_image(b"not a png"),
        Err(ClipboardError::Failed(_))
    ));
    assert_eq!(cb.read_image().expect("read"), None);
    cb.write_image(&sample_png()).expect("write");
    cb.write_text("hello").expect("text");
    assert_eq!(
        cb.read_image().expect("read"),
        None,
        "writing text clears the image"
    );
    assert_eq!(cb.read_text().expect("read"), Some("hello".into()));
    cb.write_image(&sample_png()).expect("write");
    assert_eq!(cb.read_text().expect("read"), None);
    cb.clear();
    assert_eq!(cb.read_image().expect("read"), None);
}

#[test]
fn text_only_backends_report_images_unsupported() {
    struct TextOnly;
    impl Clipboard for TextOnly {
        fn read_text(&mut self) -> Result<Option<String>, ClipboardError> {
            Ok(None)
        }
        fn write_text(&mut self, _: &str) -> Result<(), ClipboardError> {
            Ok(())
        }
    }
    let mut cb = TextOnly;
    assert_eq!(cb.read_image().expect("default"), None);
    assert!(matches!(
        cb.write_image(&sample_png()),
        Err(ClipboardError::Unavailable(_))
    ));
}

/// Touches the real system pasteboard, so it only runs on request:
/// `cargo test --test clipboard_image -- --ignored`. The previous text is restored.
#[test]
#[ignore = "mutates the real system clipboard"]
fn system_clipboard_round_trips_png() {
    let mut cb = SystemClipboard::new();
    let saved = cb.read_text().ok().flatten();
    let png = sample_png();
    cb.write_image(&png).expect("write");
    let back = cb.read_image().expect("read");
    if let Some(text) = saved {
        let _ = cb.write_text(&text);
    }
    #[cfg(target_os = "macos")]
    {
        let back = back.expect("image present on macOS");
        assert_sample(&back);
    }
    #[cfg(not(target_os = "macos"))]
    assert_eq!(back, Some(png));
}
