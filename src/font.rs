//! Typography engine backed by system TrueType fonts (`src/ttf.rs`) with cached analytical
//! anti-aliased glyph bitmaps and a built-in pure-Rust vector fallback.
//!
//! On macOS this automatically loads Apple San Francisco (`SFNS.ttf`), and on Linux it prefers
//! Adwaita Sans (Inter), Noto Sans, Liberation Sans, or DejaVu Sans — zero third-party crates.

mod families;
pub(crate) mod file;
pub(crate) mod mixed;
pub use families::{
    FontError, FontFace, FontFamily, FontconfigEnv, find_family, fontconfig_dirs,
    installed_families, read_font_file, refresh_installed_families, scan_font_dirs,
    system_font_dirs,
};

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::ops::Range;
use std::path::Path;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};

use crate::geometry::{Point, Size};
use crate::text::bidi::has_rtl;
use crate::ttf::{RasterGlyph, TrueTypeFont};
use file::FontFile;

/// Typographic weight controlling glyph thickness.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum FontWeight {
    /// Body and input text (`400`).
    #[default]
    Regular,
    /// Single-line UI labels (`500`).
    Medium,
    /// Headings and emphasis (`600`).
    SemiBold,
    /// Strong emphasis (`700`). Uses a family's bold face when one is selected.
    Bold,
}

impl FontWeight {
    /// Stroke radius factor used by the built-in vector fallback font.
    #[must_use]
    pub const fn stroke_factor(self) -> f32 {
        match self {
            Self::Regular => 0.044,
            Self::Medium => 0.056,
            Self::SemiBold => 0.070,
            Self::Bold => 0.084,
        }
    }

    /// Extra stem weight in physical pixels for synthetic Medium/SemiBold on single-file TTFs.
    #[must_use]
    pub fn extra_weight_px(self, px_size: f32) -> f32 {
        match self {
            Self::Regular => 0.0,
            Self::Medium => (px_size * 0.022).clamp(0.25, 0.75),
            Self::SemiBold => (px_size * 0.046).clamp(0.55, 1.15),
            Self::Bold => (px_size * 0.066).clamp(0.8, 1.6),
        }
    }

    /// CSS-style numeric weight.
    #[must_use]
    pub const fn class(self) -> u16 {
        match self {
            Self::Regular => 400,
            Self::Medium => 500,
            Self::SemiBold => 600,
            Self::Bold => 700,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct MaskKey {
    face: usize,
    glyph_id: u16,
    px_tenths: u32,
    weight: FontWeight,
}

const CANDIDATES: &[&str] = &[
    // macOS system UI fonts (Apple SF Pro, then Helvetica Neue, then Arial)
    "/System/Library/Fonts/SFNS.ttf",
    "/System/Library/Fonts/HelveticaNeue.ttc",
    "/System/Library/Fonts/Supplemental/Arial.ttf",
    // Linux modern sans-serif UI fonts (Inter / Adwaita Sans, Noto, Liberation, DejaVu)
    "/usr/share/fonts/Adwaita/AdwaitaSans-Regular.ttf",
    "/usr/share/fonts/adwaita-sans-fonts/AdwaitaSans-Regular.ttf",
    "/usr/share/fonts/inter/Inter-Regular.ttf",
    "/usr/share/fonts/noto/NotoSans-Regular.ttf",
    "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
    "/usr/share/fonts/google-noto/NotoSans-Regular.ttf",
    "/usr/share/fonts/google-noto-vf/NotoSans[wght].ttf",
    "/usr/share/fonts/TTF/DejaVuSans.ttf",
    "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans.ttf",
    "/usr/share/fonts/liberation/LiberationSans-Regular.ttf",
    "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
    "/usr/share/fonts/truetype/liberation2/LiberationSans-Regular.ttf",
    "/usr/share/fonts/liberation-sans-fonts/LiberationSans-Regular.ttf",
    "/System/Library/Fonts/Apple Symbols.ttf",
    "/System/Library/Fonts/Supplemental/Arial Unicode.ttf",
    "/System/Library/Fonts/Supplemental/Devanagari Sangam MN.ttc",
    "/System/Library/Fonts/Supplemental/Songti.ttc",
    "/System/Library/Fonts/GeezaPro.ttc",
    "/System/Library/Fonts/PingFang.ttc",
    "/usr/share/fonts/truetype/freefont/FreeSans.ttf",
    "/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc",
    "/usr/share/fonts/truetype/droid/DroidSansFallbackFull.ttf",
    "/usr/share/fonts/truetype/noto/NotoSansArabic-Regular.ttf",
    "/usr/share/fonts/truetype/noto/NotoSansHebrew-Regular.ttf",
    "/usr/share/fonts/truetype/noto/NotoSansDevanagari-Regular.ttf",
    "/usr/share/fonts/truetype/noto/NotoSansSymbols-Regular.ttf",
    "/usr/share/fonts/truetype/noto/NotoSansSymbols2-Regular.ttf",
    "/usr/share/fonts/noto/NotoSansSymbols2-Regular.ttf",
    "/usr/share/fonts/noto/NotoSansArabic-Regular.ttf",
    "/usr/share/fonts/noto/NotoSansDevanagari-Regular.ttf",
    // Windows system UI fonts
    "C:\\Windows\\Fonts\\segoeui.ttf",
    "C:\\Windows\\Fonts\\arial.ttf",
];

/// Fixed-pitch system families for [`FontRole::Mono`] when no family is selected, in order
/// of preference. Each group lists the files of one family; the first readable group wins.
const MONO_CANDIDATES: &[&[&str]] = &[
    // Menlo has real regular, bold and italic faces. The variable SF Mono file only
    // renders its Light default instance here, so it is the fallback.
    &["/System/Library/Fonts/Menlo.ttc"],
    &[
        "/System/Library/Fonts/SFNSMono.ttf",
        "/System/Library/Fonts/SFNSMonoItalic.ttf",
    ],
    &[
        "/usr/share/fonts/TTF/DejaVuSansMono.ttf",
        "/usr/share/fonts/TTF/DejaVuSansMono-Bold.ttf",
        "/usr/share/fonts/TTF/DejaVuSansMono-Oblique.ttf",
        "/usr/share/fonts/TTF/DejaVuSansMono-BoldOblique.ttf",
    ],
    &[
        "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSansMono-Bold.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSansMono-Oblique.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSansMono-BoldOblique.ttf",
    ],
    &[
        "/usr/share/fonts/dejavu-sans-mono-fonts/DejaVuSansMono.ttf",
        "/usr/share/fonts/dejavu-sans-mono-fonts/DejaVuSansMono-Bold.ttf",
        "/usr/share/fonts/dejavu-sans-mono-fonts/DejaVuSansMono-Oblique.ttf",
        "/usr/share/fonts/dejavu-sans-mono-fonts/DejaVuSansMono-BoldOblique.ttf",
    ],
    &[
        "/usr/share/fonts/adwaita-mono-fonts/AdwaitaMono-Regular.ttf",
        "/usr/share/fonts/adwaita-mono-fonts/AdwaitaMono-Bold.ttf",
        "/usr/share/fonts/adwaita-mono-fonts/AdwaitaMono-Italic.ttf",
        "/usr/share/fonts/adwaita-mono-fonts/AdwaitaMono-BoldItalic.ttf",
    ],
    &[
        "/usr/share/fonts/noto/NotoSansMono-Regular.ttf",
        "/usr/share/fonts/noto/NotoSansMono-Bold.ttf",
    ],
    &[
        "/usr/share/fonts/truetype/noto/NotoSansMono-Regular.ttf",
        "/usr/share/fonts/truetype/noto/NotoSansMono-Bold.ttf",
    ],
    &[
        "/usr/share/fonts/liberation/LiberationMono-Regular.ttf",
        "/usr/share/fonts/liberation/LiberationMono-Bold.ttf",
        "/usr/share/fonts/liberation/LiberationMono-Italic.ttf",
        "/usr/share/fonts/liberation/LiberationMono-BoldItalic.ttf",
    ],
    &[
        "/usr/share/fonts/truetype/liberation/LiberationMono-Regular.ttf",
        "/usr/share/fonts/truetype/liberation/LiberationMono-Bold.ttf",
        "/usr/share/fonts/truetype/liberation/LiberationMono-Italic.ttf",
        "/usr/share/fonts/truetype/liberation/LiberationMono-BoldItalic.ttf",
    ],
    &[
        "C:\\Windows\\Fonts\\consola.ttf",
        "C:\\Windows\\Fonts\\consolab.ttf",
        "C:\\Windows\\Fonts\\consolai.ttf",
        "C:\\Windows\\Fonts\\consolaz.ttf",
    ],
    &[
        "C:\\Windows\\Fonts\\CascadiaMono.ttf",
        "C:\\Windows\\Fonts\\CascadiaMonoItalic.ttf",
    ],
];

/// Two more than the known places. The first of them is looked for when none of them has a file,
/// and the second is the font a program brings along ([`set_last_resort`]).
const PLACES: usize = CANDIDATES.len() + 2;
const LAST_RESORT: usize = PLACES - 1;

/// The font for a computer that has none.
static OWN: OnceLock<&'static [u8]> = OnceLock::new();

/// Gives the program a font of its own, as the bytes of a TrueType file, for a computer that has
/// none at all: a small Linux desktop starts without one, and every letter is a box there. It is
/// not looked at while the system has any font. Call it before the first text is measured.
pub fn set_last_resort(font: &'static [u8]) {
    let _ = OWN.set(font);
}

/// Whether the system has no font, so that text is written with the one of [`set_last_resort`] or,
/// without that, in boxes.
#[must_use]
pub fn system_has_none() -> bool {
    !(0..LAST_RESORT).any(|i| face(i).is_some())
}

static FACES: [OnceLock<Option<TrueTypeFont>>; PLACES] = [const { OnceLock::new() }; PLACES];

/// The file and face number of built-in candidate `index`.
fn candidate(index: usize) -> Option<(&'static Path, usize)> {
    static FOUND: OnceLock<Option<(std::path::PathBuf, usize)>> = OnceLock::new();
    if let Some(path) = CANDIDATES.get(index) {
        return Some((Path::new(path), 0));
    }
    if index == LAST_RESORT {
        return None;
    }
    // Every distribution has folders of its own, and text without a font is only boxes.
    FOUND
        .get_or_init(|| {
            if CANDIDATES.iter().any(|path| Path::new(path).is_file()) {
                return None;
            }
            families::text_face(&installed_families()).map(|f| (f.path.clone(), f.collection_index))
        })
        .as_ref()
        .map(|(path, face)| (path.as_path(), *face))
}

fn own_face(needed: bool, own: Option<&[u8]>) -> Option<TrueTypeFont> {
    TrueTypeFont::from_bytes(own.filter(|_| needed)?.to_vec(), 0)
}

#[inline(always)] // As for `resolve`.
fn face(index: usize) -> Option<&'static TrueTypeFont> {
    if index >= FACES.len() {
        // Even slots hold registered faces, odd slots hold system fallbacks.
        let slot = index - FACES.len();
        return if slot % 2 == 0 {
            dynamic_face(slot / 2)
        } else {
            crate::font_fallback::face(slot / 2)
        };
    }
    FACES
        .get(index)?
        .get_or_init(|| {
            if index == LAST_RESORT {
                return own_face(system_has_none(), OWN.get().copied());
            }
            #[cfg(test)]
            FILE_READS.set(FILE_READS.get() + 1);
            let (path, face) = candidate(index)?;
            TrueTypeFont::from_file(FontFile::open(path)?, face)
        })
        .as_ref()
}

#[cfg(test)]
thread_local! {
    static FILE_READS: Cell<usize> = const { Cell::new(0) };
    static SHAPED_LINES: Cell<usize> = const { Cell::new(0) };
}

/// Lines shaped from scratch on this thread.
#[cfg(test)]
pub(crate) fn shaped_lines() -> usize {
    SHAPED_LINES.get()
}

/// Whether built-in candidate `index` is worth reading for `ch`: its `cmap` alone
/// answers, so a character no face has costs no whole file.
fn candidate_may_draw(index: usize, ch: char) -> bool {
    static COVERAGE: [OnceLock<Vec<(u32, u32)>>; PLACES] = [const { OnceLock::new() }; PLACES];
    if FACES[index].get().is_some() {
        return true;
    }
    if index == LAST_RESORT {
        return face(index).is_some();
    }
    let ranges = COVERAGE[index].get_or_init(|| {
        let Some((path, wanted)) = candidate(index) else {
            return Vec::new();
        };
        crate::font_fallback::file_coverage(path, u64::MAX)
            .into_iter()
            .find_map(|(face, ranges)| (face == wanted).then_some(ranges))
            .unwrap_or_default()
    });
    crate::font_fallback::covers(ranges, ch)
}

fn primary() -> Option<usize> {
    static PRIMARY: OnceLock<Option<usize>> = OnceLock::new();
    *PRIMARY.get_or_init(|| (0..FACES.len()).find(|&i| face(i).is_some()))
}

/// Returns whether a supported system TrueType face was found.
#[must_use]
pub fn has_system_truetype() -> bool {
    primary().is_some()
}

#[inline(always)] // Part of the loop over the letters of every plain text.
fn resolve(ch: char, chain: &Chain) -> (usize, u16) {
    if let Some(head) = chain.head {
        if let Some(f) = face(head) {
            let id = f.glyph_index(ch);
            if id != 0 {
                return (head, id);
            }
        }
    }
    let Some(first) = primary() else {
        return (chain.head.unwrap_or(usize::MAX), 0);
    };
    for i in first..FACES.len() {
        if !candidate_may_draw(i, ch) {
            continue;
        }
        if let Some(f) = face(i) {
            let id = f.glyph_index(ch);
            if id != 0 {
                return (i, id);
            }
        }
    }
    // Not in any built-in face: consult the system fallback chain (CoreText cascade on
    // macOS, scanned font folders on Linux, Segoe faces on Windows).
    if let Some((slot, id)) = crate::font_fallback::resolve(ch) {
        return (FACES.len() + slot * 2 + 1, id);
    }
    (first, 0)
}

/// Which text system font a run of text uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum FontRole {
    /// Interface text.
    #[default]
    Ui,
    /// Code, terminals and other fixed-pitch text.
    Mono,
}

/// Upright or italic slant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum FontStyle {
    /// Upright.
    #[default]
    Normal,
    /// Italic or oblique, when the selected family has such a face.
    Italic,
}

