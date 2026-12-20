//! The page list, menus, link rules and reference index of the documentation site.
use std::cell::RefCell;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

/// One page of the site.
#[derive(Clone, Debug)]
pub struct Page {
    /// Address below the site root, such as `/docs/themes/`.
    pub path: String,
    /// Source file relative to the repository root.
    pub source: String,
    /// Menu label, when the page title is too long for a menu.
    pub label: Option<String>,
    /// Index of the documentation group listing the page.
    pub group: Option<usize>,
}

/// A titled run of pages in the documentation menu.
#[derive(Clone, Debug)]
pub struct Group {
    /// Heading above the pages.
    pub title: String,
    /// Indexes into [`Manifest::pages`].
    pub pages: Vec<usize>,
}

/// Everything `docs/site/site.txt` declares.
#[derive(Clone, Debug, Default)]
pub struct Manifest {
    /// Links in the page header as label and address.
    pub nav: Vec<(String, String)>,
    /// Every page in declaration order.
    pub pages: Vec<Page>,
    /// Documentation menu groups.
    pub groups: Vec<Group>,
}

impl Manifest {
    /// Reads the manifest. Each line starts with `nav`, `group` or `page`.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut manifest = Self::default();
        for (number, raw) in text.lines().enumerate() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let fail = |reason: &str| format!("site.txt line {}: {reason}", number + 1);
            let (keyword, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
            let rest = rest.trim();
            match keyword {
                "group" => {
                    if rest.is_empty() {
                        return Err(fail("a group needs a title"));
                    }
                    manifest.groups.push(Group {
                        title: rest.to_owned(),
                        pages: Vec::new(),
                    });
                }
                "nav" => {
                    let (address, label) = rest
                        .split_once(char::is_whitespace)
                        .ok_or_else(|| fail("expected an address and a label"))?;
                    manifest
                        .nav
                        .push((label.trim().to_owned(), address.to_owned()));
                }
                "page" => {
                    let mut parts = rest.splitn(3, char::is_whitespace);
                    let path = parts.next().unwrap_or_default();
                    let rest = parts.collect::<Vec<_>>().join(" ");
                    let (source, label) = rest
                        .trim()
                        .split_once(char::is_whitespace)
                        .map_or((rest.trim(), ""), |(source, label)| (source, label.trim()));
                    if !path.starts_with('/') || source.is_empty() {
                        return Err(fail("expected an address starting with / and a source"));
                    }
                    if manifest.by_path(path).is_some() {
                        return Err(fail("the address is already taken"));
                    }
                    let group = manifest.groups.len().checked_sub(1);
                    if let Some(group) = group {
                        manifest.groups[group].pages.push(manifest.pages.len());
                    }
                    manifest.pages.push(Page {
                        path: path.to_owned(),
                        source: source.to_owned(),
                        label: (!label.is_empty()).then(|| label.to_owned()),
                        group,
                    });
                }
                _ => return Err(fail("expected nav, group or page")),
            }
        }
        Ok(manifest)
    }

    /// Finds the page generated from a repository file.
    pub fn by_source(&self, source: &str) -> Option<&Page> {
        self.pages.iter().find(|page| page.source == source)
    }

    /// Finds the page at a site address.
    pub fn by_path(&self, path: &str) -> Option<&Page> {
        self.pages.iter().find(|page| page.path == path)
    }
}

/// File written for a site address.
pub fn output_file(path: &str) -> String {
    let trimmed = path.trim_start_matches('/');
    if trimmed.is_empty() || trimmed.ends_with('/') {
        format!("{trimmed}index.html")
    } else {
        trimmed.to_owned()
    }
}

/// Prefix that leads from a page back to the site root.
pub fn root_prefix(path: &str) -> String {
    let depth = path.trim_start_matches('/').matches('/').count();
    if depth == 0 {
        "./".to_owned()
    } else {
        "../".repeat(depth)
    }
}

