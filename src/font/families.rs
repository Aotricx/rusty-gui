//! Installed font discovery: scans the operating system's font folders (and fontconfig-style
//! folders) and reads each face's family, style, weight, slant and pitch from its `name`,
//! `OS/2`, `head` and `post` tables, without loading glyph data.
//!
//! Only faces with outlines the built-in rasterizer can draw are listed: TrueType (`glyf`) and
//! PostScript (`CFF`, `CFF2`).

use std::collections::BTreeMap;
use std::fmt;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

/// One installed face (a single weight and slant of a family).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FontFace {
    /// Font file.
    pub path: PathBuf,
    /// Index of the face inside a `.ttc` collection (`0` for a plain `.ttf`).
    pub collection_index: usize,
    /// Family name, for example `DejaVu Sans`.
    pub family: String,
    /// Style name, for example `Bold Oblique`.
    pub style: String,
    /// CSS-style weight class, `100..=900` (`400` regular, `700` bold).
    pub weight: u16,
    /// Whether the face is italic or oblique.
    pub italic: bool,
    /// Whether the face is fixed-pitch.
    pub monospace: bool,
}

/// All installed faces sharing a family name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FontFamily {
    /// Family name as shown to people.
    pub name: String,
    /// Faces sorted by slant then weight.
    pub faces: Vec<FontFace>,
}

impl FontFamily {
    /// The face closest to `weight` with the requested slant. An upright request never picks
    /// an italic face; an italic request falls back to upright when the family has no italics.
    #[must_use]
    pub fn face(&self, weight: u16, italic: bool) -> Option<&FontFace> {
        let pick = |want_italic: bool| {
            self.faces
                .iter()
                .filter(|f| f.italic == want_italic)
                .min_by_key(|f| (f.weight.abs_diff(weight), f.weight))
        };
        if italic {
            pick(true).or_else(|| pick(false))
        } else {
            pick(false)
        }
    }

    /// Whether every face of the family is fixed-pitch.
    #[must_use]
    pub fn is_monospace(&self) -> bool {
        !self.faces.is_empty() && self.faces.iter().all(|f| f.monospace)
    }
}

/// Why a family could not be loaded or selected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FontError {
    /// No installed family has this name.
    NotFound(String),
    /// The family exists but none of its font files could be read and parsed.
    Unreadable(String),
}

impl fmt::Display for FontError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound(name) => write!(f, "font family \"{name}\" is not installed"),
            Self::Unreadable(name) => write!(f, "font family \"{name}\" could not be loaded"),
        }
    }
}

impl std::error::Error for FontError {}

fn env_path(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())
}

/// Folders the platform keeps fonts in, plus (on Linux and other Unix systems) every folder
/// named by fontconfig's `fonts.conf` files. Folders that do not exist are omitted.
#[must_use]
pub fn system_font_dirs() -> Vec<PathBuf> {
    let home = env_path("HOME").or_else(|| env_path("USERPROFILE"));
    let mut dirs: Vec<PathBuf> = Vec::new();
    if cfg!(target_os = "macos") {
        dirs.extend(
            [
                "/System/Library/Fonts",
                "/System/Library/Fonts/Supplemental",
                "/Library/Fonts",
            ]
            .map(PathBuf::from),
        );
        dirs.extend(home.iter().map(|h| h.join("Library/Fonts")));
    } else if cfg!(target_os = "windows") {
        let windir = env_path("WINDIR")
            .or_else(|| env_path("SystemRoot"))
            .unwrap_or_else(|| PathBuf::from("C:\\Windows"));
        dirs.push(windir.join("Fonts"));
        dirs.extend(env_path("LOCALAPPDATA").map(|p| p.join("Microsoft\\Windows\\Fonts")));
    } else {
        let xdg_home =
            env_path("XDG_DATA_HOME").or_else(|| home.as_ref().map(|h| h.join(".local/share")));
        dirs.extend(["/usr/share/fonts", "/usr/local/share/fonts"].map(PathBuf::from));
        let data_dirs = std::env::var("XDG_DATA_DIRS").unwrap_or_default();
        dirs.extend(
            data_dirs
                .split(':')
                .filter(|d| !d.is_empty())
                .map(|d| Path::new(d).join("fonts")),
        );
        dirs.extend(home.iter().map(|h| h.join(".fonts")));
        dirs.extend(xdg_home.iter().map(|d| d.join("fonts")));
        let env = FontconfigEnv {
            home: home.clone(),
            xdg_data_home: xdg_home,
        };
        let mut conf_files = vec![PathBuf::from("/etc/fonts/fonts.conf")];
        if let Ok(entries) = fs::read_dir("/etc/fonts/conf.d") {
            let mut files: Vec<_> = entries.flatten().map(|e| e.path()).collect();
            files.sort();
            conf_files.extend(files);
        }
        conf_files.extend(home.iter().map(|h| h.join(".config/fontconfig/fonts.conf")));
        for file in conf_files {
            if let Ok(xml) = fs::read_to_string(&file) {
                dirs.extend(fontconfig_dirs(&xml, &env));
            }
        }
    }
    let mut seen = Vec::new();
    dirs.retain(|d| {
        let fresh = !seen.contains(d);
        if fresh {
            seen.push(d.clone());
        }
        fresh && d.is_dir()
    });
    dirs
}

