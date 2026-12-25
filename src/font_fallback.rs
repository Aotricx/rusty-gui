//! System font fallback chain for characters the primary faces cannot draw.
//!
//! [`crate::font`] first walks its fixed list of well-known faces. A character
//! that none of them maps is then looked up here. At the first such character a
//! background thread indexes the system font files, reading only the table
//! directory and `cmap` of each, and then reads in full only a face whose index
//! says it has a character asked for. At most [`MAX_FACES`] faces are kept and
//! every answer, including a miss, is remembered. A thread running a native
//! window never waits: it draws the built-in glyph and its windows are repainted
//! once the face is ready. Every other thread waits, so headless rendering is
//! deterministic. Only monochrome outlines
//! are used, so color bitmap faces (`CBDT` / `sbix` emoji) that carry no
//! outlines are skipped and the built-in vector glyph remains the last resort.
//! On Linux `color_font` draws emoji from such a face before this chain is asked.
//!
//! Chinese characters are drawn in the shapes of the reader's own country when a face says whose
//! shapes it has, see [`Han`].
//!
//! Candidate files per platform:
//! * macOS: the font CoreText cascades to for the character
//!   (`CTFontCreateForString`), then the system and supplemental font folders.
//! * Linux: a scan of the standard font directories (plus the user's data and
//!   `~/.fonts` directories) ranked by name so broad-coverage families
//!   (Noto, DejaVu, Unifont, Symbols) come first and emoji faces last.
//! * Windows: Segoe UI Symbol / Emoji and the common CJK faces from
//!   `%WINDIR%\Fonts`.

use std::cell::Cell;
use std::collections::{HashMap, VecDeque};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};

use crate::font::file::FontFile;
use crate::ttf::TrueTypeFont;

/// Most fallback faces kept loaded at once.
pub(crate) const MAX_FACES: usize = 16;
/// Largest font file read, in bytes.
const MAX_FILE: u64 = 48 * 1024 * 1024;
/// Faces tried per `.ttc` collection.
const MAX_COLLECTION: usize = 5;
/// Largest `cmap` table and table directory read.
const MAX_CMAP: usize = 4 * 1024 * 1024;
const MAX_TABLES: usize = 512;
/// Most ranges the whole index keeps.
const MAX_RANGES: usize = 1 << 20;
/// Most characters queued for the worker by callers that do not wait.
const MAX_PENDING: usize = 4096;

/// Whose shapes of Chinese characters a face draws. One character often has several.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Han {
    Japanese,
    Korean,
    Simplified,
    Traditional,
    HongKong,
}
impl Han {
    /// What somebody with this language setting reads, such as `zh_TW.UTF-8` or `ja-JP`.
    pub(crate) fn of_tag(tag: &str) -> Option<Self> {
        let tag = tag.to_ascii_lowercase();
        let mut parts = tag.split(['-', '_', '.', '@']);
        let language = parts.next()?;
        let rest: Vec<&str> = parts.collect();
        match language {
            "ja" => Some(Self::Japanese),
            "ko" => Some(Self::Korean),
            "zh" if rest.contains(&"hk") || rest.contains(&"mo") => Some(Self::HongKong),
            "zh" if rest.contains(&"tw") || rest.contains(&"hant") => Some(Self::Traditional),
            "zh" => Some(Self::Simplified),
            _ => None,
        }
    }
    /// What the family name of a face says, such as `Noto Sans CJK SC`, or its Windows file name.
    pub(crate) fn of_face(family: &str, file: &str) -> Option<Self> {
        let word = |names: &[&str]| family.split(' ').any(|w| names.contains(&w));
        let file = file.to_ascii_lowercase();
        let starts = |names: &[&str]| names.iter().any(|n| file.starts_with(n));
        if word(&["KR"]) || starts(&["malgun"]) {
            Some(Self::Korean)
        } else if word(&["JP", "Gothic", "Mincho"]) || starts(&["yugoth", "meiryo", "msgothic"]) {
            Some(Self::Japanese)
        } else if word(&["SC", "CN", "WenQuanYi"]) || starts(&["msyh", "simsun"]) {
            Some(Self::Simplified)
        } else if word(&["TC", "TW"]) || starts(&["msjh", "mingliu"]) {
            Some(Self::Traditional)
        } else {
            word(&["HK"]).then_some(Self::HongKong)
        }
    }
    /// How far the shapes of `other` are from these, the nearest first.
    fn distance(self, other: Self) -> usize {
        use Han::{HongKong, Japanese, Korean, Simplified, Traditional};
        let order = match self {
            Japanese => [Japanese, Korean, Traditional, HongKong, Simplified],
            Korean => [Korean, Japanese, Traditional, HongKong, Simplified],
            Simplified => [Simplified, Japanese, Traditional, HongKong, Korean],
            Traditional => [Traditional, HongKong, Japanese, Korean, Simplified],
            HongKong => [HongKong, Traditional, Japanese, Korean, Simplified],
        };
        order.iter().position(|h| *h == other).unwrap_or(5)
    }
}