/// Names of the families to use for each [`FontRole`]; `None` keeps the built-in default.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FontSettings {
    /// Interface family.
    pub ui: Option<String>,
    /// Monospace family.
    pub mono: Option<String>,
}

struct LoadedFace {
    index: usize,
    weight: u16,
    italic: bool,
    /// What the system calls this face, for text that it draws itself.
    #[cfg(target_os = "macos")]
    name: Option<Arc<str>>,
}
impl LoadedFace {
    fn new(index: usize, weight: u16, italic: bool) -> Self {
        Self {
            index,
            weight,
            italic,
            #[cfg(target_os = "macos")]
            name: face(index).and_then(|f| f.name()).map(Into::into),
        }
    }
}

struct LoadedFamily {
    name: String,
    faces: Vec<LoadedFace>,
}

struct DynamicFace {
    path: std::path::PathBuf,
    collection: usize,
    /// The design of a variable font, or nothing for the default one.
    design: Vec<([u8; 4], f32)>,
    font: Option<&'static TrueTypeFont>,
}

/// Faces loaded at runtime. They are kept for the life of the process (each distinct file is
/// read once), so a `&'static` reference stays valid while glyph caches mention its index.
static DYNAMIC: Mutex<Vec<DynamicFace>> = Mutex::new(Vec::new());
static SELECTION: RwLock<[Option<Arc<LoadedFamily>>; 2]> = RwLock::new([None, None]);
static CUSTOM: AtomicBool = AtomicBool::new(false);
/// The role, slant, own family and room after each letter.
pub(crate) type TextLook = (FontRole, FontStyle, Option<FamilyId>, f32);
/// What [`with_text_style`], [`with_family`] and [`with_letter_spacing`] set on this thread.
pub(crate) fn text_style() -> TextLook {
    CURRENT.get()
}
/// Runs `f` with everything [`text_style`] returned earlier.
pub(crate) fn with_style<R>(style: TextLook, f: impl FnOnce() -> R) -> R {
    let previous = CURRENT.replace(style);
    let result = f();
    CURRENT.set(previous);
    result
}

/// A value that changes whenever the text system's output for the same string could change:
/// font registration or the active role and style. Used by frame damage tracking.
pub(crate) fn tracking_key() -> u64 {
    let (role, style, family, spacing) = CURRENT.get();
    let family = family.map_or(0, |f| u64::from(f.0) + 1);
    // Spread over all bits: plain text has none, which leaves its key as it was.
    let spacing = u64::from(spacing.to_bits()).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    spacing
        ^ (GENERATION.load(Ordering::Relaxed) << 24)
        ^ (family << 8)
        ^ ((role as u64) << 4)
        ^ (style as u64)
}

static GENERATION: AtomicU64 = AtomicU64::new(0);

thread_local! {
    static CURRENT: Cell<TextLook> =
        const { Cell::new((FontRole::Ui, FontStyle::Normal, None, 0.)) };
}

fn dynamic_face(slot: usize) -> Option<&'static TrueTypeFont> {
    DYNAMIC
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(slot)?
        .font
}

/// Reads (once) and registers a family face, returning its face-table index.
fn register_face(face: &FontFace) -> Option<usize> {
    let lock = || DYNAMIC.lock().unwrap_or_else(|e| e.into_inner());
    let same = |d: &DynamicFace| {
        d.path == face.path && d.collection == face.collection_index && d.design.is_empty()
    };
    let known = lock().iter().position(same);
    let slot = match known {
        Some(slot) => slot,
        None => {
            // Read outside the lock: painting looks faces up through it.
            let font = FontFile::open(&face.path)
                .and_then(|file| TrueTypeFont::from_file(file, face.collection_index))
                .map(TrueTypeFont::with_pairs);
            let mut table = lock();
            // Another thread may have registered it meanwhile.
            match table.iter().position(same) {
                Some(slot) => slot,
                None => {
                    table.push(DynamicFace {
                        path: face.path.clone(),
                        collection: face.collection_index,
                        design: Vec::new(),
                        font: font.map(|f| &*Box::leak(Box::new(f))),
                    });
                    table.len() - 1
                }
            }
        }
    };
    lock()[slot].font?;
    Some(FACES.len() + slot * 2)
}