/// Values fontconfig substitutes into `<dir>` entries.
#[derive(Debug, Clone, Default)]
pub struct FontconfigEnv {
    /// Home directory, substituted for a leading `~`.
    pub home: Option<PathBuf>,
    /// `$XDG_DATA_HOME`, used by `prefix="xdg"` entries.
    pub xdg_data_home: Option<PathBuf>,
}

/// Extracts the `<dir>` entries of one fontconfig XML file. Supports the `~` shorthand and the
/// `prefix="xdg"` attribute. Relative entries without a prefix are ignored because they depend
/// on the configuration file's own location.
#[must_use]
pub fn fontconfig_dirs(xml: &str, env: &FontconfigEnv) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(start) = rest.find("<dir") {
        rest = &rest[start + 4..];
        // Reject tags that merely start with "dir" (for example `<directory>`).
        if !rest.starts_with(['>', ' ', '\t', '\n', '\r']) {
            continue;
        }
        let Some(open_end) = rest.find('>') else {
            break;
        };
        let attributes = &rest[..open_end];
        let Some(close) = rest.find("</dir>") else {
            break;
        };
        if close < open_end {
            continue;
        }
        let text = rest[open_end + 1..close].trim();
        rest = &rest[close + 6..];
        if text.is_empty() {
            continue;
        }
        let path = if attributes.contains("prefix=\"xdg\"") {
            env.xdg_data_home.as_ref().map(|d| d.join(text))
        } else if let Some(stripped) = text.strip_prefix('~') {
            env.home
                .as_ref()
                .map(|h| h.join(stripped.trim_start_matches(['/', '\\'])))
        } else if Path::new(text).is_absolute() {
            Some(PathBuf::from(text))
        } else {
            None
        };
        out.extend(path);
    }
    out
}

fn be16(d: &[u8], o: usize) -> Option<u16> {
    Some(u16::from_be_bytes(d.get(o..o + 2)?.try_into().ok()?))
}

fn be32(d: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_be_bytes(d.get(o..o + 4)?.try_into().ok()?))
}

/// Largest `name` table read from a font file.
const MAX_NAME_TABLE: usize = 1 << 20;

fn read_at(file: &mut File, offset: u64, len: usize) -> Option<Vec<u8>> {
    file.seek(SeekFrom::Start(offset)).ok()?;
    let mut buf = vec![0; len];
    let mut filled = 0;
    while filled < len {
        match file.read(&mut buf[filled..]).ok()? {
            0 => break,
            n => filled += n,
        }
    }
    buf.truncate(filled);
    Some(buf)
}

fn decode_name(record: &[u8], storage: &[u8]) -> Option<(u8, String)> {
    let platform = be16(record, 0)?;
    let encoding = be16(record, 2)?;
    let language = be16(record, 4)?;
    let length = usize::from(be16(record, 8)?);
    let offset = usize::from(be16(record, 10)?);
    let raw = storage.get(offset..offset + length)?;
    // Rank: Windows English, other Windows, Macintosh Roman.
    let (rank, text) = match (platform, encoding) {
        (3, 1 | 10) => {
            let units: Vec<u16> = raw
                .chunks_exact(2)
                .map(|c| u16::from_be_bytes([c[0], c[1]]))
                .collect();
            (
                if language == 0x409 { 0 } else { 1 },
                String::from_utf16(&units).ok()?,
            )
        }
        (1, 0) => (2, raw.iter().map(|&b| char::from(b)).collect()),
        _ => return None,
    };
    let text = text.trim().to_owned();
    (!text.is_empty()).then_some((rank, text))
}