/// Resolves `relative` against the directory of a repository file. `None` leaves the repository.
pub fn join(from: &str, relative: &str) -> Option<String> {
    let mut parts: Vec<&str> = from.split('/').collect();
    parts.pop();
    for part in relative.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            _ => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

/// Fields of the package manifest shown on the site.
#[derive(Clone, Debug, Default)]
pub struct Package {
    /// Crate version.
    pub version: String,
    /// Minimum supported compiler.
    pub rust: String,
    /// Source repository address without a trailing slash.
    pub repository: String,
    /// License expression.
    pub license: String,
    /// Entries under any dependency table.
    pub dependencies: usize,
}

impl Package {
    /// Reads the values from `Cargo.toml` text.
    pub fn parse(manifest: &str) -> Self {
        let mut package = Self::default();
        let mut section = "";
        for raw in manifest.lines() {
            let line = raw.split('#').next().unwrap_or_default().trim();
            if line.is_empty() {
                continue;
            }
            if line.starts_with('[') {
                section = line;
                continue;
            }
            if section.contains("dependencies") {
                package.dependencies += 1;
            }
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let value = value.trim().trim_matches('"').to_owned();
            if section == "[package]" {
                match key.trim() {
                    "version" => package.version = value,
                    "rust-version" => package.rust = value,
                    "repository" => package.repository = value.trim_end_matches('/').to_owned(),
                    "license" => package.license = value,
                    _ => {}
                }
            }
        }
        package
    }
}

/// Figures counted from the working tree.
#[derive(Clone, Copy, Debug, Default)]
pub struct Stats {
    /// Lines of Rust under `src/`.
    pub lines: usize,
    /// Functions marked as tests under `src/` and `tests/`.
    pub tests: usize,
    /// Runnable programs under `examples/`.
    pub examples: usize,
}

fn rust_files(dir: &Path, deep: bool, files: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if deep {
                rust_files(&path, deep, files);
            }
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            files.push(path);
        }
    }
}

impl Stats {
    /// Counts source lines, tests and examples below `repo`.
    pub fn count(repo: &Path) -> Self {
        let mut stats = Self::default();
        let mut source = Vec::new();
        rust_files(&repo.join("src"), true, &mut source);
        let mut tests = Vec::new();
        rust_files(&repo.join("tests"), true, &mut tests);
        for (path, library) in source
            .iter()
            .map(|path| (path, true))
            .chain(tests.iter().map(|path| (path, false)))
        {
            let Ok(text) = fs::read_to_string(path) else {
                continue;
            };
            if library {
                stats.lines += text.lines().count();
            }
            stats.tests += text.lines().filter(|line| line.trim() == "#[test]").count();
        }
        let mut examples = Vec::new();
        rust_files(&repo.join("examples"), false, &mut examples);
        stats.examples = examples.len();
        stats
    }
}

/// Generated reference pages, indexed by item name.
#[derive(Debug, Default)]
pub struct Api {
    root: PathBuf,
    items: HashMap<String, Vec<String>>,
    modules: Vec<String>,
    pages: RefCell<HashMap<String, String>>,
}

const KINDS: [&str; 7] = ["struct", "enum", "trait", "fn", "type", "constant", "macro"];

fn identifier(text: &str) -> bool {
    let mut chars = text.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn is_type(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_uppercase())
}

impl Api {
    /// Indexes the reference under `root`, the directory holding the crate's pages.
    pub fn index(root: &Path) -> Self {
        let mut api = Self {
            root: root.to_owned(),
            ..Self::default()
        };
        api.walk(root, "");
        api
    }

