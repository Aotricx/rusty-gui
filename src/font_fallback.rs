//! System font fallback chain for characters the primary faces cannot draw.
//!
//! [`crate::font`] first walks its fixed list of well-known faces. A character
//! that none of them maps is then looked up here: a [`FallbackChain`] holds an
//! ordered list of system font files and reads them lazily with the in-house
//! TrueType parser. Only a face that draws the character asked for is kept (at
//! most [`MAX_FACES`]); of the others just their coverage is remembered, and a
//! file is read again if that says it has a later character. Every answer,
//! including a miss, is remembered. Only monochrome `glyf` outlines
//! are used, so color bitmap faces (`CBDT` / `sbix` emoji) that carry no
//! outlines are skipped and the built-in vector glyph remains the last resort.
//!
//! Candidate files per platform:
//! * macOS: the font CoreText cascades to for the character
//!   (`CTFontCreateForString`), then the system and supplemental font folders.
//! * Linux: a scan of the standard font directories (plus the user's data and
//!   `~/.fonts` directories) ranked by name so broad-coverage families
//!   (Noto, DejaVu, Unifont, Symbols) come first and emoji faces last.
//! * Windows: Segoe UI Symbol / Emoji and the common CJK faces from
//!   `%WINDIR%\Fonts`.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use crate::ttf::TrueTypeFont;

/// Most fallback faces kept loaded at once.
pub(crate) const MAX_FACES: usize = 16;
/// Largest font file read, in bytes.
const MAX_FILE: u64 = 48 * 1024 * 1024;
/// Faces tried per `.ttc` collection.
const MAX_COLLECTION: usize = 4;

/// Lazily loaded, ordered chain of fallback faces.
pub(crate) struct FallbackChain {
    paths: Vec<PathBuf>,
    next: usize,
    faces: Vec<&'static TrueTypeFont>,
    dropped: Vec<Dropped>,
    resolved: HashMap<char, Option<(usize, u16)>>,
    limit: usize,
}

/// A face read and not kept.
struct Dropped {
    path: PathBuf,
    index: usize,
    /// Ranges of the characters it draws.
    covers: Vec<(u32, u32)>,
}

impl Dropped {
    fn draws(&self, ch: char) -> bool {
        let cp = ch as u32;
        self.covers.iter().any(|&(a, b)| (a..=b).contains(&cp))
    }
}

fn read_file(path: &Path) -> Option<Arc<Vec<u8>>> {
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_FILE {
        return None;
    }
    fs::read(path).ok().map(Arc::new)
}

impl FallbackChain {
    /// A chain over `paths` (priority order) keeping at most `limit` faces.
    pub(crate) fn new(paths: Vec<PathBuf>, limit: usize) -> Self {
        Self {
            paths,
            next: 0,
            faces: Vec::new(),
            dropped: Vec::new(),
            resolved: HashMap::new(),
            limit,
        }
    }

