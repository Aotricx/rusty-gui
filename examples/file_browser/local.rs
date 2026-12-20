//! The desktop-only read adapter. The gallery and portable hosts use supplied entries.
use rusty_gui::{
    BrowserEntry, BrowserRequest, EventResponse, FileBrowser, FileContent, decode_image,
    markdown::Language,
};
use std::{
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, Sender, TryRecvError},
    thread,
};

const TEXT_LIMIT: u64 = 64 * 1024;
const IMAGE_LIMIT: u64 = 8 * 1024 * 1024;

fn component(s: &str) -> bool {
    !matches!(s, "" | "." | "..")
        && !s.contains(['/', '\\', ':'])
        && !s.chars().any(char::is_control)
}
fn rejected() -> io::Error {
    io::Error::new(
        io::ErrorKind::PermissionDenied,
        "Not a regular entry in this folder",
    )
}
fn metadata(path: &Path) -> io::Result<fs::Metadata> {
    let m = path.symlink_metadata()?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        if m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(rejected());
        }
    }
    if !m.is_file() && !m.is_dir() {
        return Err(rejected());
    }
    Ok(m)
}

struct Root {
    base: PathBuf,
    name: String,
}
impl Root {
    fn name(path: &Path) -> String {
        path.file_name()
            .and_then(|s| s.to_str())
            .filter(|s| component(s))
            .unwrap_or("Files")
            .to_owned()
    }
    fn new(path: &Path) -> io::Result<Self> {
        let path = std::path::absolute(path)?;
        let mut ancestor = PathBuf::new();
        for part in path.components() {
            ancestor.push(part);
            if matches!(part, std::path::Component::Normal(_)) && !metadata(&ancestor)?.is_dir() {
                return Err(rejected());
            }
        }
        let base = path.canonicalize()?;
        if !metadata(&base)?.is_dir() {
            return Err(rejected());
        }
        Ok(Self {
            base,
            name: Self::name(&path),
        })
    }
    // Logical names always start with the chosen root and never contain native
    // path syntax. Check each ancestor again on every request, including after
    // a directory was replaced since it was first listed.
    fn resolve(&self, logical: &str) -> io::Result<PathBuf> {
        let mut parts = logical.split('/');
        if parts.next() != Some(&self.name) {
            return Err(rejected());
        }
        let mut path = self.base.clone();
        if !metadata(&path)?.is_dir() {
            return Err(rejected());
        }
        for part in parts {
            if !component(part) {
                return Err(rejected());
            }
            path.push(part);
            metadata(&path)?;
        }
        let actual = path.canonicalize()?;
        if !actual.starts_with(&self.base) {
            return Err(rejected());
        }
        Ok(path)
    }
    fn list(&self, logical: &str) -> io::Result<Vec<BrowserEntry>> {
        let path = self.resolve(logical)?;
        let mut rows = Vec::new();
        for entry in fs::read_dir(&path)? {
            let entry = entry?;
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            if !component(&name) {
                continue;
            }
            let Ok(m) = metadata(&entry.path()) else {
                continue;
            };
            rows.push((name, m));
        }
        self.resolve(logical)?;
        rows.sort_by_cached_key(|(name, m)| (!m.is_dir(), name.to_lowercase()));
        let mut entries = Vec::with_capacity(rows.len());
        for (name, m) in rows {
            let mut item = if m.is_dir() {
                BrowserEntry::lazy_folder(name)
            } else {
                let bytes = m.len();
                let detail = match bytes {
                    0..=1023 => format!("{bytes} B"),
                    1024..=1048575 => format!("{:.1} KB", bytes as f64 / 1024.),
                    _ => format!("{:.1} MB", bytes as f64 / 1048576.),
                };
                BrowserEntry::lazy_file(name, detail)
            };
            if let Some(age) = m.modified().ok().and_then(|t| t.elapsed().ok()) {
                item = item.with_modified(match age.as_secs() {
                    0..=59 => "Just now".into(),
                    n @ 60..=3599 => format!("{} min ago", n / 60),
                    n @ 3600..=86399 => format!("{} hr ago", n / 3600),
                    n => format!("{} d ago", n / 86400),
                });
            }
            entries.push(item);
        }
        Ok(entries)
    }
    fn preview(&self, logical: &str) -> FileContent {
        self.read(logical).unwrap_or(FileContent::Unknown)
    }
    fn read(&self, logical: &str) -> Option<FileContent> {
        let path = self.resolve(logical).ok()?;
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let image = matches!(ext.as_str(), "bmp" | "ppm" | "png");
        let kind = Language::from_tag(&ext);
        let text = matches!(
            ext.as_str(),
            "" | "txt"
                | "md"
                | "markdown"
                | "csv"
                | "tsv"
                | "rst"
                | "log"
                | "toml"
                | "yaml"
                | "yml"
                | "ini"
                | "html"
                | "css"
                | "xml"
                | "swift"
                | "kt"
                | "go"
                | "java"
                | "c"
                | "cpp"
                | "h"
        );
        if !image && !text && kind == Language::Plain {
            return None;
        }
        let limit = if image { IMAGE_LIMIT } else { TEXT_LIMIT };
        let before = metadata(&path).ok()?;
        if !before.is_file() || before.len() > limit {
            return None;
        }
        let file = fs::File::open(&path).ok()?;
        let opened = file.metadata().ok()?;
        if !opened.is_file() || opened.len() > limit || self.resolve(logical).ok()? != path {
            return None;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if (before.dev(), before.ino()) != (opened.dev(), opened.ino()) {
                return None;
            }
        }
        let mut data = Vec::with_capacity(opened.len() as usize);
        file.take(limit + 1).read_to_end(&mut data).ok()?;
        if data.len() as u64 > limit {
            return None;
        }
        if image {
            // BMP and PPM are uncompressed. Limit PNG expansion before decode.
            if data.starts_with(b"\x89PNG") {
                let w = u32::from_be_bytes(data.get(16..20)?.try_into().ok()?);
                let h = u32::from_be_bytes(data.get(20..24)?.try_into().ok()?);
                if w.checked_mul(h)? > 8 * 1024 * 1024 {
                    return None;
                }
            }
            return decode_image(&data)
                .ok()
                .map(|image| FileContent::Image(image.into()));
        }
        let content = String::from_utf8(data).ok()?;
        if content
            .chars()
            .any(|ch| ch.is_control() && !matches!(ch, '\t' | '\r' | '\n'))
        {
            return None;
        }
        Some(match ext.as_str() {
            "md" | "markdown" => FileContent::Markdown(content),
            _ if kind != Language::Plain => FileContent::Code(kind, content),
            _ => FileContent::Text(content),
        })
    }
}