/// Registers another design of the variable font behind the registered face `index`.
fn register_design(index: usize, design: &[([u8; 4], f32)]) -> Option<usize> {
    let slot = (index - FACES.len()) / 2;
    let mut table = DYNAMIC.lock().unwrap_or_else(|e| e.into_inner());
    let (path, collection) = (table.get(slot)?.path.clone(), table[slot].collection);
    let known = table
        .iter()
        .position(|d| d.path == path && d.collection == collection && d.design == design);
    let slot = match known {
        Some(slot) => slot,
        None => {
            let font = table[slot].font?.varied(design)?;
            table.push(DynamicFace {
                path,
                collection,
                design: design.to_vec(),
                font: Some(Box::leak(Box::new(font))),
            });
            table.len() - 1
        }
    };
    Some(FACES.len() + slot * 2)
}

/// The face a run should try first, and how much synthetic weight it still needs.
struct Chain {
    /// The system's name of the face a document asked for.
    #[cfg(target_os = "macos")]
    name: Option<Arc<str>>,
    head: Option<usize>,
    head_weight: FontWeight,
    weight: FontWeight,
}

impl Chain {
    fn current(weight: FontWeight) -> Self {
        let plain = Self {
            #[cfg(target_os = "macos")]
            name: None,
            head: None,
            head_weight: weight,
            weight,
        };
        let (role, style, own, _) = CURRENT.get();
        if let Some(chain) = own
            .and_then(named)
            .and_then(|f| Self::matched(&f, weight, style))
        {
            return chain;
        }
        let selected = CUSTOM
            .load(Ordering::Relaxed)
            .then(|| SELECTION.read().unwrap_or_else(|e| e.into_inner())[role as usize].clone())
            .flatten();
        let Some(family) = selected.or_else(|| {
            if role == FontRole::Mono {
                default_mono()
            } else {
                None
            }
        }) else {
            return plain;
        };
        let want = weight.class();
        let italic = style == FontStyle::Italic;
        let pick = |want_italic: bool| {
            family
                .faces
                .iter()
                .filter(|f| f.italic == want_italic)
                .min_by_key(|f| (f.weight.abs_diff(want), f.weight))
        };
        let chosen = if italic {
            pick(true).or_else(|| pick(false))
        } else {
            pick(false)
        };
        let Some(face) = chosen else {
            return plain;
        };
        // A face that already carries the weight needs no synthetic emboldening.
        let head_weight = if face.weight + 50 >= want {
            FontWeight::Regular
        } else {
            weight
        };
        Self {
            #[cfg(target_os = "macos")]
            name: None,
            head: Some(face.index),
            head_weight,
            weight,
        }
    }

    /// The face of a family a document names, chosen as CSS does: a medium weight prefers the
    /// regular face and a semibold one the bold face, and only a missing bold is imitated.
    fn matched(family: &LoadedFamily, weight: FontWeight, style: FontStyle) -> Option<Self> {
        let want = i32::from(weight.class());
        let italic = style == FontStyle::Italic;
        let distance = |f: &&LoadedFace| {
            let has = i32::from(f.weight);
            // The direction to search first, then how far away the face is.
            let wrong_way = if want >= 600 { has < want } else { has > 500 };
            (f.italic != italic, wrong_way, (has - want).abs())
        };
        let face = family.faces.iter().min_by_key(distance)?;
        let imitate = want >= 600 && face.weight < 600;
        Some(Self {
            #[cfg(target_os = "macos")]
            name: face.name.clone(),
            head: Some(face.index),
            head_weight: if imitate { weight } else { FontWeight::Regular },
            weight,
        })
    }

    fn weight_for(&self, face: usize) -> FontWeight {
        if self.head == Some(face) {
            self.head_weight
        } else {
            self.weight
        }
    }
}

/// The built-in fixed-pitch family for [`FontRole::Mono`], read once from the first
/// readable [`MONO_CANDIDATES`] group, else an installed one. Without it terminal and code cells would take the
/// proportional interface face, whose wide `M` spreads every column apart.
fn default_mono() -> Option<Arc<LoadedFamily>> {
    static DEFAULT: OnceLock<Option<Arc<LoadedFamily>>> = OnceLock::new();
    DEFAULT
        .get_or_init(|| {
            let known = MONO_CANDIDATES.iter().find_map(|group| {
                let faces: Vec<FontFace> = group
                    .iter()
                    .flat_map(|path| read_font_file(std::path::Path::new(path)))
                    .filter(|f| f.monospace)
                    .collect();
                let name = faces.first()?.family.clone();
                load_family(&FontFamily { name, faces }).ok()
            });
            known.or_else(|| load_family(families::mono_family(&installed_families())?).ok())
        })
        .clone()
}

/// The fixed-pitch family [`FontRole::Mono`] uses when none is selected, or `None` when the
/// system has none of the known monospace faces (text then uses the interface face).
#[must_use]
pub fn default_mono_family() -> Option<String> {
    default_mono().map(|f| f.name.clone())
}

/// Drops cached shaping after a fallback face arrives.
pub(crate) fn invalidate_shaping() {
    GENERATION.fetch_add(1, Ordering::Relaxed);
}

/// Incremented every time a family selection changes or a late fallback face arrives. Widgets and hosts that cache text
/// measurements should key them on this value; after changing it call
/// [`WindowHandle::request_redraw`](crate::platform::WindowHandle::request_redraw) so every
/// window lays out again.
#[must_use]
pub fn generation() -> u64 {
    GENERATION.load(Ordering::Relaxed)
}

/// The family name selected for `role`, or `None` for the built-in default.
#[must_use]
pub fn family_name(role: FontRole) -> Option<String> {
    SELECTION.read().unwrap_or_else(|e| e.into_inner())[role as usize]
        .as_ref()
        .map(|f| f.name.clone())
}

/// Selects an installed family by name for `role` (`None` restores the built-in default).
/// Faces are read from disk once. Glyphs the family lacks fall back, per glyph, to the
/// built-in default faces. On error the previous selection stays in effect.
pub fn set_family(role: FontRole, name: Option<&str>) -> Result<(), FontError> {
    match name {
        None => set_family_from(role, None),
        Some(name) => {
            let family = find_family(name).ok_or_else(|| FontError::NotFound(name.to_owned()))?;
            set_family_from(role, Some(&family))
        }
    }
}

/// Like [`set_family`] for a family already obtained from [`installed_families`] or
/// [`scan_font_dirs`] (for example fonts shipped in an app folder).
pub fn set_family_from(role: FontRole, family: Option<&FontFamily>) -> Result<(), FontError> {
    let loaded = match family {
        None => None,
        Some(family) => Some(load_family(family)?),
    };
    {
        let mut selection = SELECTION.write().unwrap_or_else(|e| e.into_inner());
        selection[role as usize] = loaded;
        CUSTOM.store(selection.iter().any(Option::is_some), Ordering::Relaxed);
    }
    GENERATION.fetch_add(1, Ordering::Relaxed);
    Ok(())
}

fn load_family(family: &FontFamily) -> Result<Arc<LoadedFamily>, FontError> {
    let faces: Vec<LoadedFace> = family
        .faces
        .iter()
        .filter_map(|f| Some(LoadedFace::new(register_face(f)?, f.weight, f.italic)))
        .collect();
    if faces.is_empty() {
        return Err(FontError::Unreadable(family.name.clone()));
    }
    Ok(Arc::new(LoadedFamily {
        name: family.name.clone(),
        faces,
    }))
}

/// Applies both families of `settings`, returning the role and error of each one that could
/// not be applied (the others still take effect).
pub fn apply_settings(settings: &FontSettings) -> Vec<(FontRole, FontError)> {
    [
        (FontRole::Ui, &settings.ui),
        (FontRole::Mono, &settings.mono),
    ]
    .into_iter()
    .filter_map(|(role, name)| {
        set_family(role, name.as_deref())
            .err()
            .map(|error| (role, error))
    })
    .collect()
}

/// Runs `f` with every measurement, shaping and drawing call on this thread using `role` and
/// `style`. Widgets that show code or terminal text wrap their layout and paint in this.
pub fn with_text_style<R>(role: FontRole, style: FontStyle, f: impl FnOnce() -> R) -> R {
    with_style((role, style, None, 0.), f)
}

/// An installed family that single runs of text use beside the two [`FontRole`] families, such
/// as one a document names. Selecting it changes no other text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FamilyId(u16);

static NAMED: RwLock<Vec<Arc<LoadedFamily>>> = RwLock::new(Vec::new());

fn named(id: FamilyId) -> Option<Arc<LoadedFamily>> {
    NAMED
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .get(usize::from(id.0))
        .cloned()
}

/// Loads an installed family by name for [`with_family`]. The first call scans the font
/// folders, so a caller that must not wait does this on a worker.
///
/// # Errors
/// The family is not installed or none of its files can be read.
pub fn load_named_family(name: &str) -> Result<FamilyId, FontError> {
    let family = find_family(name).ok_or_else(|| FontError::NotFound(name.to_owned()))?;
    load_family_from(&family)
}

/// [`load_named_family`] for a family already obtained from [`installed_families`],
/// [`scan_font_dirs`] or [`read_font_file`]. A family is kept once, for the life of the process.
///
/// # Errors
/// None of its files can be read, or too many families are loaded.
pub fn load_family_from(family: &FontFamily) -> Result<FamilyId, FontError> {
    keep_family(load_family(family)?)
}