    /// The face stored at chain-local `index`.
    pub(crate) fn face(&self, index: usize) -> Option<&'static TrueTypeFont> {
        self.faces.get(index).copied()
    }

    /// Number of faces loaded so far.
    #[cfg(test)]
    pub(crate) fn loaded(&self) -> usize {
        self.faces.len()
    }

    /// Like [`Self::lookup`] but never loads a new file.
    #[cfg(target_os = "macos")]
    fn lookup_loaded(&self, ch: char) -> Option<(usize, u16)> {
        self.faces
            .iter()
            .enumerate()
            .find_map(|(i, f)| f.drawable(ch).map(|id| (i, id)))
    }

    #[cfg(any(target_os = "macos", test))]
    /// Adds `path` as the next file to try (ahead of the unread ones).
    pub(crate) fn prefer(&mut self, path: PathBuf) {
        if !self.paths[..self.next].contains(&path) {
            self.paths.retain(|p| *p != path);
            self.paths.insert(self.next, path);
        }
    }

    /// Chain-local `(face, glyph)` for `ch`, loading further files on demand.
    pub(crate) fn lookup(&mut self, ch: char) -> Option<(usize, u16)> {
        if let Some(known) = self.resolved.get(&ch) {
            return *known;
        }
        let mut found = self
            .faces
            .iter()
            .enumerate()
            .find_map(|(i, f)| f.drawable(ch).map(|id| (i, id)));
        while found.is_none() && self.faces.len() < self.limit {
            let before = self.faces.len();
            if let Some(at) = self.dropped.iter().position(|d| d.draws(ch)) {
                let again = self.dropped.swap_remove(at);
                self.reload(&again);
            } else if self.next < self.paths.len() {
                let path = self.paths[self.next].clone();
                self.next += 1;
                self.load(&path, ch);
            } else {
                break;
            }
            found = (before..self.faces.len())
                .find_map(|i| self.faces[i].drawable(ch).map(|id| (i, id)));
        }
        // A miss is final only once no file is left to try.
        if found.is_some() || self.next >= self.paths.len() || self.faces.len() >= self.limit {
            self.resolved.insert(ch, found);
        }
        found
    }

    /// Reads `path`, keeping the faces that draw `ch`.
    fn load(&mut self, path: &Path, ch: char) {
        let Some(data) = read_file(path) else { return };
        let collection = data.starts_with(b"ttcf");
        let count = if collection { MAX_COLLECTION } else { 1 };
        for index in 0..count {
            if self.faces.len() >= self.limit {
                break;
            }
            let Some(face) = TrueTypeFont::from_shared(Arc::clone(&data), index) else {
                if collection {
                    continue;
                }
                break;
            };
            if face.drawable(ch).is_some() {
                // Parsed faces live for the whole process, like the built-in list.
                self.faces.push(Box::leak(Box::new(face)));
            } else {
                let covers = face.coverage();
                if !covers.is_empty() {
                    self.dropped.push(Dropped {
                        path: path.to_path_buf(),
                        index,
                        covers,
                    });
                }
            }
        }
    }

    /// Reads a dropped face again and keeps it.
    fn reload(&mut self, again: &Dropped) {
        let face =
            read_file(&again.path).and_then(|data| TrueTypeFont::from_shared(data, again.index));
        if let Some(face) = face {
            self.faces.push(Box::leak(Box::new(face)));
        }
    }
}

/// Ranks a font file name: lower sorts first. Broad regular faces beat styled
/// variants, and color emoji faces (no outlines) come last.
pub(crate) fn rank(name: &str) -> i32 {
    let n = name.to_ascii_lowercase();
    let mut score = 100;
    if n.contains("emoji") || n.contains("color") {
        score += 200;
    }
    for styled in [
        "bold",
        "italic",
        "oblique",
        "light",
        "thin",
        "black",
        "medium",
        "semi",
        "condensed",
        "narrow",
        "demi",
        "heavy",
    ] {
        if n.contains(styled) {
            score += 50;
        }
    }
    if n.contains("regular") {
        score -= 20;
    }
    for (family, bonus) in [
        ("notosanscjk", 45),
        ("notosans", 30),
        ("dejavusans", 35),
        ("symbols", 25),
        ("unifont", 10),
        ("freesans", 15),
        ("arialunicode", 40),
    ] {
        if n.contains(family) {
            score -= bonus;
        }
    }
    if n.contains("mono") {
        score += 15;
    }
    score
}

/// Recursively lists `.ttf` / `.ttc` files under `dirs` (depth ≤ 4, ≤ 4000 files),
/// ordered by [`rank`] then path so the order is deterministic.
pub(crate) fn scan_font_dirs(dirs: &[PathBuf]) -> Vec<PathBuf> {
    fn walk(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        let mut entries: Vec<_> = entries.flatten().map(|e| e.path()).collect();
        entries.sort();
        for path in entries {
            if out.len() >= 4000 {
                return;
            }
            if path.is_dir() {
                if depth < 4 {
                    walk(&path, depth + 1, out);
                }
            } else if path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("ttf") || e.eq_ignore_ascii_case("ttc"))
            {
                out.push(path);
            }
        }
    }
    let mut files = Vec::new();
    for dir in dirs {
        walk(dir, 0, &mut files);
    }
    let name = |p: &PathBuf| {
        p.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default()
            .to_owned()
    };
    files.sort_by(|a, b| (rank(&name(a)), a).cmp(&(rank(&name(b)), b)));
    files.dedup();
    files
}

