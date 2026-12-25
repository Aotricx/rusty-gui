//! Fonts of the computer, for documents that name a font and do not bring it along.

/// How a font that is missing looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Look {
    Sans,
    Serif,
    Mono,
}

pub(super) struct Face {
    look: Look,
    #[cfg_attr(not(target_arch = "wasm32"), expect(dead_code))]
    bold: bool,
    #[cfg_attr(not(target_arch = "wasm32"), expect(dead_code))]
    italic: bool,
    #[cfg(not(target_arch = "wasm32"))]
    font: Option<std::sync::Arc<crate::ttf::TrueTypeFont>>,
}

impl Face {
    /// `flags` are those of the document's description of the font.
    pub fn new(name: &str, flags: i64, heavy: bool) -> Self {
        // `ABCDEF+` in front says that only a part of the font was meant to be there.
        let name = name.split_once('+').map_or(name, |(_, name)| name);
        let small = name.to_lowercase();
        let has = |words: &[&str]| words.iter().any(|w| small.contains(w));
        let look = if flags & 1 != 0 || has(&["courier", "mono", "consol", "typewriter"]) {
            Look::Mono
        } else if has(&["arial", "helvetica", "sans", "calibri", "verdana", "tahoma"]) {
            Look::Sans
        } else if flags & 2 != 0
            || has(&[
                "times", "serif", "roman", "georgia", "garamond", "cambria", "book", "palat",
            ])
        {
            Look::Serif
        } else {
            Look::Sans
        };
        let bold = heavy || flags & (1 << 18) != 0 || has(&["bold", "black", "heavy", "demi"]);
        let italic = flags & 64 != 0 || has(&["italic", "oblique"]);
        Self {
            look,
            bold,
            italic,
            #[cfg(not(target_arch = "wasm32"))]
            font: native::find(name, look, bold, italic),
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) use native::shape;

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use super::{Face, Look};
    use crate::cff::Step;
    use crate::font::find_family;
    use crate::font_fallback;
    use crate::pdf::font::Shape;
    use crate::ttf::TrueTypeFont;
    use std::collections::HashMap;
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex, OnceLock, PoisonError};

    type Loaded = Mutex<HashMap<(PathBuf, usize), Option<Arc<TrueTypeFont>>>>;

    fn load(path: PathBuf, index: usize) -> Option<Arc<TrueTypeFont>> {
        static FILES: OnceLock<Loaded> = OnceLock::new();
        let files = FILES.get_or_init(Mutex::default);
        let mut files = files.lock().unwrap_or_else(PoisonError::into_inner);
        files
            .entry((path, index))
            .or_insert_with_key(|(path, index)| {
                let data = std::fs::read(path).ok()?;
                TrueTypeFont::from_bytes(data, *index).map(Arc::new)
            })
            .clone()
    }

    pub fn find(name: &str, look: Look, bold: bool, italic: bool) -> Option<Arc<TrueTypeFont>> {
        let plain = name.split([',', '-']).next().unwrap_or(name);
        let plain = plain
            .trim_end_matches("PSMT")
            .trim_end_matches("PS")
            .trim_end_matches("MT");
        // `TimesNewRoman` is a name of several words.
        let mut spaced = String::new();
        for c in plain.chars() {
            if c.is_ascii_uppercase() && spaced.ends_with(|c: char| c.is_ascii_lowercase()) {
                spaced.push(' ');
            }
            spaced.push(c);
        }
        let like: &[&str] = match look {
            Look::Sans => &[
                "Helvetica",
                "Arial",
                "Liberation Sans",
                "Nimbus Sans",
                "Arimo",
                "Noto Sans",
                "DejaVu Sans",
            ],
            Look::Serif => &[
                "Times New Roman",
                "Times",
                "Liberation Serif",
                "Nimbus Roman",
                "Tinos",
                "Noto Serif",
                "DejaVu Serif",
            ],
            Look::Mono => &[
                "Courier New",
                "Courier",
                "Liberation Mono",
                "Nimbus Mono PS",
                "Cousine",
                "DejaVu Sans Mono",
            ],
        };
        [plain, &spaced]
            .into_iter()
            .chain(like.iter().copied())
            .filter(|n| !n.is_empty())
            .find_map(|name| {
                let family = find_family(name)?;
                let face = family.face(if bold { 700 } else { 400 }, italic)?;
                load(face.path.clone(), face.collection_index)
            })
    }