/// The system's own interface family as the system draws it at `size` logical pixels, for
/// [`with_family`]. On macOS that is a design with wider letters for small text and real medium,
/// semibold and bold weights, where [`FontRole::Ui`] draws one design at every size and imitates
/// the heavier weights. Every size up to 17 shares a design. A caller adds
/// [`system_text_spacing`] itself.
///
/// The first call reads the font files, so a caller that must not wait does this on a worker.
///
/// # Errors
/// The system's font is not one with several designs, which is so everywhere but on macOS.
pub fn load_system_text_family(size: f32) -> Result<FamilyId, FontError> {
    system_text(size, &[400, 500, 600, 700])
}

/// [`load_system_text_family`] in a single weight between 100 and 900, such as a light 300, for
/// text that asks for one [`FontWeight`] does not have. Draw it with [`FontWeight::Regular`].
///
/// # Errors
/// As for [`load_system_text_family`].
pub fn load_system_text_weight(size: f32, weight: u16) -> Result<FamilyId, FontError> {
    system_text(size, &[(weight.clamp(100, 900) + 50) / 100 * 100])
}

fn system_text(size: f32, weights: &[u16]) -> Result<FamilyId, FontError> {
    const FILES: [(&str, bool); 2] = [
        ("/System/Library/Fonts/SFNS.ttf", false),
        ("/System/Library/Fonts/SFNSItalic.ttf", true),
    ];
    /// Families by their design and first weight.
    static LOADED: Mutex<[[Option<FamilyId>; 10]; 12]> = Mutex::new([[None; 10]; 12]);
    // The designs stand on whole steps: one between two of them looks like its neighbours.
    let step = (size.clamp(17., 28.) - 17.).round() as usize;
    let loaded = || LOADED.lock().unwrap_or_else(|e| e.into_inner());
    let weights = weights.iter().copied();
    // The family with all usual weights has a place of its own.
    let kind = match weights.clone().next() {
        Some(w) if weights.len() == 1 => usize::from(w / 100).min(9),
        _ => 0,
    };
    if let Some(id) = loaded()[step][kind] {
        return Ok(id);
    }
    let mut faces = Vec::new();
    for (path, italic) in FILES {
        let file = FontFace {
            path: path.into(),
            collection_index: 0,
            family: String::new(),
            style: String::new(),
            weight: 400,
            italic,
            monospace: false,
        };
        let Some(index) = register_face(&file) else {
            continue;
        };
        for weight in weights.clone() {
            let design = [(*b"opsz", 17. + step as f32), (*b"wght", f32::from(weight))];
            if let Some(index) = register_design(index, &design) {
                faces.push(LoadedFace::new(index, weight, italic));
            }
        }
    }
    let name = format!("System text {} {kind}", 17 + step);
    if !faces.iter().any(|f| !f.italic) {
        return Err(FontError::NotFound(name));
    }
    let id = keep_family(Arc::new(LoadedFamily { name, faces }))?;
    loaded()[step][kind] = Some(id);
    Ok(id)
}

/// Room that belongs after every letter of [`load_system_text_family`] at `size`, for
/// [`with_letter_spacing`]. Zero where that family does not exist.
#[must_use]
pub fn system_text_spacing(size: f32) -> f32 {
    let Ok(id) = load_system_text_family(size) else {
        return 0.;
    };
    let first = named(id).and_then(|f| f.faces.first().map(|f| f.index));
    first.and_then(face).map_or(0., |f| f.tracking(size))
}

fn keep_family(loaded: Arc<LoadedFamily>) -> Result<FamilyId, FontError> {
    let same = |f: &LoadedFamily| {
        f.name == loaded.name
            && f.faces.len() == loaded.faces.len()
            && f.faces
                .iter()
                .zip(&loaded.faces)
                .all(|(a, b)| a.index == b.index)
    };
    let mut table = NAMED.write().unwrap_or_else(|e| e.into_inner());
    if let Some(at) = table.iter().position(|f| same(f)) {
        return Ok(FamilyId(at as u16));
    }
    if table.len() >= 4096 {
        return Err(FontError::Unreadable(loaded.name.clone()));
    }
    table.push(loaded);
    Ok(FamilyId((table.len() - 1) as u16))
}

/// Runs `f` with every measurement, shaping and drawing call on this thread using `family` in
/// `style`. Characters the family lacks come from the interface face, as in any other text.
pub fn with_family<R>(family: FamilyId, style: FontStyle, f: impl FnOnce() -> R) -> R {
    with_style((FontRole::Ui, style, Some(family), 0.), f)
}

/// Runs `f` with `spacing` logical pixels of extra room after every letter that is measured or
/// drawn on this thread. Negative values bring letters closer. Text in a browser canvas, where
/// the page measures, is not spaced. Use it inside [`with_family`] or [`with_text_style`], which
/// begin without spacing.
pub fn with_letter_spacing<R>(spacing: f32, f: impl FnOnce() -> R) -> R {
    let (role, style, family, _) = CURRENT.get();
    let spacing = if spacing.is_finite() {
        spacing + 0.
    } else {
        0.
    };
    with_style((role, style, family, spacing), f)
}

/// Vertical measures of a face in logical pixels, as its file states them.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct FontMetrics {
    /// Above the baseline.
    pub ascent: f32,
    /// Below the baseline, positive.
    pub descent: f32,
    /// Extra space the face asks for between lines.
    pub line_gap: f32,
    /// Height of a lowercase `x`.
    pub x_height: f32,
}

/// Measures of the face that [`with_text_style`] or [`with_family`] selects. Without a system
/// face they are those of a typical one.
///
/// [`Canvas::draw_text`](crate::Canvas::draw_text) centers `ascent + descent` in a line box of
/// [`line_height`], so the baseline is `(line_height(size) + ascent - descent) / 2` below its
/// origin.
#[must_use]
pub fn metrics(font_size: f32, weight: FontWeight) -> FontMetrics {
    let head = Chain::current(weight).head.or_else(primary);
    head.and_then(face).map_or(
        FontMetrics {
            ascent: font_size * 0.95,
            descent: font_size * 0.25,
            line_gap: 0.,
            x_height: font_size * 0.5,
        },
        |f| FontMetrics {
            ascent: f.ascent_px(font_size),
            descent: -f.descent_px(font_size),
            line_gap: f.line_gap_px(font_size),
            x_height: f.x_height_px(font_size),
        },
    )
}

/// [`shape_run`] for a specific role and slant.
#[must_use]
pub fn shape_run_styled(
    text: &str,
    font_size: f32,
    weight: FontWeight,
    role: FontRole,
    style: FontStyle,
) -> ShapedRun {
    with_text_style(role, style, || shape_run(text, font_size, weight))
}

/// [`measure_text`] for a specific role and slant.
#[must_use]
pub fn measure_text_styled(
    text: &str,
    font_size: f32,
    weight: FontWeight,
    role: FontRole,
    style: FontStyle,
) -> Size {
    with_text_style(role, style, || measure_text(text, font_size, weight))
}

/// A glyph in visual order with its source cluster in the original UTF-8 string.
#[derive(Debug, Clone, PartialEq)]
pub struct ShapedGlyph {
    /// Source grapheme byte range shared by all glyphs in the cluster.
    pub cluster: Range<usize>,
    /// Stable process-local system face slot, or usize::MAX for vector fallback.
    pub face_index: usize,
    /// Face-local TrueType glyph index. Zero denotes a missing mapping.
    pub glyph_id: u16,
    /// Logical horizontal pen advance, including leading kerning.
    pub advance: f32,
    /// Position relative to the current pen, in logical pixels.
    pub offset: Point,
    hidden: bool,
    /// Whether the system draws the cluster, not a glyph of the face.
    native: bool,
    /// The weight to imitate. Outside of words the face decides.
    weight: FontWeight,
    /// Not zero for the glyphs of a word that is drawn as one picture.
    word: u32,
}

/// A line of glyphs with logical cluster associations.
#[derive(Debug, Clone, PartialEq)]
pub struct ShapedRun {
    /// Glyphs ordered for painting.
    pub glyphs: Vec<ShapedGlyph>,
    /// Total logical advance.
    pub width: f32,
}

/// Longest line whose shaping is retained, in bytes.
const MAX_CACHED_LINE: usize = 16 << 10;
/// Glyphs retained across all of a thread's cached lines.
const MAX_CACHED_GLYPHS: usize = 1 << 17;

/// [`tracking_key`], size bits and weight.
type LineStyle = (u64, u32, FontWeight);

#[derive(Default)]
struct Lines {
    runs: HashMap<LineStyle, HashMap<String, Rc<ShapedRun>>>,
    glyphs: usize,
}

thread_local! {
    static LINES: RefCell<Lines> = RefCell::new(Lines::default());
}

/// Shapes a single line, whose glyphs come out from left to right. Letters of scripts written
/// from right to left stand in the order of the eyes, joined and with their marks; the first
/// letter of the text decides from which side the line runs. Other text is kerned pair by pair.
#[must_use]
pub fn shape_run(text: &str, font_size: f32, weight: FontWeight) -> ShapedRun {
    Rc::unwrap_or_clone(shared_run(text, font_size, weight))
}

/// [`shape_run`] without a copy of what is known already.
pub(crate) fn shared_run(text: &str, font_size: f32, weight: FontWeight) -> Rc<ShapedRun> {
    let style = (tracking_key(), font_size.to_bits(), weight);
    let known = LINES.with_borrow(|lines| lines.runs.get(&style)?.get(text).cloned());
    if let Some(run) = known {
        return run;
    }
    let (run, host_measured) = shape_line(text, font_size, weight);
    let run = Rc::new(run);
    // A measuring host keeps its own cache, and its answers may change as its fonts load.
    if !host_measured && text.len() <= MAX_CACHED_LINE {
        LINES.with_borrow_mut(|lines| {
            if lines.glyphs >= MAX_CACHED_GLYPHS {
                *lines = Lines::default();
            }
            lines.glyphs += run.glyphs.len() + 1;
            lines
                .runs
                .entry(style)
                .or_default()
                .insert(text.to_owned(), run.clone());
        });
    }
    run
}