    /// Whether any reference pages were found.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    fn walk(&mut self, dir: &Path, prefix: &str) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let path = entry.path();
            if path.is_dir() {
                let inner = format!("{prefix}{name}/");
                self.modules.push(inner.clone());
                self.walk(&path, &inner);
                continue;
            }
            let Some(stem) = name.strip_suffix(".html") else {
                continue;
            };
            let Some((kind, item)) = stem.split_once('.') else {
                continue;
            };
            if KINDS.contains(&kind) && identifier(item) {
                self.items
                    .entry(item.to_owned())
                    .or_default()
                    .push(format!("{prefix}{name}"));
            }
        }
    }

    /// Picks the page for `name` whose modules include `qualifiers` in order.
    fn item(&self, name: &str, qualifiers: &[&str]) -> Option<&str> {
        let wanted: String = qualifiers.iter().map(|q| format!("{q}/")).collect();
        let mut found: Vec<&String> = self
            .items
            .get(name)?
            .iter()
            .filter(|path| {
                let modules = path.rsplit_once('/').map_or("", |(modules, _)| modules);
                wanted.is_empty() || format!("{modules}/").contains(&wanted)
            })
            .collect();
        // Widgets are what most pages mean; otherwise the shallowest definition wins.
        found.sort_by_key(|path| (!path.starts_with("widgets/"), path.matches('/').count()));
        match found.as_slice() {
            [] => None,
            [only] => Some(only.as_str()),
            [first, second, ..] => {
                let rank = |path: &str| (!path.starts_with("widgets/"), path.matches('/').count());
                (rank(first) != rank(second)).then_some(first.as_str())
            }
        }
    }

    fn contains(&self, page: &str, needle: &str) -> bool {
        let mut pages = self.pages.borrow_mut();
        let text = pages
            .entry(page.to_owned())
            .or_insert_with(|| fs::read_to_string(self.root.join(page)).unwrap_or_default());
        text.contains(needle)
    }

    /// Reference page for code such as `Button`, `Theme::generate` or `probe::audit_tree`.
    ///
    /// The result is relative to the crate's reference directory. Bare lowercase names are
    /// skipped: they are usually methods or fields with many possible owners.
    pub fn find(&self, text: &str) -> Option<String> {
        let text = text
            .strip_suffix("()")
            .or_else(|| text.strip_suffix('!'))
            .unwrap_or(text);
        let mut parts: Vec<&str> = text.split("::").collect();
        if parts.iter().any(|part| !identifier(part)) {
            return None;
        }
        if parts.len() > 1 && matches!(parts[0], "rusty_gui" | "crate") {
            parts.remove(0);
        }
        let (&last, qualifiers) = parts.split_last()?;
        // A member of a type: a method, an enum variant or an associated constant.
        if let Some((&owner, modules)) = qualifiers.split_last() {
            if is_type(owner) {
                let page = self.item(owner, modules)?;
                let anchor = ["method", "variant", "tymethod", "associatedconstant"]
                    .iter()
                    .map(|kind| format!("{kind}.{last}"))
                    .find(|anchor| self.contains(page, &format!("id=\"{anchor}\"")));
                return Some(match anchor {
                    Some(anchor) => format!("{page}#{anchor}"),
                    None => page.to_owned(),
                });
            }
        }
        if is_type(last) || !qualifiers.is_empty() {
            if let Some(page) = self.item(last, qualifiers) {
                return Some(page.to_owned());
            }
        }
        // A module path such as `platform::site`.
        if !qualifiers.is_empty() || text.starts_with("rusty_gui::") {
            let module = format!("{}/", parts.join("/"));
            if self.modules.contains(&module) {
                return Some(format!("{module}index.html"));
            }
        }
        None
    }
}

/// Width and height of a PNG, WebP or GIF file read from its header.
pub fn image_size(path: &Path) -> Option<(u32, u32)> {
    use std::io::Read;
    let mut head = [0u8; 32];
    let read = fs::File::open(path).ok()?.read(&mut head).ok()?;
    let head = head.get(..read)?;
    let le16 = |at: usize| {
        Some(u32::from(u16::from_le_bytes([
            *head.get(at)?,
            *head.get(at + 1)?,
        ])))
    };
    let le24 = |at: usize| Some(le16(at)? | u32::from(*head.get(at + 2)?) << 16);
    if head.starts_with(b"\x89PNG\r\n\x1a\n") {
        let be32 = |at: usize| {
            let bytes = head.get(at..at + 4)?;
            Some(u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
        };
        return Some((be32(16)?, be32(20)?));
    }
    if head.starts_with(b"GIF8") {
        return Some((le16(6)?, le16(8)?));
    }
    if head.starts_with(b"RIFF") && head.get(8..12) == Some(b"WEBP") {
        return match head.get(12..16)? {
            b"VP8X" => Some((le24(24)? + 1, le24(27)? + 1)),
            b"VP8 " => Some((le16(26)? & 0x3fff, le16(28)? & 0x3fff)),
            b"VP8L" => {
                let bits = u32::from_le_bytes([
                    *head.get(21)?,
                    *head.get(22)?,
                    *head.get(23)?,
                    *head.get(24)?,
                ]);
                Some(((bits & 0x3fff) + 1, ((bits >> 14) & 0x3fff) + 1))
            }
            _ => None,
        };
    }
    None
}