    impl Face {
        /// The font with this character and its glyph there.
        fn glyph(&self, c: char, take: &mut dyn FnMut(&TrueTypeFont, u16)) {
            let own = self.font.as_ref();
            if let Some((font, id)) = own.and_then(|f| Some((f, f.drawable(c)?))) {
                return take(font, id);
            }
            if let Some((face, id)) = font_fallback::resolve(c) {
                if let Some(font) = font_fallback::face(face) {
                    take(font, id);
                }
            }
        }
        pub fn width(&self, c: char) -> f32 {
            let mut width = if self.look == Look::Mono { 0.6 } else { 0.5 };
            self.glyph(c, &mut |font, id| width = font.advance_px(id, 1.));
            width
        }
    }

    pub fn shape(face: &Face, c: char) -> Option<Shape> {
        let mut steps = Vec::new();
        face.glyph(c, &mut |font, id| {
            let s = 1. / font.units_per_em();
            steps = font.outline(id);
            for step in &mut steps {
                match step {
                    Step::Move(x, y) | Step::Line(x, y) => {
                        *x *= s;
                        *y *= s;
                    }
                    Step::Curve(c) => c.iter_mut().for_each(|v| *v *= s),
                }
            }
        });
        (!steps.is_empty()).then(|| Shape::Outline(Arc::new(steps)))
    }
}

/// A browser gives no outlines. It paints the letter large, and the page scales that down.
#[cfg(target_arch = "wasm32")]
mod browser {
    use super::{Face, Look};
    use crate::pdf::font::{Mask, Shape};
    use std::sync::Arc;

    /// Pixels to the em. A letter of a page is rarely larger.
    const EM: f32 = 96.;
    /// Room around the letter for what hangs over: left, above the line, and the whole size.
    const LEFT: u32 = 32;
    const ABOVE: u32 = 104;
    const HEIGHT: u32 = 148;

    #[link(wasm_import_module = "env")]
    unsafe extern "C" {
        /// Paints one letter on its line and writes how much of each pixel it covers. Returns how
        /// wide it is. Without a place to write to it only measures.
        fn rg_letter(
            letter: u32,
            face: i32,
            em: f32,
            left: u32,
            above: u32,
            width: u32,
            height: u32,
            out: *mut u8,
        ) -> f32;
    }

    impl Face {
        fn number(&self) -> i32 {
            let look = match self.look {
                Look::Mono => 1024,
                Look::Serif => 4096,
                Look::Sans => 8192,
            };
            look + if self.italic { 2048 } else { 0 } + if self.bold { 700 } else { 400 }
        }
        pub fn width(&self, c: char) -> f32 {
            let out = std::ptr::null_mut();
            // SAFETY: a synchronous import that never calls back. Without a place it writes nothing.
            let width = unsafe { rg_letter(c.into(), self.number(), EM, 0, 0, 0, 0, out) };
            width / EM
        }
    }

    pub fn shape(face: &Face, c: char) -> Option<Shape> {
        if c.is_whitespace() || c.is_control() {
            return None;
        }
        let width = (face.width(c).clamp(0.2, 4.) * EM) as u32 + LEFT * 2;
        let mut data = vec![0u8; (width * HEIGHT) as usize];
        // SAFETY: a synchronous import that never calls back. It writes `width * HEIGHT` bytes at
        // `data`, which is how long that is.
        unsafe {
            rg_letter(
                c.into(),
                face.number(),
                EM,
                LEFT,
                ABOVE,
                width,
                HEIGHT,
                data.as_mut_ptr(),
            );
        }
        Some(Shape::Mask(Arc::new(Mask {
            width: width as usize,
            height: HEIGHT as usize,
            place: [-(LEFT as f32) / EM, ABOVE as f32 / EM, 1. / EM],
            data,
        })))
    }
}
#[cfg(target_arch = "wasm32")]
pub(super) use browser::shape;