/// [`shape_run`] without the cache; also says whether the host measured any cluster.
fn shape_line(text: &str, font_size: f32, weight: FontWeight) -> (ShapedRun, bool) {
    #[cfg(test)]
    SHAPED_LINES.set(SHAPED_LINES.get() + 1);
    if has_rtl(text) {
        let (glyphs, host_measured) = mixed::shape_line(text, font_size, weight);
        let width = glyphs.iter().map(|g| g.advance).sum();
        return (ShapedRun { glyphs, width }, host_measured);
    }
    shape_plain(text, font_size, weight)
}

/// Shapes text whose glyphs stand in the order of its letters.
fn shape_plain(text: &str, font_size: f32, weight: FontWeight) -> (ShapedRun, bool) {
    let mut host_measured = false;
    let chain = Chain::current(weight);
    let spacing = CURRENT.get().3;
    let mut glyphs = Vec::with_capacity(text.len());
    let mut width = 0.;
    let mut previous = None;
    let mut start = 0;
    while start < text.len() {
        let end = crate::text::segmentation::grapheme_cluster_end(text, start);
        if let Some(advance) =
            crate::platform::portable::width(&text[start..end], font_size, weight)
        {
            host_measured = true;
            glyphs.push(ShapedGlyph {
                cluster: start..end,
                face_index: usize::MAX,
                glyph_id: 0,
                advance,
                offset: Point::ZERO,
                hidden: false,
                native: false,
                weight,
                word: 0,
            });
            width += advance;
            start = end;
            continue;
        }
        #[cfg(target_os = "macos")]
        if joining(&text[start..end]) {
            // Its letters are narrower side by side than one by one, and they are drawn together.
            let next = |at| crate::text::segmentation::grapheme_cluster_end(text, at);
            let mut ends = vec![end];
            let mut stop = end;
            while stop < text.len() && joining(&text[stop..next(stop)]) {
                stop = next(stop);
                ends.push(stop);
            }
            let advance = |part: &str| match native_bitmap(part, font_size, weight, [255; 3]) {
                Some(GlyphBitmap::Color { advance, .. }) => advance,
                _ => 0.,
            };
            let whole = advance(&text[start..stop]);
            if whole > 0. {
                let mut from = start;
                let mut alone = Vec::with_capacity(ends.len());
                for &to in &ends {
                    alone.push(advance(&text[from..to]).max(0.01));
                    from = to;
                }
                let part = whole / alone.iter().sum::<f32>();
                for (to, advance) in ends.into_iter().zip(alone) {
                    glyphs.push(ShapedGlyph {
                        cluster: start..to,
                        face_index: chain.head.or_else(primary).unwrap_or(usize::MAX),
                        glyph_id: 0,
                        advance: advance * part,
                        offset: Point::ZERO,
                        hidden: false,
                        native: true,
                        weight,
                        word: 0,
                    });
                    start = to;
                }
                width += whole;
                previous = None;
                continue;
            }
        }
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        if plain_needs_fallback(&text[start..end]) {
            // A flag or ZWJ sequence has one advance, irrespective of how many
            // scalar values make up its source cluster.
            if let Some(GlyphBitmap::Color { advance, .. }) =
                native_bitmap(&text[start..end], font_size, weight, [255; 3])
            {
                // The system draws this cluster, so no font file is read looking for it.
                let advance = advance + spacing;
                glyphs.push(ShapedGlyph {
                    cluster: start..end,
                    face_index: chain.head.or_else(primary).unwrap_or(usize::MAX),
                    glyph_id: 0,
                    advance,
                    offset: Point::ZERO,
                    hidden: false,
                    native: true,
                    weight,
                    word: 0,
                });
                width += advance;
                previous = None;
                start = end;
                continue;
            }
        }
        let mut letter = 0.;
        for ch in text[start..end].chars() {
            let hidden = invisible(ch);
            let (index, id) = if hidden {
                (chain.head.or(primary()).unwrap_or(usize::MAX), 0)
            } else {
                resolve(ch, &chain)
            };
            let mut kern = 0.;
            let advance = if hidden {
                0.
            } else if let Some(f) = face(index) {
                if let Some((prior, gid)) = previous {
                    if prior == index {
                        kern = f.kerning_px(gid, id, font_size);
                    }
                }
                previous = Some((index, id));
                let a = f.advance_px(id, font_size);
                if a > 0. {
                    a + chain.weight_for(index).extra_weight_px(font_size) * 0.45 + kern
                } else {
                    0.
                }
            } else {
                fallback_glyph(ch).advance * unit_scale(font_size)
            };
            // A font whose signs are all equally wide gives an accent a place of its own. It
            // belongs over the middle of its letter, and the next letter right after that.
            let (at, advance) = if letter > 0. && advance > 0. && is_accent(ch) {
                (-(letter + advance) * 0.5, 0.)
            } else {
                (kern, advance)
            };
            letter += advance;
            glyphs.push(ShapedGlyph {
                cluster: start..end,
                face_index: index,
                glyph_id: id,
                offset: Point::new(at, 0.),
                advance,
                hidden,
                native: false,
                weight,
                word: 0,
            });
            width += advance;
        }
        // Once for a letter with its marks, and not for characters that show nothing.
        if let Some(last) = glyphs.last_mut().filter(|g| spacing != 0. && !g.hidden) {
            last.advance += spacing;
            width += spacing;
        }
        start = end;
    }
    (ShapedRun { glyphs, width }, host_measured)
}

/// Current CPU glyph cache accounting. Counters are cumulative since process start.
#[derive(Default, Debug, Clone, Copy)]
pub struct GlyphCacheStats {
    /// Maximum retained bytes.
    pub budget: usize,
    /// Charged coverage capacity and fixed per-entry storage.
    pub bytes: usize,
    /// Number of cached glyphs.
    pub entries: usize,
    /// Number of lookups served by retained glyphs.
    pub hits: u64,
    /// Number of glyphs evicted.
    pub evictions: u64,
}

#[derive(Clone, PartialEq, Eq, Hash)]
enum CacheKey {
    Mask(MaskKey),
    /// Glyphs of a word with their places, in 64ths of a pixel.
    Word(MaskKey, Arc<[(u16, i32, i32)]>),
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    Color {
        text: Arc<str>,
        px_tenths: u32,
        weight: FontWeight,
        ink: [u8; 3],
        /// The face it was asked in, when that is not the interface's.
        face: Option<Arc<str>>,
    },
}

#[derive(Clone)]
pub(crate) enum GlyphBitmap {
    Mask(Arc<RasterGlyph>),
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    Color {
        width: u32,
        height: u32,
        bearing_x: i32,
        bearing_y: i32,
        advance: f32,
        rgba: Arc<crate::scene::ImageData>,
    },
}

#[derive(Default)]
struct Cache {
    stats: GlyphCacheStats,
    entries: HashMap<CacheKey, GlyphBitmap>,
    fifo: VecDeque<CacheKey>,
}

fn charge(key: &CacheKey, g: &GlyphBitmap) -> usize {
    let data = match (key, g) {
        (CacheKey::Word(_, glyphs), GlyphBitmap::Mask(g)) => {
            size_of::<RasterGlyph>() + g.coverage.capacity() + size_of_val::<[_]>(glyphs)
        }
        (_, GlyphBitmap::Mask(g)) => size_of::<RasterGlyph>() + g.coverage.capacity(),
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        (CacheKey::Color { text, .. }, GlyphBitmap::Color { rgba, .. }) => {
            size_of::<crate::scene::ImageData>()
                + rgba.rgba().len()
                + text.len()
                + 2 * size_of::<usize>()
        }
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        _ => unreachable!("cache key and bitmap kind disagree"),
    };
    data + 2 * size_of::<CacheKey>() + size_of::<GlyphBitmap>() + 2 * size_of::<usize>()
}

impl Cache {
    fn trim(&mut self) {
        while self.stats.bytes > self.stats.budget {
            let Some(key) = self.fifo.pop_front() else {
                break;
            };
            if let Some(old) = self.entries.remove(&key) {
                self.stats.bytes -= charge(&key, &old);
                self.stats.evictions += 1;
            }
        }
        self.stats.entries = self.entries.len();
    }
}

fn cache() -> std::sync::MutexGuard<'static, Cache> {
    static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
    CACHE
        .get_or_init(|| {
            Mutex::new(Cache {
                stats: GlyphCacheStats {
                    budget: 8 * 1024 * 1024,
                    ..Default::default()
                },
                ..Default::default()
            })
        })
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

/// Sets the process-wide CPU raster budget in bytes. Zero disables retention.
/// Outstanding draw calls retain their own references during eviction.
pub fn set_glyph_cache_budget(bytes: usize) {
    let mut c = cache();
    c.stats.budget = bytes;
    c.trim();
    c.entries.shrink_to_fit();
    c.fifo.shrink_to_fit();
}

/// Returns a consistent snapshot of CPU glyph cache usage.
#[must_use]
pub fn glyph_cache_stats() -> GlyphCacheStats {
    cache().stats
}