/// Whether `ch` is Chinese, Japanese or Korean writing or its punctuation.
fn is_cjk(ch: char) -> bool {
    matches!(ch as u32, 0x1100..=0x11ff | 0x2e80..=0xa4cf | 0xac00..=0xd7ff | 0xf900..=0xfaff
        | 0xfe30..=0xfe4f | 0xff00..=0xffef | 0x20000..=0x3ffff)
}

/// One indexed face: where it is and which characters its `cmap` names.
struct Entry {
    path: PathBuf,
    index: usize,
    /// Sorted, disjoint ranges.
    covers: Vec<(u32, u32)>,
    han: Option<Han>,
}

impl Entry {
    /// Opens the file and parses the face.
    fn load(&self) -> Option<TrueTypeFont> {
        let meta = fs::metadata(&self.path).ok()?;
        if !meta.is_file() || meta.len() > MAX_FILE {
            return None;
        }
        TrueTypeFont::from_file(FontFile::open(&self.path)?, self.index).map(TrueTypeFont::regular)
    }
}

/// Whether sorted, disjoint `ranges` include `ch`.
pub(crate) fn covers(ranges: &[(u32, u32)], ch: char) -> bool {
    let cp = ch as u32;
    let at = ranges.partition_point(|&(_, end)| end < cp);
    ranges.get(at).is_some_and(|&(start, _)| start <= cp)
}

fn read_at(file: &mut File, offset: u64, len: usize) -> Option<Vec<u8>> {
    file.seek(SeekFrom::Start(offset)).ok()?;
    let mut bytes = vec![0; len];
    file.read_exact(&mut bytes).ok()?;
    Some(bytes)
}

fn be32(bytes: &[u8], at: usize) -> Option<u32> {
    let b = bytes.get(at..at + 4)?;
    Some(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
}

/// The `(face index, covered ranges)` of each TrueType outline face in the file at
/// `path`, reading only its headers, table directories and `cmap` tables. Files
/// larger than `max_len` are skipped.
pub(crate) fn file_coverage(path: &Path, max_len: u64) -> Vec<(usize, Vec<(u32, u32)>)> {
    // Checked before opening: opening a FIFO would block.
    let usable = fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() <= max_len);
    let Some(mut file) = usable.then(|| File::open(path).ok()).flatten() else {
        return Vec::new();
    };
    let Some(header) = read_at(&mut file, 0, 12) else {
        return Vec::new();
    };
    let offsets: Vec<u64> = if header.starts_with(b"ttcf") {
        let count = be32(&header, 8).map_or(0, |n| (n as usize).min(MAX_COLLECTION));
        let Some(table) = read_at(&mut file, 12, count * 4) else {
            return Vec::new();
        };
        (0..count)
            .filter_map(|i| be32(&table, i * 4).map(u64::from))
            .collect()
    } else {
        vec![0]
    };
    offsets
        .into_iter()
        .enumerate()
        .filter_map(|(index, offset)| {
            let ranges = crate::ttf::cmap_coverage(&read_cmap(&mut file, offset)?);
            (!ranges.is_empty()).then_some((index, ranges))
        })
        .collect()
}

