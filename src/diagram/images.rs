//! Loading pictures: a shared pixel budget, bounded file reads and a background worker.

use super::scene::{Element, ElementKind, FileEntry};
use crate::Point;
use crate::files::PickedFile;
use crate::scene::{ImageData, MAX_IMAGE_BYTES};
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

/// Decoded pixels one editor or export keeps in total.
pub(super) const IMAGE_BUDGET: usize = MAX_IMAGE_BYTES;
/// Largest picture file that is picked or dropped.
pub(super) const MAX_FILE_BYTES: u64 = 25 * 1024 * 1024;

/// The files image elements refer to, those of visible elements first.
pub(super) fn referenced<'a>(
    files: &[FileEntry],
    elements: impl Iterator<Item = &'a Element>,
) -> Vec<FileEntry> {
    let by_id: HashMap<&str, &FileEntry> = files.iter().rev().map(|f| (f.id.as_str(), f)).collect();
    let mut images: Vec<&Element> = elements.filter(|e| e.kind == ElementKind::Image).collect();
    images.sort_by_key(|e| e.is_deleted);
    let mut seen = HashSet::new();
    images
        .iter()
        .filter_map(|e| e.file_id.as_deref())
        .filter(|id| seen.insert(*id))
        .filter_map(|id| by_id.get(id).map(|f| (*f).clone()))
        .collect()
}

/// Decodes `files` in order into `keep` until one would pass `budget` decoded bytes, or
/// `keep` returns `false`. Nothing is decoded after that.
pub(super) fn decode_within(
    files: &[FileEntry],
    mut budget: usize,
    mut keep: impl FnMut(String, Arc<ImageData>) -> bool,
) {
    for file in files {
        let Some(data) = file.decode() else {
            continue;
        };
        let Some(left) = budget.checked_sub(data.rgba().len()) else {
            break;
        };
        budget = left;
        if !keep(file.id.clone(), data) {
            break;
        }
    }
}

/// Reads a picked or dropped picture. Only regular files are opened (a FIFO would block
/// forever) and at most [`MAX_FILE_BYTES`] are accepted.
pub(super) fn read_image_file(path: &Path) -> Result<Vec<u8>, &'static str> {
    const UNREADABLE: &str = "cannot be read";
    if !std::fs::metadata(path).map_err(|_| UNREADABLE)?.is_file() {
        return Err("is not a regular file");
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .map_err(|_| UNREADABLE)?
        .take(MAX_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| UNREADABLE)?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err("is larger than 25 MB");
    }
    Ok(bytes)
}

/// Something a worker finished.
pub(super) enum Loaded {
    /// A picture of the scene.
    Scene(String, Arc<ImageData>),
    /// A picked or dropped picture, to be inserted at `at`.
    Picked {
        bytes: Vec<u8>,
        data: Arc<ImageData>,
        at: Point,
    },
    /// Why a picked or dropped file was not inserted.
    Failed(String),
}

/// Results waiting for the UI thread. Each running worker holds one more reference.
pub(super) type Inbox = Arc<Mutex<Vec<Loaded>>>;

fn push(inbox: &Inbox, item: Loaded) {
    inbox
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(item);
}

/// Takes what has arrived.
pub(super) fn take(inbox: &Inbox) -> Vec<Loaded> {
    std::mem::take(&mut *inbox.lock().unwrap_or_else(PoisonError::into_inner))
}

/// Whether results are waiting.
pub(super) fn ready(inbox: &Inbox) -> bool {
    !inbox
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .is_empty()
}

/// Runs `job` off the UI thread (inline on the web, which has no threads).
fn spawn(job: impl FnOnce() + Send + 'static) {
    #[cfg(target_arch = "wasm32")]
    job();
    // A thread that cannot start drops the job: its pictures stay placeholders.
    #[cfg(not(target_arch = "wasm32"))]
    let _ = std::thread::Builder::new()
        .name("diagram-images".into())
        .spawn(job);
}

/// Decodes scene pictures into `inbox`.
pub(super) fn load_scene(inbox: &Inbox, files: Vec<FileEntry>, budget: usize) {
    if files.is_empty() {
        return;
    }
    let inbox = inbox.clone();
    spawn(move || {
        decode_within(&files, budget, |id, data| {
            push(&inbox, Loaded::Scene(id, data));
            // Stop once the editor has moved on to another scene.
            Arc::strong_count(&inbox) > 1
        });
    });
}

/// Reads and decodes picked or dropped files into `inbox`.
pub(super) fn load_files(inbox: &Inbox, paths: Vec<PathBuf>, at: Point) {
    if paths.is_empty() {
        return;
    }
    let inbox = inbox.clone();
    spawn(move || {
        for path in paths {
            let loaded = read_image_file(&path).and_then(|bytes| {
                let data = crate::image::decode(&bytes).map_err(|_| "is not a supported image")?;
                Ok(Loaded::Picked {
                    bytes,
                    data: Arc::new(data),
                    at,
                })
            });
            push(
                &inbox,
                loaded.unwrap_or_else(|why| {
                    let name = path.file_name().unwrap_or_default().to_string_lossy();
                    Loaded::Failed(format!("{} {why}", crate::untrusted::display_text(&name)))
                }),
            );
        }
    });
}

/// [`load_files`] for files without a path, as a browser drops them.
pub(super) fn load_picked(inbox: &Inbox, files: Vec<PickedFile>, at: Point) {
    for file in files {
        let inbox = inbox.clone();
        let name = file.name().to_owned();
        let done = move |bytes: Result<Vec<u8>, &str>| {
            let loaded = bytes.and_then(|bytes| {
                let data = crate::image::decode(&bytes).map_err(|_| "is not a supported image")?;
                Ok(Loaded::Picked {
                    bytes,
                    data: Arc::new(data),
                    at,
                })
            });
            push(
                &inbox,
                loaded.unwrap_or_else(|why| {
                    Loaded::Failed(format!("{} {why}", crate::untrusted::display_text(&name)))
                }),
            );
        };
        if file.size() > MAX_FILE_BYTES {
            done(Err("is larger than 25 MB"));
        } else {
            file.read_then(0, usize::MAX, move |bytes| {
                done(bytes.map_err(|_| "could not be read"));
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_regular_files_of_bounded_size_are_read() {
        let dir = std::env::temp_dir().join(format!("rg-diagram-load-{}", std::process::id()));
        assert!(std::fs::create_dir_all(&dir).is_ok());
        let big = dir.join("big.png");
        let made = std::fs::File::create(&big).and_then(|f| f.set_len(MAX_FILE_BYTES + 1));
        assert!(made.is_ok());
        assert_eq!(read_image_file(&big), Err("is larger than 25 MB"));
        assert_eq!(read_image_file(&dir), Err("is not a regular file"));
        #[cfg(unix)]
        {
            let fifo = dir.join("pipe.png");
            let made = std::process::Command::new("mkfifo").arg(&fifo).status();
            assert!(made.is_ok_and(|s| s.success()));
            assert_eq!(read_image_file(&fifo), Err("is not a regular file"));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn decoding_stops_at_the_pixel_budget() {
        let png = crate::png::encode_png(10, 10, &[0; 400]);
        let files: Vec<FileEntry> = ["a", "b", "c"]
            .iter()
            .map(|id| FileEntry::from_bytes(*id, "image/png", &png))
            .collect();
        let mut kept = Vec::new();
        decode_within(&files, 900, |id, _| {
            kept.push(id);
            true
        });
        assert_eq!(kept, ["a", "b"]);
    }
}