/// Reads the face whose sfnt header is at `sfnt_offset`.
fn read_face(
    file: &mut File,
    path: &Path,
    collection_index: usize,
    sfnt_offset: u64,
) -> Option<FontFace> {
    let header = read_at(file, sfnt_offset, 12)?;
    // 0x00010000 (TrueType), "true", or "OTTO" with PostScript outlines.
    if !matches!(be32(&header, 0)?, 0x0001_0000 | 0x7472_7565 | 0x4f54_544f) {
        return None;
    }
    let count = usize::from(be16(&header, 4)?);
    let directory = read_at(file, sfnt_offset + 12, count * 16)?;
    let table = |tag: &[u8; 4]| {
        directory.chunks_exact(16).find_map(|r| {
            (&r[0..4] == tag).then(|| Some((u64::from(be32(r, 8)?), be32(r, 12)? as usize)))?
        })
    };
    table(b"glyf")
        .or_else(|| table(b"CFF "))
        .or_else(|| table(b"CFF2"))?;
    let (name_off, name_len) = table(b"name")?;
    let name = read_at(file, name_off, name_len.min(MAX_NAME_TABLE))?;
    let count = usize::from(be16(&name, 2)?);
    let storage = name.get(usize::from(be16(&name, 4)?)..)?;
    let mut best: BTreeMap<u16, (u8, String)> = BTreeMap::new();
    for i in 0..count {
        let Some(record) = name.get(6 + i * 12..6 + i * 12 + 12) else {
            break;
        };
        let id = be16(record, 6)?;
        if !matches!(id, 1 | 2 | 16 | 17) {
            continue;
        }
        if let Some((rank, text)) = decode_name(record, storage) {
            let better = best.get(&id).is_none_or(|(r, _)| rank < *r);
            if better {
                best.insert(id, (rank, text));
            }
        }
    }
    let family = best
        .remove(&16)
        .or_else(|| best.remove(&1))
        .map(|(_, t)| t)?;
    let style = best
        .remove(&17)
        .or_else(|| best.remove(&2))
        .map_or_else(|| "Regular".to_owned(), |(_, t)| t);
    let (mut weight, mut italic) = (400, false);
    if let Some((off, len)) = table(b"head") {
        if let Some(head) = read_at(file, off, len.min(54)) {
            let mac_style = be16(&head, 44).unwrap_or(0);
            weight = if mac_style & 1 != 0 { 700 } else { 400 };
            italic = mac_style & 2 != 0;
        }
    }
    if let Some((off, len)) = table(b"OS/2") {
        if let Some(os2) = read_at(file, off, len.min(64)) {
            if let Some(class) = be16(&os2, 4).filter(|c| (1..=1000).contains(c)) {
                weight = class;
            }
            if let Some(selection) = be16(&os2, 62) {
                italic = selection & 1 != 0 || (italic && selection & 0x40 == 0);
            }
        }
    }
    let monospace = table(b"post")
        .and_then(|(off, len)| read_at(file, off, len.min(16)))
        .and_then(|post| be32(&post, 12))
        .is_some_and(|fixed| fixed != 0);
    Some(FontFace {
        path: path.to_owned(),
        collection_index,
        family,
        style,
        weight,
        italic,
        monospace,
    })
}

/// Reads every supported face in one font file.
#[must_use]
pub fn read_font_file(path: &Path) -> Vec<FontFace> {
    let Ok(mut file) = File::open(path) else {
        return Vec::new();
    };
    let Some(head) = read_at(&mut file, 0, 16) else {
        return Vec::new();
    };
    if head.starts_with(b"ttcf") {
        let count = be32(&head, 8).unwrap_or(0).min(64) as usize;
        let Some(offsets) = read_at(&mut file, 12, count * 4) else {
            return Vec::new();
        };
        (0..count)
            .filter_map(|i| {
                let off = u64::from(be32(&offsets, i * 4)?);
                read_face(&mut file, path, i, off)
            })
            .collect()
    } else {
        read_face(&mut file, path, 0, 0).into_iter().collect()
    }
}

fn collect_files(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = entries.flatten().map(|e| e.path()).collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            if depth > 0 {
                collect_files(&path, depth - 1, out);
            }
        } else if path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
            matches!(
                e.to_ascii_lowercase().as_str(),
                "ttf" | "ttc" | "otf" | "otc"
            )
        }) {
            out.push(path);
        }
    }
}