/// The `cmap` table of the face whose table directory starts at `offset`, when the
/// face has the tables the parser needs.
fn read_cmap(file: &mut File, offset: u64) -> Option<Vec<u8>> {
    let header = read_at(file, offset, 12)?;
    let count = usize::from(u16::from_be_bytes([header[4], header[5]]));
    if count > MAX_TABLES {
        return None;
    }
    let directory = read_at(file, offset + 12, count * 16)?;
    let table = |tag: &[u8; 4]| directory.chunks_exact(16).find(|r| r.starts_with(tag));
    for tag in [b"head", b"hhea", b"hmtx", b"maxp"] {
        table(tag)?;
    }
    table(b"glyf")
        .and(table(b"loca"))
        .or_else(|| table(b"CFF "))
        .or_else(|| table(b"CFF2"))?;
    let record = table(b"cmap")?;
    let len = be32(record, 12)? as usize;
    if !(4..=MAX_CMAP).contains(&len) {
        return None;
    }
    read_at(file, u64::from(be32(record, 8)?), len)
}

/// Indexes `paths`, keeping their order.
fn build_index(paths: &[PathBuf]) -> Vec<Entry> {
    let mut out = Vec::new();
    let mut ranges = 0;
    for path in paths {
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let mut faces = None;
        for (index, covers) in file_coverage(path, MAX_FILE) {
            ranges += covers.len();
            if ranges > MAX_RANGES {
                return out;
            }
            let mut whose = || {
                let faces = faces.get_or_insert_with(|| crate::font::read_font_file(path));
                let face = faces.iter().find(|f| f.collection_index == index);
                Han::of_face(face.map_or("", |f| &f.family), name)
            };
            // Only faces with Chinese characters say whose shapes they have.
            let han = self::covers(&covers, '\u{4e00}').then(&mut whose).flatten();
            out.push(Entry {
                path: path.clone(),
                index,
                covers,
                han,
            });
        }
    }
    out
}

/// The first face that draws `ch`: those of the `hint` file, then the index in order.
/// Reads only files whose `cmap` names `ch`.
/// Writing of East Asia comes from the face nearest to what `reader` reads, if one says so.
fn find(
    index: &[Entry],
    hint: Option<&Path>,
    reader: Option<Han>,
    ch: char,
) -> Option<TrueTypeFont> {
    let draws = |entry: &Entry| {
        if !covers(&entry.covers, ch) {
            return None;
        }
        entry.load().filter(|f| f.drawable(ch).is_some())
    };
    if let Some(path) = hint {
        // The hinted file need not be one of the scanned ones.
        if !index.iter().any(|e| e.path == path) {
            let found = build_index(&[path.to_path_buf()]).iter().find_map(draws);
            if found.is_some() {
                return found;
            }
        }
    }
    let (first, mut rest): (Vec<&Entry>, Vec<&Entry>) =
        index.iter().partition(|e| Some(e.path.as_path()) == hint);
    if let Some(reader) = reader.filter(|_| is_cjk(ch)) {
        rest.sort_by_key(|e| e.han.map_or(6, |han| reader.distance(han)));
    }
    first.into_iter().chain(rest).find_map(draws)
}

/// The loaded faces and every answer given so far.
struct FallbackChain {
    faces: Vec<&'static TrueTypeFont>,
    resolved: HashMap<char, Option<(usize, u16)>>,
    limit: usize,
}

impl FallbackChain {
    fn new(limit: usize) -> Self {
        Self {
            faces: Vec::new(),
            resolved: HashMap::new(),
            limit,
        }
    }

    /// The answer for `ch` when it needs no file: remembered, or drawn by a loaded face.
    /// `Some(None)` is a final miss.
    fn known(&mut self, ch: char) -> Option<Option<(usize, u16)>> {
        if let Some(known) = self.resolved.get(&ch) {
            return Some(*known);
        }
        let found = self
            .faces
            .iter()
            .enumerate()
            .find_map(|(i, f)| f.drawable(ch).map(|id| (i, id)));
        if found.is_none() && self.faces.len() < self.limit {
            return None;
        }
        self.resolved.insert(ch, found);
        Some(found)
    }