fn cached(key: CacheKey, make: impl FnOnce() -> Option<GlyphBitmap>) -> Option<GlyphBitmap> {
    {
        let mut c = cache();
        if let Some(g) = c.entries.get(&key).cloned() {
            c.stats.hits += 1;
            return Some(g);
        }
    }
    // Rasterize outside the lock, then recheck after concurrent inserts or budget changes.
    let glyph = make()?;
    let cost = charge(&key, &glyph);
    let mut c = cache();
    if cost <= c.stats.budget && !c.entries.contains_key(&key) {
        c.stats.bytes += cost;
        c.entries.insert(key.clone(), glyph.clone());
        c.fifo.push_back(key);
        c.trim();
    }
    Some(glyph)
}

fn raster(key: MaskKey, f: &TrueTypeFont) -> Option<Arc<RasterGlyph>> {
    let px = key.px_tenths as f32 / 10.;
    match cached(CacheKey::Mask(key), || {
        Some(GlyphBitmap::Mask(Arc::new(f.rasterize(
            key.glyph_id,
            px,
            key.weight.extra_weight_px(px),
        ))))
    })? {
        GlyphBitmap::Mask(g) => Some(g),
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        GlyphBitmap::Color { .. } => None,
    }
}

pub(crate) struct RasterPlacement {
    pub x_px: f32,
    pub baseline_y_px: f32,
    pub raster: Arc<RasterGlyph>,
    /// Tells this picture from every other one.
    #[cfg(target_os = "macos")]
    pub picture: u64,
}

#[cfg(target_os = "macos")]
pub(crate) fn shape_truetype_line(
    text: &str,
    font_size: f32,
    scale_factor: f32,
    weight: FontWeight,
) -> Option<Vec<RasterPlacement>> {
    shape_truetype_span(text, font_size, scale_factor, weight, f32::MIN..f32::MAX)
}

/// Rasterizes only the glyphs that start before `visible.end` and end after `visible.start`,
/// in physical pixels from the line's left edge: a long line of large text would otherwise
/// hold a bitmap for every character it has.
pub(crate) fn shape_truetype_span(
    text: &str,
    font_size: f32,
    scale_factor: f32,
    weight: FontWeight,
    visible: Range<f32>,
) -> Option<Vec<RasterPlacement>> {
    let chain = Chain::current(weight);
    let f = face(chain.head.or_else(primary)?)?;
    let px = (font_size * scale_factor).max(1.);
    let baseline =
        (line_height(font_size) * scale_factor + f.ascent_px(px) + f.descent_px(px)) * 0.5;
    let run = shared_run(text, font_size, weight);
    place_glyphs(&run.glyphs, &chain, px, scale_factor, baseline, visible)
}

fn place_glyphs(
    glyphs: &[ShapedGlyph],
    chain: &Chain,
    px: f32,
    scale_factor: f32,
    baseline: f32,
    visible: Range<f32>,
) -> Option<Vec<RasterPlacement>> {
    let mut out = Vec::with_capacity(glyphs.len());
    let mut pen = 0.;
    let mut at = 0;
    while let Some(g) = glyphs.get(at) {
        let x = pen * scale_factor;
        if g.word != 0 {
            // As much of a word as fits a picture of its own.
            let mut width = 0.;
            let mut end = at;
            while glyphs.get(end).is_some_and(|next| {
                next.word == g.word && (width < MAX_WORD_PX || next.advance == 0.)
            }) {
                width += glyphs[end].advance * scale_factor;
                end += 1;
            }
            if x - px * 2. <= visible.end && x + width + px * 2. >= visible.start {
                out.push(place_word(&glyphs[at..end], px, scale_factor, x, baseline)?);
            }
            pen += width / scale_factor;
            at = end;
            continue;
        }
        at += 1;
        if x > visible.end || x + g.advance * scale_factor < visible.start {
            pen += g.advance;
            continue;
        }
        let key = MaskKey {
            face: g.face_index,
            glyph_id: g.glyph_id,
            px_tenths: (px * 10.).round() as u32,
            weight: chain.weight_for(g.face_index),
        };
        let raster = if g.hidden {
            Arc::new(RasterGlyph {
                width: 0,
                height: 0,
                offset_x: 0,
                offset_y: 0,
                advance: 0.,
                coverage: Vec::new(),
            })
        } else {
            raster(key, face(g.face_index)?)?
        };
        out.push(RasterPlacement {
            x_px: (pen + g.offset.x) * scale_factor,
            baseline_y_px: baseline + g.offset.y * scale_factor,
            raster,
            #[cfg(target_os = "macos")]
            picture: (key.face as u64) << 16 | u64::from(key.glyph_id),
        });
        pen += g.advance;
    }
    Some(out)
}

/// A number for the picture of a word, which no letter has.
#[cfg(target_os = "macos")]
fn picture_of(key: &CacheKey) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut hash = DefaultHasher::new();
    key.hash(&mut hash);
    hash.finish() | 1 << 63
}

/// Widest picture of a part of a word in physical pixels. The glyph pages of a graphics card hold
/// it, and a longer word is drawn in several.
const MAX_WORD_PX: f32 = 400.;

fn place_word(
    glyphs: &[ShapedGlyph],
    px: f32,
    scale_factor: f32,
    x: f32,
    baseline: f32,
) -> Option<RasterPlacement> {
    let first = &glyphs[0];
    let mut pen = 0.;
    let mut places = Vec::with_capacity(glyphs.len());
    for g in glyphs {
        if !g.hidden {
            let part = |distance: f32| (distance * scale_factor * 64.).round() as i32;
            places.push((g.glyph_id, part(pen + g.offset.x), part(-g.offset.y)));
        }
        pen += g.advance;
    }
    let key = MaskKey {
        face: first.face_index,
        glyph_id: 0,
        px_tenths: (px * 10.).round() as u32,
        weight: first.weight,
    };
    let key = CacheKey::Word(key, places.into());
    let face = face(first.face_index)?;
    let bitmap = cached(key.clone(), || {
        let CacheKey::Word(key, places) = &key else {
            return None;
        };
        let places: Vec<_> = places
            .iter()
            .map(|&(id, x, y)| (id, x as f32 / 64., y as f32 / 64.))
            .collect();
        let px = key.px_tenths as f32 / 10.;
        let more = key.weight.extra_weight_px(px);
        let picture = face.rasterize_word(&places, px, more);
        Some(GlyphBitmap::Mask(Arc::new(picture)))
    })?;
    match bitmap {
        GlyphBitmap::Mask(raster) => Some(RasterPlacement {
            x_px: x,
            baseline_y_px: baseline,
            raster,
            #[cfg(target_os = "macos")]
            picture: picture_of(&key),
        }),
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        GlyphBitmap::Color { .. } => None,
    }
}

/// Line height in logical pixels for a given font size.
#[must_use]
pub fn line_height(font_size: f32) -> f32 {
    (font_size * 1.45).round()
}

/// Measures a single line of text in logical pixels.
#[must_use]
pub fn measure_text(text: &str, font_size: f32, weight: FontWeight) -> Size {
    let width = crate::platform::portable::width(text, font_size, weight)
        .unwrap_or_else(|| shared_run(text, font_size, weight).width);
    Size::new(width, line_height(font_size))
}

/// A line that needs more than a sum of widths to find a letter.
fn line_of(text: &str, font_size: f32, weight: FontWeight) -> crate::text::TextLayout {
    // One line, whatever the text says.
    let text = text.replace(['\n', '\r'], " ");
    crate::text::TextLayout::single_line(&text, font_size, weight)
}

/// Returns the horizontal offset in logical pixels for the cursor before `char_index`.
#[must_use]
pub fn char_x_offset(text: &str, char_index: usize, font_size: f32, weight: FontWeight) -> f32 {
    let byte = text
        .char_indices()
        .nth(char_index)
        .map_or(text.len(), |(i, _)| i);
    if has_rtl(text) {
        return line_of(text, font_size, weight).x_for_byte(0, byte);
    }
    if let Some(n) = crate::platform::portable::width(&text[..byte], font_size, weight) {
        return n;
    }
    shared_run(text, font_size, weight)
        .glyphs
        .iter()
        .take_while(|g| g.cluster.end <= byte)
        .map(|g| g.advance)
        .sum()
}

/// Maps a logical pixel offset to the nearest grapheme boundary as a character index.
#[must_use]
pub fn hit_test_x(text: &str, x: f32, font_size: f32, weight: FontWeight) -> usize {
    if has_rtl(text) {
        let at = line_of(text, font_size, weight).hit_test(Point::new(x, 0.));
        return text[..at.byte].chars().count();
    }
    if let Some(total) = crate::platform::portable::width(text, font_size, weight) {
        if x >= total {
            return text.chars().count();
        }
        let mut edges = vec![0];
        while let Some(&start) = edges.last() {
            if start >= text.len() {
                break;
            }
            edges.push(crate::text::segmentation::grapheme_cluster_end(text, start));
        }
        let i = edges.len() - 1;
        let at = |i: usize| measure_text(&text[..edges[i]], font_size, weight).width;
        let mut lo = 0;
        let mut hi = i;
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            if x < (at(mid) + at(mid + 1)) * 0.5 {
                hi = mid;
            } else {
                lo = mid + 1;
            }
        }
        return text[..edges[lo]].chars().count();
    }
    let run = shared_run(text, font_size, weight);
    let mut pen = 0.;
    for group in run.glyphs.chunk_by(|a, b| a.cluster == b.cluster) {
        let left = pen;
        for g in group {
            pen += g.advance;
        }
        if x < (left + pen) * 0.5 {
            return text[..group[0].cluster.start].chars().count();
        }
    }
    text.chars().count()
}

