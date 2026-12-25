//! The bytes of a font file.
//!
//! Fonts of the system are mapped instead of read. A Chinese font alone has over 60 MB, and text
//! needs a few pages of it. Mapped pages belong to the file, so programs share them and the
//! system drops them when memory is short. Only files nobody edits in place are mapped, since a
//! file that gets shorter while it is mapped ends the program.

use std::ops::Deref;
use std::path::Path;

/// Below this a private copy costs less than a mapping of its own.
#[cfg(any(target_os = "macos", target_os = "linux"))]
const MAPPED_FROM: u64 = 64 << 10;

/// The contents of a font file, in memory or mapped.
#[derive(Debug)]
pub(crate) enum FontFile {
    /// Bytes this program holds.
    Held(Vec<u8>),
    /// A file of the system.
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    Mapped(Mapping),
}

impl FontFile {
    /// The file at `path`, mapped if it belongs to the system.
    pub(crate) fn open(path: &Path) -> Option<Self> {
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        if of_the_system(path) {
            if let Some(mapping) = Mapping::new(path) {
                return Some(Self::Mapped(mapping));
            }
        }
        std::fs::read(path).ok().map(Self::Held)
    }
}

impl From<Vec<u8>> for FontFile {
    fn from(bytes: Vec<u8>) -> Self {
        Self::Held(bytes)
    }
}

impl Deref for FontFile {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        match self {
            Self::Held(bytes) => bytes,
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            Self::Mapped(mapping) => mapping.bytes(),
        }
    }
}

/// Whether the system installs `path` and replaces it as a whole: macOS seals its fonts, and
/// package managers put a new file in the place of an old one.
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn of_the_system(path: &Path) -> bool {
    let root = if cfg!(target_os = "macos") {
        "/System/Library/"
    } else {
        "/usr/share/fonts/"
    };
    path.starts_with(root) && !path.components().any(|part| part.as_os_str() == "..")
}

/// A read-only mapping of a whole file, removed on drop.
#[cfg(any(target_os = "macos", target_os = "linux"))]
#[derive(Debug)]
pub(crate) struct Mapping {
    at: std::ptr::NonNull<u8>,
    len: usize,
}

// SAFETY: the pages are read-only and stay mapped as long as the value lives.
#[cfg(any(target_os = "macos", target_os = "linux"))]
unsafe impl Send for Mapping {}
// SAFETY: as above.
#[cfg(any(target_os = "macos", target_os = "linux"))]
unsafe impl Sync for Mapping {}

#[cfg(any(target_os = "macos", target_os = "linux"))]
mod sys {
    use std::ffi::{c_int, c_long, c_void};
    unsafe extern "C" {
        pub fn mmap(
            at: *mut c_void,
            len: usize,
            protection: c_int,
            flags: c_int,
            file: c_int,
            offset: c_long,
        ) -> *mut c_void;
        pub fn munmap(at: *mut c_void, len: usize) -> c_int;
    }
    pub const PROT_READ: c_int = 1;
    pub const MAP_PRIVATE: c_int = 2;
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
impl Mapping {
    fn new(path: &Path) -> Option<Self> {
        use std::os::fd::AsRawFd;
        let file = std::fs::File::open(path).ok()?;
        let meta = file.metadata().ok()?;
        if !meta.is_file() || meta.len() < MAPPED_FROM {
            return None;
        }
        let len = usize::try_from(meta.len()).ok()?;
        // SAFETY: a new read-only private mapping of an open file. It outlives the descriptor.
        let at = unsafe {
            sys::mmap(
                std::ptr::null_mut(),
                len,
                sys::PROT_READ,
                sys::MAP_PRIVATE,
                file.as_raw_fd(),
                0,
            )
        };
        // A failure is reported as the address -1.
        if at as isize == -1 {
            return None;
        }
        Some(Self {
            at: std::ptr::NonNull::new(at.cast())?,
            len,
        })
    }

    fn bytes(&self) -> &[u8] {
        // SAFETY: `len` bytes from `at` are mapped readable until drop, and nothing writes them.
        unsafe { std::slice::from_raw_parts(self.at.as_ptr(), self.len) }
    }
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
impl Drop for Mapping {
    fn drop(&mut self) {
        // SAFETY: the mapping was made by `new` with this length and is not used afterwards.
        unsafe { sys::munmap(self.at.as_ptr().cast(), self.len) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    #[test]
    fn a_font_of_the_system_is_mapped_and_one_of_the_person_is_copied() {
        let mut seen = 0;
        for path in crate::font_fallback::system_font_files() {
            let Ok(meta) = std::fs::metadata(&path) else {
                continue;
            };
            if !of_the_system(&path) || meta.len() < MAPPED_FROM || seen == 3 {
                continue;
            }
            seen += 1;
            let file = FontFile::open(&path).expect("a listed font opens");
            assert!(matches!(file, FontFile::Mapped(_)), "{}", path.display());
            assert_eq!(*file, *std::fs::read(&path).expect("read"));
        }

        let own = std::env::temp_dir().join(format!("own-font-{}", std::process::id()));
        std::fs::write(&own, vec![7; 200_000]).expect("write");
        let file = FontFile::open(&own).expect("open");
        std::fs::write(&own, [1]).expect("somebody saves a shorter one");
        assert!(matches!(file, FontFile::Held(_)));
        assert!(file.iter().all(|b| *b == 7));
        std::fs::remove_file(&own).expect("remove");
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    #[test]
    fn only_the_folders_of_the_system_count() {
        let root = if cfg!(target_os = "macos") {
            "/System/Library/Fonts/Menlo.ttc"
        } else {
            "/usr/share/fonts/x/y.ttf"
        };
        assert!(of_the_system(Path::new(root)));
        for path in [
            "/Users/sam/Library/Fonts/a.ttf",
            "/home/sam/.fonts/a.ttf",
            "/System/Library/../../tmp/a.ttf",
            "/usr/share/fonts/../../../tmp/a.ttf",
        ] {
            assert!(!of_the_system(Path::new(path)), "{path}");
        }
    }
}