    /// Records the outcome of a search for `ch`, keeping the face it found.
    fn settle(&mut self, ch: char, face: Option<TrueTypeFont>) -> Option<(usize, u16)> {
        if let Some(known) = self.known(ch) {
            return known;
        }
        let found = face.and_then(|f| {
            let id = f.drawable(ch)?;
            self.faces.push(Box::leak(Box::new(f)));
            Some((self.faces.len() - 1, id))
        });
        self.resolved.insert(ch, found);
        found
    }
}

struct State {
    chain: FallbackChain,
    queue: VecDeque<char>,
    /// Queued characters; `true` when a caller was answered without one and must repaint.
    pending: HashMap<char, bool>,
    running: bool,
    index: Option<Arc<Vec<Entry>>>,
}

/// A fallback chain filled by a background thread.
struct Fallback {
    state: Mutex<State>,
    done: Condvar,
    /// Font files, best first. Called once, on the worker.
    files: Box<dyn Fn() -> Vec<PathBuf> + Send + Sync>,
    /// The file the platform suggests for a character.
    hint: fn(char) -> Option<PathBuf>,
    reader: Option<Han>,
    /// Called when a character answered as missing has since been found.
    ready: Box<dyn Fn() + Send + Sync>,
}

impl Fallback {
    fn new(
        files: impl Fn() -> Vec<PathBuf> + Send + Sync + 'static,
        hint: fn(char) -> Option<PathBuf>,
        reader: Option<Han>,
        ready: impl Fn() + Send + Sync + 'static,
        limit: usize,
    ) -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(State {
                chain: FallbackChain::new(limit),
                queue: VecDeque::new(),
                pending: HashMap::new(),
                running: false,
                index: None,
            }),
            done: Condvar::new(),
            files: Box::new(files),
            hint,
            reader,
            ready: Box::new(ready),
        })
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn pause<'a>(&self, guard: MutexGuard<'a, State>) -> MutexGuard<'a, State> {
        self.done.wait(guard).unwrap_or_else(|e| e.into_inner())
    }

    /// Chain-local `(face, glyph)` for `ch`. With `wait` false, a character not yet
    /// searched for is queued and reported missing for now.
    fn resolve(self: &Arc<Self>, ch: char, wait: bool) -> Option<(usize, u16)> {
        let mut state = self.lock();
        if let Some(known) = state.chain.known(ch) {
            return known;
        }
        if !state.pending.contains_key(&ch) {
            if !wait && state.queue.len() >= MAX_PENDING {
                return None;
            }
            state.queue.push_back(ch);
        }
        *state.pending.entry(ch).or_default() |= !wait;
        if !state.running {
            state.running = true;
            let worker = Arc::clone(self);
            let spawned = std::thread::Builder::new()
                .name("font-fallback".into())
                .spawn(move || worker.work());
            if spawned.is_err() {
                drop(state);
                self.work();
                state = self.lock();
            }
        }
        if !wait {
            return None;
        }
        while state.running && !state.chain.resolved.contains_key(&ch) {
            state = self.pause(state);
        }
        state.chain.resolved.get(&ch).copied().flatten()
    }

    /// Waits until nothing is queued.
    fn drain(&self) {
        let mut state = self.lock();
        while state.running {
            state = self.pause(state);
        }
    }

    fn work(&self) {
        /// Releases waiters if the worker unwinds.
        struct Stop<'a>(&'a Fallback);
        impl Drop for Stop<'_> {
            fn drop(&mut self) {
                if std::thread::panicking() {
                    self.0.lock().running = false;
                    self.0.done.notify_all();
                }
            }
        }
        let _stop = Stop(self);
        let mut repaint = false;
        loop {
            let mut state = self.lock();
            let Some(ch) = state.queue.pop_front() else {
                if std::mem::take(&mut repaint) {
                    drop(state);
                    (self.ready)();
                    continue;
                }
                state.running = false;
                self.done.notify_all();
                return;
            };
            if state.chain.known(ch).is_none() {
                let index = state.index.clone();
                drop(state);
                let index = index.unwrap_or_else(|| Arc::new(build_index(&(self.files)())));
                let face = find(&index, (self.hint)(ch).as_deref(), self.reader, ch);
                state = self.lock();
                state.index = Some(index);
                state.chain.settle(ch, face);
            }
            let found = state.chain.resolved.get(&ch).is_some_and(Option::is_some);
            repaint |= state.pending.remove(&ch) == Some(true) && found;
            self.done.notify_all();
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

/// Recursively lists font files under `dirs` (depth ≤ 4, ≤ 4000 files),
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
            } else if path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
                ["ttf", "ttc", "otf", "otc"]
                    .iter()
                    .any(|known| e.eq_ignore_ascii_case(known))
            }) {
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
        "msjh.ttc",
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

static SYSTEM: OnceLock<Arc<Fallback>> = OnceLock::new();

fn system_hint(ch: char) -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        crate::platform::macos_native::font_path_for_char(ch).map(PathBuf::from)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = ch;
        None
    }
}