/// Fallback vector glyph segment in normalized coordinates (used only when no system TTF exists).
pub(crate) type Seg = (f32, f32, f32, f32);

pub(crate) struct FallbackGlyph {
    pub advance: f32,
    pub segments: &'static [Seg],
}

#[inline]
pub(crate) fn unit_scale(font_size: f32) -> f32 {
    font_size / 10.5
}

/// Whether `ch` is drawn over the letter before it, in any script.
pub(crate) fn is_accent(ch: char) -> bool {
    matches!(ch, '\u{300}'..='\u{36f}' | '\u{1ab0}'..='\u{1aff}' | '\u{1dc0}'..='\u{1dff}'
        | '\u{20d0}'..='\u{20f0}' | '\u{fe20}'..='\u{fe2f}')
}

fn invisible(ch: char) -> bool {
    matches!(ch,'\u{200c}'|'\u{200d}'|'\u{fe00}'..='\u{fe0f}'|'\u{e0100}'..='\u{e01ef}')
}

pub(crate) fn fallback_glyph(ch: char) -> FallbackGlyph {
    if invisible(ch) {
        return FallbackGlyph {
            advance: 0.,
            segments: &[],
        };
    }
    match ch {
        ' ' => FallbackGlyph {
            advance: 3.6,
            segments: &[],
        },
        _ => FallbackGlyph {
            advance: 6.0,
            segments: &[
                (1.0, 2.0, 5.0, 2.0),
                (5.0, 2.0, 5.0, 11.0),
                (5.0, 11.0, 1.0, 11.0),
                (1.0, 11.0, 1.0, 2.0),
            ],
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_shaped_once() {
        let text = "shaped exactly once";
        let before = shaped_lines();
        let first = shape_run(text, 13., FontWeight::Regular);
        assert_eq!(shape_run(text, 13., FontWeight::Regular), first);
        assert_eq!(shaped_lines(), before + 1);
        let _ = shape_run(text, 14., FontWeight::Regular);
        assert_eq!(shaped_lines(), before + 2);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn an_emoji_line_reads_no_font_files() {
        let _ = primary();
        let before = FILE_READS.get();
        let run = shape_run("\u{1f680}\u{1f3a8}", 15., FontWeight::Regular);
        assert!(run.width > 0.);
        assert_eq!(FILE_READS.get(), before);
    }

    #[test]
    fn a_font_of_the_program_writes_only_where_the_system_has_none() {
        let own =
            crate::ttf::testfont::build(&['A'], 1000, &[crate::ttf::testfont::square()], None);
        assert!(own_face(false, Some(&own)).is_none());
        assert!(own_face(true, None).is_none());
        let face = own_face(true, Some(&own));
        assert!(face.is_some_and(|f| f.glyph_index('A') != 0));
        // Here it is the last to be asked, and only when nothing else is there.
        assert_eq!(face_is_own(), system_has_none() && OWN.get().is_some());
    }

    fn face_is_own() -> bool {
        primary() == Some(LAST_RESORT)
    }

    #[test]
    fn missing_mapping_uses_the_first_installed_alternative() {
        let Some(first) = primary() else { return };
        let Some(base) = face(first) else { return };
        for i in first + 1..FACES.len() {
            let Some(other) = face(i) else { continue };
            // Probe the real installed faces without requiring any optional font.
            for ch in (0x80..=0xffff).filter_map(char::from_u32) {
                let id = other.glyph_index(ch);
                if id != 0 && base.glyph_index(ch) == 0 {
                    let (slot, mapping) = resolve(ch, &Chain::current(FontWeight::Regular));
                    assert!((first + 1..=i).contains(&slot));
                    assert_ne!(mapping, 0);
                    return;
                }
            }
        }
    }
}

#[cfg(all(test, target_os = "macos"))]
#[test]
fn core_text_color_is_blended_onto_canvas() {
    let mut image = crate::Pixmap::new(240, 64, 2.);
    let draw = |image: &mut crate::Pixmap| {
        let text = "🚀 Hello 世界";
        let ink = crate::Color::rgba(255, 255, 255, 255);
        let mut canvas = image.canvas();
        canvas.draw_text(text, Point::new(0., 0.), 24., FontWeight::Regular, ink);
        needs_fallback(text)
    };
    assert!(draw(&mut image));
    assert!(
        image
            .data
            .chunks_exact(4)
            .any(|p| p[3] > 128 && p[0].abs_diff(p[2]) > 30)
    );
    let hits = glyph_cache_stats().hits;
    assert!(draw(&mut image));
    assert!(glyph_cache_stats().hits > hits);
}

/// Whether a cluster is of a script whose letters change beside each other.
#[cfg(target_os = "macos")]
fn joining(cluster: &str) -> bool {
    let first = cluster.chars().next();
    first.is_some_and(|c| matches!(c as u32,0x590..=0x109f|0x1780..=0x18af))
}

/// Only pictures come from elsewhere here, and those stand alone.
#[cfg(target_os = "linux")]
fn joining(_: &str) -> bool {
    false
}

/// Whether the system draws parts of a line that has letters from right to left.
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn is_mixed(text: &str) -> bool {
    let run = shape_run(text, 16., FontWeight::Regular);
    run.glyphs.iter().any(|g| g.native)
}

/// Whether a line holds emoji for the color font of the system.
#[cfg(target_os = "linux")]
#[must_use]
pub fn needs_fallback(text: &str) -> bool {
    if text.is_ascii() {
        return false;
    }
    if has_rtl(text) {
        return is_mixed(text);
    }
    plain_needs_fallback(text)
}

/// [`needs_fallback`] of text without letters from right to left.
#[cfg(target_os = "linux")]
fn plain_needs_fallback(text: &str) -> bool {
    if text.is_ascii() {
        return false;
    }
    let mut start = 0;
    while start < text.len() {
        let end = crate::text::segmentation::grapheme_cluster_end(text, start);
        if !text[start..end].is_ascii() && crate::color_font::draws(&text[start..end]) {
            return true;
        }
        start = end;
    }
    false
}

/// The picture of an emoji. It has colors of its own, so the ink does not matter.
#[cfg(target_os = "linux")]
fn native_bitmap(text: &str, px: f32, _: FontWeight, _: [u8; 3]) -> Option<GlyphBitmap> {
    let px_tenths = (px * 10.).round() as u32;
    let key = CacheKey::Color {
        text: text.into(),
        px_tenths,
        weight: FontWeight::Regular,
        ink: [0; 3],
        face: None,
    };
    cached(key, || {
        let emoji = crate::color_font::draw(text, px_tenths as f32 / 10.)?;
        Some(GlyphBitmap::Color {
            width: emoji.image.width(),
            height: emoji.image.height(),
            bearing_x: emoji.left,
            bearing_y: emoji.top,
            advance: emoji.advance,
            rgba: Arc::new(emoji.image),
        })
    })
}

/// Whether a line needs CoreText shaping or a fallback outside the primary outlines.
#[cfg(target_os = "macos")]
#[must_use]
pub fn needs_fallback(text: &str) -> bool {
    if text.is_ascii() {
        return false;
    }
    if has_rtl(text) {
        return is_mixed(text);
    }
    plain_needs_fallback(text)
}

/// [`needs_fallback`] of text without letters from right to left.
#[cfg(target_os = "macos")]
fn plain_needs_fallback(text: &str) -> bool {
    if text.is_ascii() {
        return false;
    }
    let slot = Chain::current(FontWeight::Regular).head.or_else(primary);
    let primary = slot.and_then(face);
    text.chars().any(|ch| {
        if ch.is_ascii() || ch.is_whitespace() {
            return false;
        }
        // Include joining scripts and multi-scalar emoji even if a single scalar
        // happens to have a monochrome mapping.
        if matches!(ch as u32,0x590..=0x109f|0x1780..=0x18af|0x200d|0xfe0f|0x1f000..=0x1faff) {
            return true;
        }
        let Some(f) = primary else {
            return true;
        };
        let glyph_id = f.glyph_index(ch);
        glyph_id == 0
            || raster(
                MaskKey {
                    face: slot.unwrap_or(usize::MAX),
                    glyph_id,
                    px_tenths: 120,
                    weight: FontWeight::Regular,
                },
                f,
            )
            .is_none_or(|g| g.coverage.is_empty())
    })
}

#[cfg(target_os = "macos")]
fn native_bitmap(text: &str, px: f32, weight: FontWeight, ink: [u8; 3]) -> Option<GlyphBitmap> {
    if text.len() > 32768 {
        return None;
    }
    let px_tenths = (px * 10.).round() as u32;
    let face = Chain::current(weight).name;
    let key = CacheKey::Color {
        text: text.into(),
        px_tenths,
        weight,
        ink,
        face: face.clone(),
    };
    cached(key, || {
        let px = px_tenths as f32 / 10.;
        crate::platform::macos_native::rasterize(text, px, weight, ink, face.as_deref())
    })
}

/// One piece of a line that needs the system: a TrueType span or a color bitmap.
#[cfg(any(target_os = "macos", target_os = "linux"))]
pub(crate) enum FallbackPiece<'a> {
    /// TrueType text span starting at logical x `x` (same origin y as the line).
    Text {
        /// Span text.
        span: &'a str,
        /// Logical x of the span.
        x: f32,
    },
    /// Bitmap drawn by the system covering `rect` (logical pixels).
    Bitmap {
        /// Destination rectangle.
        rect: crate::Rect,
        /// Shared RGBA bitmap.
        data: Arc<crate::scene::ImageData>,
    },
    /// Glyphs whose places count from the origin of the line.
    Glyphs(Vec<RasterPlacement>),
}

/// The physical pixel row of the baseline of a line at `top`, before rounding.
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn system_baseline(top: f32, font_size: f32, weight: FontWeight, scale: f32) -> f32 {
    let px = font_size * scale;
    (top + line_height(font_size) * 0.5) * scale
        + Chain::current(weight)
            .head
            .or_else(primary)
            .and_then(face)
            .map_or(px * 0.35, |f| (f.ascent_px(px) + f.descent_px(px)) * 0.5)
}

/// The parts of a line whose letters stand in another order than its glyphs.
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn mixed_pieces(
    text: &str,
    origin: Point,
    font_size: f32,
    weight: FontWeight,
    color: crate::Color,
    scale: f32,
) -> Option<Vec<FallbackPiece<'static>>> {
    let run = shared_run(text, font_size, weight);
    let chain = Chain::current(weight);
    let px = (font_size * scale).max(1.);
    let own = face(chain.head.or_else(primary)?)?;
    let baseline = (line_height(font_size) * scale + own.ascent_px(px) + own.descent_px(px)) * 0.5;
    let system = system_baseline(origin.y, font_size, weight, scale);
    let mut pieces = Vec::new();
    let mut pen = 0.;
    let mut rest = run.glyphs.as_slice();
    while let Some(first) = rest.first() {
        let mut range = first.cluster.clone();
        let mut count = 1;
        for (before, next) in rest.iter().zip(&rest[1..]) {
            let together = if first.native {
                let joined = |g: &ShapedGlyph| joining(&text[g.cluster.clone()]);
                next.native && joined(before) && joined(next)
            } else {
                !next.native
            };
            if !together {
                break;
            }
            range = range.start.min(next.cluster.start)..range.end.max(next.cluster.end);
            count += 1;
        }
        let (part, after) = rest.split_at(count);
        if first.native {
            let ink = [color.r, color.g, color.b];
            if let Some(GlyphBitmap::Color {
                width,
                height,
                bearing_x,
                bearing_y,
                rgba,
                ..
            }) = native_bitmap(&text[range], font_size * scale, weight, ink)
            {
                let rect = crate::Rect::new(
                    (((origin.x + pen) * scale).round() + bearing_x as f32) / scale,
                    (system.round() - bearing_y as f32) / scale,
                    width as f32 / scale,
                    height as f32 / scale,
                );
                pieces.push(FallbackPiece::Bitmap { rect, data: rgba });
            }
        } else {
            let mut placed = place_glyphs(part, &chain, px, scale, baseline, f32::MIN..f32::MAX)?;
            for glyph in &mut placed {
                glyph.x_px += pen * scale;
            }
            pieces.push(FallbackPiece::Glyphs(placed));
        }
        pen += part.iter().map(|g| g.advance).sum::<f32>();
        rest = after;
    }
    Some(pieces)
}

/// Splits a fallback line into pieces. `None` when the ordinary TrueType path should be used.
#[cfg(any(target_os = "macos", target_os = "linux"))]
pub(crate) fn fallback_pieces(
    text: &str,
    origin: Point,
    font_size: f32,
    weight: FontWeight,
    color: crate::Color,
    scale: f32,
) -> Option<Vec<FallbackPiece<'_>>> {
    if !needs_fallback(text) || !scale.is_finite() || scale <= 0. {
        return None;
    }
    if has_rtl(text) {
        return mixed_pieces(text, origin, font_size, weight, color, scale);
    }
    let px = font_size * scale;
    let mut spans = Vec::new();
    let mut start = 0;
    // Keep joined emoji and regional indicator pairs intact. Adjacent joining
    // script clusters share a line so CoreText can apply contextual substitutions.
    while start < text.len() {
        let mut end = crate::text::segmentation::grapheme_cluster_end(text, start);
        let native = needs_fallback(&text[start..end]);
        let joined = joining(&text[start..end]);
        if !native || joined {
            while end < text.len() {
                let next = crate::text::segmentation::grapheme_cluster_end(text, end);
                let cluster = &text[end..next];
                if (native && !joining(cluster)) || (!native && needs_fallback(cluster)) {
                    break;
                }
                end = next;
            }
        }
        let span = &text[start..end];
        let glyph = if native {
            Some(native_bitmap(
                span,
                px,
                weight,
                [color.r, color.g, color.b],
            )?)
        } else {
            None
        };
        spans.push((span, glyph));
        start = end;
    }
    let mut pieces = Vec::new();
    let mut x = origin.x;
    for (span, glyph) in spans {
        if let Some(GlyphBitmap::Color {
            width,
            height,
            bearing_x,
            bearing_y,
            rgba,
            ..
        }) = glyph
        {
            let baseline = system_baseline(origin.y, font_size, weight, scale);
            let rect = crate::Rect::new(
                ((x * scale).round() + bearing_x as f32) / scale,
                (baseline.round() - bearing_y as f32) / scale,
                width as f32 / scale,
                height as f32 / scale,
            );
            pieces.push(FallbackPiece::Bitmap { rect, data: rgba });
        } else {
            pieces.push(FallbackPiece::Text { span, x });
        }
        // Colour glyphs take relatively more room at small sizes, so the advance at the size of
        // the bitmap is not the one the text was laid out with.
        x += measure_text(span, font_size, weight).width;
    }
    Some(pieces)
}