/// Scans `dirs` (recursively, a few levels deep) and groups the faces found by family.
/// Families are sorted case-insensitively; hidden families whose name starts with `.` (macOS
/// system fonts) are omitted.
#[must_use]
pub fn scan_font_dirs(dirs: &[PathBuf]) -> Vec<FontFamily> {
    let mut files = Vec::new();
    for dir in dirs {
        collect_files(dir, 6, &mut files);
    }
    let mut families: BTreeMap<String, FontFamily> = BTreeMap::new();
    for face in files.iter().flat_map(|p| read_font_file(p)) {
        if face.family.starts_with('.') {
            continue;
        }
        let entry = families
            .entry(face.family.to_lowercase())
            .or_insert_with(|| FontFamily {
                name: face.family.clone(),
                faces: Vec::new(),
            });
        if !entry
            .faces
            .iter()
            .any(|f| f.path == face.path && f.collection_index == face.collection_index)
        {
            entry.faces.push(face);
        }
    }
    let mut out: Vec<FontFamily> = families.into_values().collect();
    for family in &mut out {
        family
            .faces
            .sort_by(|a, b| (a.italic, a.weight, &a.path).cmp(&(b.italic, b.weight, &b.path)));
    }
    out
}

fn installed_cell() -> &'static Mutex<Option<Arc<Vec<FontFamily>>>> {
    static CELL: OnceLock<Mutex<Option<Arc<Vec<FontFamily>>>>> = OnceLock::new();
    CELL.get_or_init(|| Mutex::new(None))
}

/// Every family installed in the system font folders. The first call scans the disk; later
/// calls return the cached result until [`refresh_installed_families`].
#[must_use]
pub fn installed_families() -> Arc<Vec<FontFamily>> {
    let mut cell = installed_cell().lock().unwrap_or_else(|e| e.into_inner());
    Arc::clone(cell.get_or_insert_with(|| Arc::new(scan_font_dirs(&system_font_dirs()))))
}

/// Rescans the system font folders (after the user installed a font).
pub fn refresh_installed_families() -> Arc<Vec<FontFamily>> {
    let fresh = Arc::new(scan_font_dirs(&system_font_dirs()));
    *installed_cell().lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::clone(&fresh));
    fresh
}

/// The first of `names` that is among `families` and passes `usable`, else any that does.
fn preferred<'a>(
    families: &'a [FontFamily],
    names: &[&str],
    usable: impl Fn(&FontFamily) -> bool,
) -> Option<&'a FontFamily> {
    let named = |name: &&str| {
        let mut same = families
            .iter()
            .filter(|f| f.name.eq_ignore_ascii_case(name));
        same.find(|f| usable(f))
    };
    names
        .iter()
        .find_map(named)
        .or_else(|| families.iter().find(|f| usable(f)))
}

/// Whether the regular face of `family` has the letters and digits of plain text.
fn writes_text(family: &FontFamily) -> bool {
    let Some(face) = family.face(400, false) else {
        return false;
    };
    crate::font_fallback::file_coverage(&face.path, u64::MAX)
        .into_iter()
        .filter(|(index, _)| *index == face.collection_index)
        .any(|(_, ranges)| {
            "AZaz09"
                .chars()
                .all(|ch| crate::font_fallback::covers(&ranges, ch))
        })
}

/// The face for interface text on a system that keeps its fonts in none of the known places.
pub(super) fn text_face(families: &[FontFamily]) -> Option<&FontFace> {
    const NAMES: &[&str] = &[
        "Adwaita Sans",
        "Inter",
        "Noto Sans",
        "Open Sans",
        "Roboto",
        "Ubuntu",
        "DejaVu Sans",
        "Liberation Sans",
        "Arimo",
        "FreeSans",
    ];
    let family = preferred(families, NAMES, |f| !f.is_monospace() && writes_text(f))
        .or_else(|| preferred(families, &[], writes_text))?;
    family.face(400, false)
}

/// The fixed-pitch family on such a system.
pub(super) fn mono_family(families: &[FontFamily]) -> Option<&FontFamily> {
    const NAMES: &[&str] = &[
        "DejaVu Sans Mono",
        "Noto Sans Mono",
        "Adwaita Mono",
        "Liberation Mono",
        "Hack",
        "Cousine",
    ];
    preferred(families, NAMES, |f| f.is_monospace() && writes_text(f))
}