fn system() -> &'static Arc<Fallback> {
    SYSTEM.get_or_init(|| {
        Fallback::new(
            system_font_files,
            system_hint,
            crate::platform::locale::language()
                .as_deref()
                .and_then(Han::of_tag),
            || {
                crate::font::invalidate_shaping();
                crate::platform::wake::redraw_native_windows();
            },
            MAX_FACES,
        )
    })
}

thread_local! {
    static NATIVE_THREAD: Cell<bool> = const { Cell::new(false) };
    static WAITING: Cell<usize> = const { Cell::new(0) };
}

/// Marks this thread as running native windows: it no longer waits for fallback faces.
#[cfg(any(target_os = "macos", target_os = "linux", windows))]
pub(crate) fn mark_native_thread() {
    NATIVE_THREAD.set(true);
}

/// While held, this thread waits for fallback faces even if it runs native windows.
pub(crate) struct WaitScope;

impl Drop for WaitScope {
    fn drop(&mut self) {
        WAITING.set(WAITING.get().saturating_sub(1));
    }
}

/// For output that is produced once, such as a snapshot or an exported picture. Also
/// waits for searches already queued, so no line shaped without them is reused.
pub(crate) fn wait_scope() -> WaitScope {
    WAITING.set(WAITING.get() + 1);
    if let Some(fallback) = SYSTEM.get() {
        fallback.drain();
    }
    WaitScope
}

/// Chain-local `(face, glyph)` for `ch` from the process-wide system chain.
pub(crate) fn resolve(ch: char) -> Option<(usize, u16)> {
    if ch.is_control() {
        return None;
    }
    system().resolve(ch, !NATIVE_THREAD.get() || WAITING.get() > 0)
}