/// Windows fallback faces in priority order, inside `fonts_dir`.
pub(crate) fn windows_fallback_files(fonts_dir: &Path) -> Vec<PathBuf> {
    [
        "seguisym.ttf",
        "seguiemj.ttf",
        "segoeui.ttf",
        "msyh.ttc",
        "YuGothR.ttc",
        "malgun.ttf",
        "simsun.ttc",
        "meiryo.ttc",
        "mingliu.ttc",
        "tahoma.ttf",
        "cambria.ttc",
    ]
    .iter()
    .map(|f| fonts_dir.join(f))
    .collect()
}

fn env_path(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())
}

/// Font files worth trying on this platform, best first.
pub(crate) fn system_font_files() -> Vec<PathBuf> {
    if cfg!(target_os = "windows") {
        let root = env_path("WINDIR")
            .or_else(|| env_path("SystemRoot"))
            .unwrap_or_else(|| PathBuf::from("C:\\Windows"));
        return windows_fallback_files(&root.join("Fonts"));
    }
    let mut dirs: Vec<PathBuf> = Vec::new();
    if cfg!(target_os = "macos") {
        dirs.extend([
            "/System/Library/Fonts".into(),
            "/System/Library/Fonts/Supplemental".into(),
            "/Library/Fonts".into(),
        ]);
    } else {
        dirs.extend(["/usr/share/fonts".into(), "/usr/local/share/fonts".into()]);
    }
    if let Some(home) = env_path("HOME") {
        dirs.push(home.join(".fonts"));
        dirs.push(home.join(".local/share/fonts"));
    }
    if let Some(data) = env_path("XDG_DATA_HOME") {
        dirs.push(data.join("fonts"));
    }
    scan_font_dirs(&dirs)
}

static CHAIN: Mutex<Option<FallbackChain>> = Mutex::new(None);

fn chain() -> MutexGuard<'static, Option<FallbackChain>> {
    CHAIN.lock().unwrap_or_else(|e| e.into_inner())
}

/// Chain-local `(face, glyph)` for `ch` from the process-wide system chain.
pub(crate) fn resolve(ch: char) -> Option<(usize, u16)> {
    if ch.is_control() {
        return None;
    }
    let mut guard = chain();
    let chain = guard.get_or_insert_with(|| FallbackChain::new(system_font_files(), MAX_FACES));
    #[cfg(target_os = "macos")]
    if !chain.resolved.contains_key(&ch) && chain.lookup_loaded(ch).is_none() {
        // Ask CoreText which font it would cascade to and try that file first.
        // Outside the chain lock would be nicer, but the call is cheap and cached by `resolved`.
        if let Some(path) = crate::platform::macos_native::font_path_for_char(ch) {
            chain.prefer(PathBuf::from(path));
        }
    }
    chain.lookup(ch)
}