enum Reply {
    Folder(io::Result<Vec<BrowserEntry>>),
    Preview(FileContent),
}

/// The widget owns the request queue. Only one decoded reply can be in flight.
pub(super) struct Worker {
    tx: Sender<BrowserRequest>,
    rx: Receiver<Reply>,
    pending: Option<BrowserRequest>,
}
impl Worker {
    pub(super) fn start(path: &Path) -> io::Result<(FileBrowser, Self)> {
        let path = std::path::absolute(path)?;
        let mut browser = FileBrowser::lazy(Root::name(&path));
        let (tx, requests) = mpsc::channel();
        let (results, rx) = mpsc::channel();
        thread::Builder::new()
            .name("file-browser".into())
            .spawn(move || {
                let root = Root::new(&path);
                for request in requests {
                    let reply = match request {
                        BrowserRequest::Folder(path) => Reply::Folder(match &root {
                            Ok(root) => root.list(&path),
                            Err(err) => Err(io::Error::new(err.kind(), err.to_string())),
                        }),
                        BrowserRequest::Preview(path) => Reply::Preview(
                            root.as_ref()
                                .map_or(FileContent::Unknown, |r| r.preview(&path)),
                        ),
                    };
                    if results.send(reply).is_err() {
                        break;
                    }
                }
            })?;
        let mut worker = Self {
            tx,
            rx,
            pending: None,
        };
        worker.submit(&mut browser);
        Ok((browser, worker))
    }
    fn submit(&mut self, browser: &mut FileBrowser) {
        if self.pending.is_some() {
            return;
        }
        if let Some(request) = browser.take_request() {
            let _ = self.tx.send(request.clone());
            self.pending = Some(request);
        }
    }
    fn apply(&mut self, browser: &mut FileBrowser, reply: Option<Reply>) -> io::Result<()> {
        let failure = || io::Error::new(io::ErrorKind::BrokenPipe, "File worker stopped");
        match (self.pending.take(), reply) {
            (Some(BrowserRequest::Folder(path)), Some(Reply::Folder(Ok(items)))) => {
                browser.supply_folder(&path, items)
            }
            (Some(BrowserRequest::Folder(path)), result) => {
                let err = match result {
                    Some(Reply::Folder(Err(e))) => e,
                    _ => failure(),
                };
                browser.fail_folder(&path, &err.to_string());
                return Err(err);
            }
            (Some(BrowserRequest::Preview(path)), Some(Reply::Preview(content))) => {
                browser.supply_preview(&path, content)
            }
            (Some(BrowserRequest::Preview(path)), _) => {
                browser.supply_preview(&path, FileContent::Unknown);
                return Err(failure());
            }
            _ => return Err(failure()),
        }
        Ok(())
    }
    pub(super) fn poll(&mut self, browser: &mut FileBrowser) -> EventResponse {
        self.submit(browser);
        if self.pending.is_none() {
            return EventResponse::IGNORED;
        }
        let changed = match self.rx.try_recv() {
            Err(TryRecvError::Empty) => false,
            result => {
                let _ = self.apply(browser, result.ok());
                self.submit(browser);
                true
            }
        };
        EventResponse {
            needs_repaint: changed,
            request_tick: self.pending.is_some(),
            ..EventResponse::IGNORED
        }
    }
    /// Headless snapshots have no window event loop. Wait only for the initial listing.
    pub(super) fn finish(&mut self, browser: &mut FileBrowser) -> io::Result<()> {
        self.submit(browser);
        if self.pending.is_some() {
            self.apply(browser, self.rx.recv().ok())?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    struct Fixture(PathBuf);
    impl Fixture {
        fn new(name: &str) -> io::Result<Self> {
            let root = std::env::temp_dir()
                .canonicalize()?
                .join(format!("rg-files-{name}-{}", std::process::id()));
            fs::create_dir(&root)?;
            Ok(Self(root))
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    #[test]
    fn reject_escapes_special_files_and_symlinks() -> io::Result<()> {
        let dir = Fixture::new("links")?;
        let leaf = dir.0.join("Docs");
        fs::create_dir(&leaf)?;
        fs::write(leaf.join("notes.txt"), "hello")?;
        let root = Root::new(&dir.0)?;
        for part in [
            "..",
            "../outside",
            "Docs/../notes.txt",
            "./Docs",
            "Docs//notes.txt",
            "/etc",
            "..\\outside",
            "C:foo",
        ] {
            assert!(
                root.resolve(&format!("{}/{part}", root.name)).is_err(),
                "{part}"
            );
        }
        assert!(root.resolve("different/Docs").is_err());
        #[cfg(unix)]
        {
            use std::os::unix::{fs::symlink, net::UnixListener};
            symlink(&leaf, dir.0.join("Alias"))?;
            symlink(leaf.join("notes.txt"), dir.0.join("copy.txt"))?;
            let _socket = UnixListener::bind(dir.0.join("socket"))?;
            assert!(Root::new(&dir.0.join("Alias")).is_err());
            for path in ["Alias/notes.txt", "copy.txt", "socket"] {
                assert!(root.resolve(&format!("{}/{path}", root.name)).is_err());
            }
        }
        assert_eq!(root.list(&root.name)?.len(), 1);
        Ok(())
    }
    #[test]
    fn previews_are_typed_and_bounded() -> io::Result<()> {
        let dir = Fixture::new("preview")?;
        let root = Root::new(&dir.0)?;
        let load = |name: &str, bytes: &[u8]| -> io::Result<FileContent> {
            fs::write(dir.0.join(name), bytes)?;
            Ok(root.preview(&format!("{}/{name}", root.name)))
        };
        assert!(matches!(
            load("draft.md", b"# Heading")?,
            FileContent::Markdown(_)
        ));
        assert!(matches!(
            load("hello.RS", b"fn main() {}")?,
            FileContent::Code(Language::Rust, _)
        ));
        assert!(matches!(load("notes.txt", b"notes")?, FileContent::Text(_)));
        assert!(matches!(
            load("data.txt", b"abc\0xyz")?,
            FileContent::Unknown
        ));
        assert!(matches!(
            load("file.zz", b"unsupported")?,
            FileContent::Unknown
        ));
        let pixels = rusty_gui::png::encode_png(1, 1, &[0, 0, 0, 255]);
        assert!(matches!(load("map.PNG", &pixels)?, FileContent::Image(_)));
        assert!(matches!(
            load("map.ppm", b"P3\n1 1\n255\n12 45 67\n")?,
            FileContent::Image(_)
        ));
        assert!(matches!(load("broken.png", b"bad")?, FileContent::Unknown));
        let mut big = fs::File::create(dir.0.join("big.txt"))?;
        big.write_all(b"notes")?;
        big.set_len(TEXT_LIMIT + 1)?;
        assert!(matches!(
            root.preview(&format!("{}/big.txt", root.name)),
            FileContent::Unknown
        ));
        Ok(())
    }
    #[test]
    fn worker_serves_only_opened_folders_and_stops_requesting_ticks() -> io::Result<()> {
        let dir = Fixture::new("worker")?;
        fs::create_dir(dir.0.join("Docs"))?;
        fs::write(dir.0.join("Docs/readme.md"), "# Title")?;
        let (mut browser, mut worker) = Worker::start(&dir.0)?;
        let root = browser.current_path().to_owned();
        for path in ["", "/Docs", "/Docs/readme.md"] {
            if !path.is_empty() {
                assert!(browser.open(&format!("{root}{path}")));
            }
            worker.finish(&mut browser)?;
            assert!(!worker.poll(&mut browser).request_tick);
            assert_eq!(browser.visible_count(), 1);
        }
        assert_eq!(
            browser.previewing(),
            Some(format!("{root}/Docs/readme.md").as_str())
        );
        Ok(())
    }
}