/// The loaded fallback face at chain-local `index`.
pub(crate) fn face(index: usize) -> Option<&'static TrueTypeFont> {
    SYSTEM.get()?.lock().chain.faces.get(index).copied()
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

    fn no_hint(_: char) -> Option<PathBuf> {
        None
    }

    /// Writes one single-character font per letter `A..` and returns their paths.
    fn letter_fonts(tag: &str, count: u8) -> (PathBuf, Vec<PathBuf>) {
        let root = std::env::temp_dir().join(format!("rusty-gui-{tag}-{}", std::process::id()));
        assert!(fs::create_dir_all(&root).is_ok());
        let paths = (0..count)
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
        (root, paths)
    }

    fn over(paths: Vec<PathBuf>, limit: usize) -> Arc<Fallback> {
        Fallback::new(move || paths.clone(), no_hint, None, || {}, limit)
    }

    fn faces(fallback: &Fallback) -> usize {
        fallback.lock().chain.faces.len()
    }

    #[test]
    fn the_index_names_each_files_characters_without_loading_faces() {
        let (root, paths) = letter_fonts("index", 3);
        let index = build_index(&paths);
        assert_eq!(index.len(), 3);
        assert!(covers(&index[1].covers, 'B'));
        assert!(!covers(&index[1].covers, 'A') && !covers(&index[1].covers, 'C'));
        assert!(file_coverage(&paths[0], 4).is_empty(), "size limit");
        assert!(file_coverage(&root, MAX_FILE).is_empty(), "not a file");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_miss_loads_no_face_and_a_hit_loads_only_its_own() {
        let (root, paths) = letter_fonts("chain", 20);
        let fallback = over(paths, MAX_FACES);
        assert_eq!(fallback.resolve('\u{e0b0}', true), None);
        assert_eq!(faces(&fallback), 0);
        // The miss is remembered.
        assert_eq!(fallback.lock().chain.known('\u{e0b0}'), Some(None));
        assert_eq!(fallback.resolve('T', true), Some((0, 1)));
        assert_eq!(fallback.resolve('A', true), Some((1, 1)));
        assert_eq!(fallback.resolve('A', true), Some((1, 1)));
        assert_eq!(faces(&fallback), 2);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn loaded_faces_are_bounded() {
        let (root, paths) = letter_fonts("limit", 3);
        let fallback = over(paths, 1);
        assert_eq!(fallback.resolve('B', true), Some((0, 1)));
        assert_eq!(fallback.resolve('C', true), None);
        assert_eq!(faces(&fallback), 1);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_caller_that_cannot_wait_is_told_when_the_face_is_ready() {
        let (root, paths) = letter_fonts("async", 2);
        let ready = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count = Arc::clone(&ready);
        let fallback = Fallback::new(
            move || paths.clone(),
            no_hint,
            None,
            move || {
                count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            },
            MAX_FACES,
        );
        assert_eq!(fallback.resolve('B', false), None);
        fallback.drain();
        assert_eq!(ready.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert_eq!(fallback.resolve('B', false), Some((0, 1)));
        // A miss and a waited-for hit need no repaint.
        assert_eq!(fallback.resolve('z', false), None);
        assert_eq!(fallback.resolve('A', true), Some((1, 1)));
        fallback.drain();
        assert_eq!(ready.load(std::sync::atomic::Ordering::SeqCst), 1);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_hinted_file_is_tried_first_even_when_unscanned() {
        let (root, paths) = letter_fonts("hint", 1);
        assert!(find(&[], Some(&paths[0]), None, 'A').is_some());
        assert!(find(&[], None, None, 'A').is_none());
        let _ = fs::remove_dir_all(&root);
    }

    /// The same character looks different in Tokyo and in Shanghai.
    #[test]
    fn a_reader_gets_the_shapes_of_their_own_country() {
        for (tag, family, file) in [
            ("ja_JP.UTF-8", "Noto Sans CJK JP", "NotoSansCJK-Regular.ttc"),
            ("ko-KR", "Malgun Gothic", "malgun.ttf"),
            ("zh_CN.UTF-8", "Noto Sans CJK SC", "NotoSansCJK-Regular.ttc"),
            ("zh-Hant-TW", "Microsoft JhengHei", "msjh.ttc"),
            ("zh_HK", "Noto Sans CJK HK", "NotoSansCJK-Regular.ttc"),
        ] {
            let reader = Han::of_tag(tag);
            assert!(reader.is_some());
            assert_eq!(reader, Han::of_face(family, file), "{tag}");
        }
        assert_eq!(Han::of_tag("en_US.UTF-8"), None);

        let (root, paths) = letter_fonts("han", 2);
        let entry = |n: usize, han| {
            let font = crate::ttf::testfont::build(
                &['\u{76f4}'],
                1000 + n as u16,
                &[crate::ttf::testfont::square()],
                None,
            );
            assert!(fs::write(&paths[n], font).is_ok());
            Entry {
                path: paths[n].clone(),
                index: 0,
                covers: vec![(0x76f4, 0x76f4)],
                han: Some(han),
            }
        };
        let index = [entry(0, Han::Japanese), entry(1, Han::Simplified)];
        let units = |reader| find(&index, None, reader, '\u{76f4}').map(|f| f.units_per_em());
        assert_eq!(units(Some(Han::Simplified)), Some(1001.));
        assert_eq!(units(Some(Han::Traditional)), Some(1000.));
        assert_eq!(units(None), Some(1000.));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn whitespace_without_outlines_still_resolves() {
        let Some(font) = installed_font() else { return };
        let fallback = over(vec![font], 2);
        if let Some((_, id)) = fallback.resolve(' ', true) {
            assert_ne!(id, 0);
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