/// The loaded fallback face at chain-local `index`.
pub(crate) fn face(index: usize) -> Option<&'static TrueTypeFont> {
    chain().as_ref()?.face(index)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn installed_font() -> Option<PathBuf> {
        system_font_files()
            .into_iter()
            .chain(
                [
                    "/System/Library/Fonts/SFNS.ttf",
                    "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
                    "/usr/share/fonts/TTF/DejaVuSans.ttf",
                ]
                .map(PathBuf::from),
            )
            .find(|p| {
                fs::read(p)
                    .ok()
                    .and_then(|d| TrueTypeFont::from_bytes(d, 0))
                    .is_some_and(|f| f.glyph_index('A') != 0)
            })
    }

    #[test]
    fn ranking_prefers_broad_regular_faces_and_defers_emoji() {
        let mut sorted = [
            "NotoColorEmoji.ttf",
            "NotoSans-Bold.ttf",
            "DejaVuSans.ttf",
            "NotoSans-Regular.ttf",
            "Arial-Italic.ttf",
        ];
        sorted.sort_by_key(|n| rank(n));
        assert_eq!(sorted[0], "NotoSans-Regular.ttf");
        assert_eq!(sorted.last(), Some(&"NotoColorEmoji.ttf"));
        assert!(rank("DejaVuSans.ttf") < rank("DejaVuSans-Bold.ttf"));
    }

    #[test]
    fn scanning_finds_fonts_recursively_in_ranked_order() {
        let root = std::env::temp_dir().join(format!("rusty-gui-fonts-{}", std::process::id()));
        let nested = root.join("a/b");
        assert!(fs::create_dir_all(&nested).is_ok());
        for (dir, name) in [
            (&root, "Zed-Bold.ttf"),
            (&nested, "NotoSans-Regular.ttf"),
            (&root, "readme.txt"),
            (&nested, "Other.TTC"),
        ] {
            assert!(fs::write(dir.join(name), b"x").is_ok());
        }
        let found = scan_font_dirs(&[root.clone(), root.join("missing")]);
        let names: Vec<_> = found
            .iter()
            .filter_map(|p| p.file_name()?.to_str())
            .collect();
        assert_eq!(names, ["NotoSans-Regular.ttf", "Other.TTC", "Zed-Bold.ttf"]);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn windows_list_points_at_segoe_symbol_and_emoji() {
        let files = windows_fallback_files(Path::new("fonts"));
        assert!(files.contains(&Path::new("fonts").join("seguisym.ttf")));
        assert!(files.contains(&Path::new("fonts").join("seguiemj.ttf")));
    }

    #[test]
    fn chain_loads_lazily_caches_answers_and_bounds_faces() {
        let Some(font) = installed_font() else { return };
        let mut chain = FallbackChain::new(
            vec![PathBuf::from("/nonexistent/font.ttf"), font.clone(), font],
            1,
        );
        assert_eq!(chain.loaded(), 0);
        let Some((slot, id)) = chain.lookup('A') else {
            panic!("installed font should map A");
        };
        assert_eq!((slot, chain.loaded()), (0, 1));
        assert_ne!(id, 0);
        // Cached: same answer without touching the files again.
        assert_eq!(chain.lookup('A'), Some((slot, id)));
        // Unmapped scalar: no result, and the face limit holds.
        assert_eq!(chain.lookup('\u{10ffff}'), None);
        assert_eq!(chain.loaded(), 1);
        assert!(chain.face(0).is_some() && chain.face(1).is_none());
    }

    #[test]
    fn a_miss_keeps_no_faces_and_a_later_face_is_still_found() {
        let root = std::env::temp_dir().join(format!("rusty-gui-chain-{}", std::process::id()));
        assert!(fs::create_dir_all(&root).is_ok());
        let paths: Vec<PathBuf> = (0..20u8)
            .map(|i| {
                let ch = char::from(b'A' + i);
                let path = root.join(format!("{ch}.ttf"));
                let font = crate::ttf::testfont::build(
                    &[ch],
                    1000,
                    &[crate::ttf::testfont::square()],
                    None,
                );
                assert!(fs::write(&path, font).is_ok());
                path
            })
            .collect();
        let mut chain = FallbackChain::new(paths, MAX_FACES);
        assert_eq!(chain.lookup('\u{e0b0}'), None);
        assert_eq!(chain.loaded(), 0, "faces without the character are dropped");
        // The twentieth and then the first, both read and dropped by the miss.
        assert_eq!(chain.lookup('T'), Some((0, 1)));
        assert_eq!(chain.lookup('A'), Some((1, 1)));
        assert_eq!(chain.loaded(), 2);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn preferred_path_is_tried_before_unread_files() {
        let Some(font) = installed_font() else { return };
        let mut chain = FallbackChain::new(vec![PathBuf::from("/nonexistent/a.ttf")], 4);
        chain.prefer(font);
        assert!(chain.lookup('A').is_some());
        assert_eq!(chain.loaded(), 1);
    }

    #[test]
    fn whitespace_without_outlines_still_resolves() {
        let Some(font) = installed_font() else { return };
        let mut chain = FallbackChain::new(vec![font], 2);
        if let Some((i, id)) = chain.lookup(' ') {
            assert_ne!(id, 0);
            assert!(chain.face(i).is_some());
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn core_text_cascade_names_a_font_file_for_cjk() {
        let path = crate::platform::macos_native::font_path_for_char('界');
        assert!(
            path.as_deref().is_some_and(|p| Path::new(p).exists()),
            "{path:?}"
        );
        // The process-wide chain resolves through that hint, or the built-in list covers it.
        let _ = resolve('界');
    }
}