/// Paints mixed bitmaps and TrueType runs at the supplied canvas scale. Returns
/// false without painting when the ordinary TrueType renderer should take over.
#[cfg(any(target_os = "macos", target_os = "linux"))]
pub(crate) fn draw_fallback_line(
    canvas: &mut crate::paint::Raster<'_>,
    text: &str,
    origin: Point,
    font_size: f32,
    weight: FontWeight,
    color: crate::Color,
    scale: f32,
) -> bool {
    let Some(pieces) = fallback_pieces(text, origin, font_size, weight, color, scale) else {
        return false;
    };
    for piece in pieces {
        match piece {
            FallbackPiece::Bitmap { rect, data } => {
                let opacity = f32::from(color.a) / 255.;
                canvas.draw_image(&data, rect, rect, crate::CornerRadii::ZERO, opacity);
            }
            FallbackPiece::Text { span, x } => {
                canvas.draw_text(span, Point::new(x, origin.y), font_size, weight, color);
            }
            FallbackPiece::Glyphs(glyphs) => canvas.paint_glyphs(&glyphs, origin, color),
        }
    }
    true
}

#[cfg(all(test, target_os = "macos"))]
#[test]
fn text_after_an_emoji_is_drawn_where_it_was_measured() {
    for text in [
        "\u{2b07}\u{fe0f} After",
        "\u{1f600} After",
        "\u{915}\u{93f} After",
    ] {
        for size in [11., 14., 16., 30.] {
            for scale in [1., 2.] {
                let ink = crate::Color::rgb(0, 0, 0);
                let pieces =
                    fallback_pieces(text, Point::ZERO, size, FontWeight::Regular, ink, scale)
                        .expect("pieces");
                let Some(FallbackPiece::Text { span, x }) = pieces.last() else {
                    panic!("text stands last");
                };
                let before = &text[..text.len() - span.len()];
                let measured = measure_text(before, size, FontWeight::Regular).width;
                assert!(
                    (x - measured).abs() < 0.05,
                    "{text} {size} {scale}: {x} {measured}"
                );
            }
        }
    }
}

#[cfg(all(test, target_os = "macos"))]
#[test]
fn native_clusters_have_one_measured_advance_and_reuse_color_bitmaps() {
    let weight = FontWeight::Regular;
    for text in ["🚀", "😀", "🎨", "🇫🇷", "👩🏽‍💻", "界"] {
        let Some(GlyphBitmap::Color { advance, rgba, .. }) =
            native_bitmap(text, 24., weight, [255; 3])
        else {
            panic!("missing bitmap {text}");
        };
        if text != "界" {
            assert!(
                rgba.rgba()
                    .chunks_exact(4)
                    .any(|p| p[3] > 128 && p[0].abs_diff(p[2]) > 30),
                "{text}"
            );
        }
        assert!(
            (measure_text(text, 24., weight).width - advance).abs() < 0.01,
            "{text}"
        );
    }
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn emoji_have_color_and_one_measured_advance() {
    let weight = FontWeight::Regular;
    // Computers without an emoji font keep the plain sign.
    if !needs_fallback("🚀") {
        return;
    }
    for text in ["🚀", "✅", "🇫🇷", "👩🏽‍💻", "❤️", "👩‍🚀"] {
        let Some(GlyphBitmap::Color { advance, rgba, .. }) =
            native_bitmap(text, 24., weight, [255; 3])
        else {
            panic!("missing bitmap {text}");
        };
        let colored = |p: &[u8]| {
            let (low, high) = (p[..3].iter().min(), p[..3].iter().max());
            p[3] > 128 && high.zip(low).is_some_and(|(high, low)| high - low > 30)
        };
        assert!(rgba.rgba().chunks_exact(4).any(colored), "{text}");
        // One picture, not its parts beside each other.
        assert!(advance < 24. * 1.5, "{text} {advance}");
        assert!((measure_text(text, 24., weight).width - advance).abs() < 0.01);
    }
}
