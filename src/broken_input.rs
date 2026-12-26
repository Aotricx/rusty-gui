//! Damaged input for the readers that `tests/broken_input.rs` cannot reach: they are not public.

#[path = "../tests/common/broken.rs"]
mod broken;

use crate::shaping::Letter;
use crate::text::arabic::{Form, Script};
use crate::ttf::{TrueTypeFont, testfont};

/// Tries `read` with damage to `samples`.
pub(crate) fn check(name: &str, rounds: usize, samples: Vec<Vec<u8>>, read: impl Fn(&[u8]) + Sync) {
    let reader = broken::Reader {
        name,
        samples,
        openers: &[],
        rounds,
        memory: 0,
        mend: |_| {},
        read: &read,
    };
    broken::try_reader(&reader, None);
}

/// A folder another program drops, as X11 hands it over.
#[cfg(all(unix, not(target_os = "macos")))]
#[test]
fn lists_of_files() {
    let list =
        b"# a remark\r\nfile:///tmp/a%20b.txt\r\nfile://localhost/x\r\nhttps://example.com/%zz\r\n";
    check("uri-list", 1000, vec![list.to_vec()], |data| {
        let _ = crate::platform::uri_list::parse(data);
    });
}

fn use_font(data: Vec<u8>) {
    if let Some(font) = crate::color_font::ColorFont::read(data.clone()) {
        for cluster in ["👋", "👩‍👩‍👧", "🇩🇪", "a"] {
            let _ = (font.has(cluster), font.draw(cluster, 20.));
        }
    }
    let Some(font) = TrueTypeFont::from_bytes(data, 0).map(TrueTypeFont::with_pairs) else {
        return;
    };
    let _ = font.tracking(14.);
    let varied = font.varied(&[(*b"wght", 650.), (*b"opsz", 17.)]);
    for font in [Some(font), varied].into_iter().flatten() {
        for letter in ['A', 'é', 'W', 'س', 'ن', 'א', '👋'] {
            let id = font.glyph_index(letter);
            let _ = (font.advance_px(id, 14.), font.kerning_px(id, id, 14.));
            let _ = font.rasterize(id, 14., 0.);
        }
        for (text, script) in [("سلام مُحَمَّد", Script::Arabic), ("שָׁלוֹם", Script::Hebrew)]
        {
            let letters = text.chars().enumerate().map(|(part, ch)| Letter {
                ch,
                part,
                through: part,
                form: Form::Medial,
            });
            let _ = font.shape(&letters.collect::<Vec<_>>(), script, true);
        }
    }
}

#[test]
fn small_fonts() {
    let mut kern = vec![0, 0, 0, 1, 0, 0, 0, 20, 0, 1, 0, 1, 0, 0, 0, 0, 0, 0];
    kern.extend([0, 1, 0, 1, 0xff, 0xce]);
    let glyphs = [testfont::square(), testfont::square()];
    let font = testfont::build(&['A', 'W', 'é'], 1000, &glyphs, Some(kern));
    check("small-fonts", 1000, vec![font], |data| {
        use_font(data.to_vec())
    });
}

/// Whole fonts, for a longer search: `RUSTY_GUI_BROKEN_FONTS=<file>:<file>`. A font is too large
/// for damage at any place to matter, so the input says what to change near the start of a table.
#[test]
fn whole_fonts() {
    let Ok(files) = std::env::var("RUSTY_GUI_BROKEN_FONTS") else {
        return;
    };
    let fonts: Vec<Vec<u8>> = files
        .split(':')
        .filter_map(|f| std::fs::read(f).ok())
        .collect();
    let tables = |font: &[u8]| -> Vec<usize> {
        let records = font[12..].chunks_exact(16).take(font[5].into());
        records
            .filter_map(|r| r[8..12].try_into().ok())
            .map(|at| u32::from_be_bytes(at) as usize)
            .collect()
    };
    let changes: Vec<u8> = (0..60u8).map(|i| i.wrapping_mul(89)).collect();
    check("whole-fonts", 200, vec![changes], |data| {
        let Some((which, changes)) = data.split_first() else {
            return;
        };
        let mut font = fonts[usize::from(*which) % fonts.len()].clone();
        let tables = tables(&font);
        for change in changes.chunks_exact(5) {
            let reach = [40, 400, 4_000, 60_000][usize::from(change[0] >> 6)];
            let within = usize::from(u16::from_be_bytes([change[1], change[2]])) % reach;
            let at = tables[usize::from(change[0] & 63) % tables.len()] + within;
            if let Some(two) = font.get_mut(at..at + 2) {
                two.copy_from_slice(&change[3..]);
            }
        }
        use_font(font);
    });
}