/// Finds an installed family by name, ignoring case.
#[must_use]
pub fn find_family(name: &str) -> Option<FontFamily> {
    let wanted = name.trim().to_lowercase();
    installed_families()
        .iter()
        .find(|f| f.name.to_lowercase() == wanted)
        .cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name_record(id: u16, text: &str, offset: usize) -> Vec<u8> {
        let units: Vec<u8> = text.encode_utf16().flat_map(u16::to_be_bytes).collect();
        let mut r = Vec::new();
        for v in [3u16, 1, 0x409, id, units.len() as u16, offset as u16] {
            r.extend(v.to_be_bytes());
        }
        r
    }

    /// Builds a minimal TrueType file carrying only the tables the scanner reads.
    pub(super) fn synthetic_font(
        family: &str,
        style: &str,
        weight: u16,
        italic: bool,
        fixed: bool,
    ) -> Vec<u8> {
        synthetic_font_of(family, style, weight, italic, fixed, None)
    }

    /// The same with a `cmap` for the characters from the first to the last of `letters`.
    fn synthetic_font_of(
        family: &str,
        style: &str,
        weight: u16,
        italic: bool,
        fixed: bool,
        letters: Option<(char, char)>,
    ) -> Vec<u8> {
        let strings: Vec<(u16, &str)> = vec![(1, family), (2, style)];
        let mut storage = Vec::new();
        let mut records = Vec::new();
        for (id, text) in &strings {
            records.extend(name_record(*id, text, storage.len()));
            storage.extend(text.encode_utf16().flat_map(u16::to_be_bytes));
        }
        let mut name = Vec::new();
        for v in [0u16, strings.len() as u16, 6 + records.len() as u16] {
            name.extend(v.to_be_bytes());
        }
        name.extend(records);
        name.extend(storage);
        let mut head = vec![0u8; 54];
        head[44..46]
            .copy_from_slice(&(u16::from(weight >= 700) | (u16::from(italic) << 1)).to_be_bytes());
        let mut os2 = vec![0u8; 64];
        os2[4..6].copy_from_slice(&weight.to_be_bytes());
        os2[62..64].copy_from_slice(&u16::from(italic).to_be_bytes());
        let mut post = vec![0u8; 32];
        post[12..16].copy_from_slice(&u32::from(fixed).to_be_bytes());
        let mut tables: Vec<(&[u8; 4], Vec<u8>)> = vec![
            (b"OS/2", os2),
            (b"glyf", vec![0; 4]),
            (b"head", head),
            (b"name", name),
            (b"post", post),
        ];
        if let Some((from, to)) = letters {
            // One subtable of format 12 with one group.
            let mut cmap: Vec<u8> = [0u16, 1, 3, 10, 0, 12, 12, 0]
                .into_iter()
                .flat_map(u16::to_be_bytes)
                .collect();
            for v in [28, 0, 1, from as u32, to as u32, 1] {
                cmap.extend(v.to_be_bytes());
            }
            tables.insert(1, (b"cmap", cmap));
            for name in [b"hhea", b"hmtx", b"loca", b"maxp"] {
                tables.push((name, vec![0; 4]));
            }
        }
        let mut out = Vec::new();
        out.extend(0x0001_0000u32.to_be_bytes());
        out.extend((tables.len() as u16).to_be_bytes());
        out.extend([0u8; 6]);
        let mut offset = 12 + tables.len() * 16;
        for (tag, data) in &tables {
            out.extend(*tag);
            out.extend(0u32.to_be_bytes());
            out.extend((offset as u32).to_be_bytes());
            out.extend((data.len() as u32).to_be_bytes());
            offset += data.len();
        }
        for (_, data) in tables {
            out.extend(data);
        }
        out
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("rusty-gui-fonts-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(&dir);
        dir
    }

    #[test]
    fn scanner_reads_names_weights_slants_and_pitch() {
        let dir = temp_dir("scan");
        let nested = dir.join("nested/deeper");
        assert!(fs::create_dir_all(&nested).is_ok());
        let files = [
            (
                dir.join("a-regular.ttf"),
                synthetic_font("Acme Sans", "Regular", 400, false, false),
            ),
            (
                dir.join("a-bold.ttf"),
                synthetic_font("Acme Sans", "Bold", 700, false, false),
            ),
            (
                nested.join("a-italic.TTF"),
                synthetic_font("Acme Sans", "Italic", 400, true, false),
            ),
            (
                dir.join("m.ttf"),
                synthetic_font("Acme Mono", "Regular", 400, false, true),
            ),
            (
                dir.join("hidden.ttf"),
                synthetic_font(".Hidden", "Regular", 400, false, false),
            ),
            (dir.join("broken.ttf"), vec![0, 1, 2, 3]),
            (dir.join("notes.txt"), b"not a font".to_vec()),
        ];
        for (path, bytes) in &files {
            assert!(fs::write(path, bytes).is_ok());
        }
        let families = scan_font_dirs(std::slice::from_ref(&dir));
        let names: Vec<_> = families.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["Acme Mono", "Acme Sans"]);
        let sans = &families[1];
        assert_eq!(sans.faces.len(), 3);
        assert!(!sans.is_monospace());
        assert!(families[0].is_monospace());
        assert_eq!(
            sans.face(400, false).map(|f| f.style.as_str()),
            Some("Regular")
        );
        assert_eq!(
            sans.face(700, false).map(|f| f.style.as_str()),
            Some("Bold")
        );
        assert_eq!(sans.face(600, false).map(|f| f.weight), Some(700));
        assert_eq!(sans.face(400, true).map(|f| f.italic), Some(true));
        // No bold italic exists, so the italic request settles for the italic face.
        assert_eq!(
            sans.face(700, true).map(|f| f.style.as_str()),
            Some("Italic")
        );
        assert_eq!(families[0].face(400, true).map(|f| f.italic), Some(false));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn text_has_letters_wherever_the_system_keeps_its_fonts() {
        let dir = temp_dir("elsewhere");
        let latin = Some((' ', '~'));
        let font = |family, fixed, letters| {
            synthetic_font_of(family, "Regular", 400, false, fixed, letters)
        };
        let write = |name: &str, bytes: Vec<u8>| assert!(fs::write(dir.join(name), bytes).is_ok());
        let scan = || scan_font_dirs(std::slice::from_ref(&dir));
        let text = |families: &[FontFamily]| text_face(families).map(|f| f.family.clone());
        let mono = |families: &[FontFamily]| mono_family(families).map(|f| f.name.clone());

        write(
            "a.ttf",
            font("Acme Signs", false, Some(('\u{2190}', '\u{21ff}'))),
        );
        assert_eq!((text(&scan()), mono(&scan())), (None, None));
        write("b.ttf", font("Acme Mono", true, latin));
        let found = scan();
        assert_eq!(
            text(&found).as_deref(),
            Some("Acme Mono"),
            "better than boxes"
        );
        write("c.otf", font("Book Sans", false, latin));
        assert_eq!(text(&scan()).as_deref(), Some("Book Sans"));
        // One made for interfaces comes before the first in the alphabet.
        write("d.ttf", font("Noto Sans", false, latin));
        write("e.ttf", font("Noto Sans Mono", true, latin));
        let found = scan();
        assert_eq!(text(&found).as_deref(), Some("Noto Sans"));
        assert_eq!(mono(&found).as_deref(), Some("Noto Sans Mono"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn fontconfig_dir_entries_support_home_xdg_and_ignore_relative() {
        // A path rooted at "/" has no drive prefix on Windows. Exercise
        // native absolute paths on every target that runs this parser.
        let root = if cfg!(windows) { "C:/" } else { "/" };
        let home = PathBuf::from(root).join("home/ada");
        let env = FontconfigEnv {
            home: Some(home.clone()),
            xdg_data_home: Some(home.join(".local/share")),
        };
        let xml = format!(
            r#"<?xml version="1.0"?>
            <fontconfig>
              <dir>{root}usr/share/fonts</dir>
              <dir prefix="xdg">fonts</dir>
              <dir>~/.fonts</dir>
              <dir>relative/fonts</dir>
              <!-- <dir>{root}commented</dir> is still matched: comments are rare in dir lists -->
              <directory>{root}not/a/dir</directory>
              <cachedir>{root}var/cache/fontconfig</cachedir>
            </fontconfig>"#
        );
        let dirs = fontconfig_dirs(&xml, &env);
        let expected = [
            PathBuf::from(root).join("usr/share/fonts"),
            home.join(".local/share/fonts"),
            home.join(".fonts"),
        ];
        assert!(
            dirs.starts_with(&expected),
            "unexpected directories: {dirs:?}"
        );
        assert!(!dirs.contains(&PathBuf::from(root).join("not/a/dir")));
        assert!(!dirs.iter().any(|d| d.ends_with("relative/fonts")));
        assert!(fontconfig_dirs("<dir>/x", &env).is_empty());
    }
}
