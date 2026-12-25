//! Files a person chose or dropped, read in parts, and results saved in parts. The same calls work
//! on macOS, Windows and Linux and in a browser, where a program sees no paths.
//!
//! | | Desktop | Browser |
//! |---|---|---|
//! | [`FileDialog::choose_files`] | the system's dialog | the browser's, right after a press or key |
//! | [`Event::FileDrop`](crate::Event::FileDrop) | paths | [`DropPayload::Picked`](crate::DropPayload::Picked) |
//! | [`PickedFile::read`] | from the disk | from the disk |
//! | [`SaveFile::in_downloads`] | the Downloads folder | a download |
//! | [`FileDialog::choose_destination`] | the system's dialog | the same in Chrome and Edge, else a download |
//!
//! Only the parts asked for are in memory. A download over 16 MiB collects in the browser's private
//! storage and moves on from there. Where a page has no such storage, as in a sandboxed frame or a
//! private window, the browser holds the parts instead.
//!
//! Every call returns a [`Reply`] at once. It is a future for
//! [`Task::perform`](crate::runtime::Task::perform), and a widget without a runtime asks it with
//! [`Reply::take`] when an [`Event::Wake`](crate::Event::Wake) arrives.
//!
//! ```no_run
//! use rusty_gui::files::{FileError, SaveFile};
//! use rusty_gui::FileDialog;
//!
//! async fn copy() -> Result<(), FileError> {
//!     for file in FileDialog::new().choose_files().await? {
//!         let to = SaveFile::in_downloads(file.name(), Some(file.size())).await?;
//!         let mut at = 0;
//!         while at < file.size() {
//!             let part = file.read(at, 1 << 20).await?;
//!             let len = part.len() as u64;
//!             to.write(at, part).await?;
//!             at += len;
//!         }
//!         to.finish().await?;
//!     }
//!     Ok(())
//! }
//! ```
//! [`Transfer`] does the same with several parts at once, progress, cancel and another try after a
//! lost connection.
mod disk;
mod transfer;

pub use transfer::{PartError, Progress, Transfer, TransferOptions};

use crate::ipc::{JsonValue, parse_json};
use crate::platform::dialogs::{DialogKind, FileDialog};
use crate::platform::portable::calls::{self, Ask};
use crate::untrusted::safe_file_name;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll, Waker};
use std::time::Duration;

/// The most a browser hands over at once. Longer reads and writes take several turns.
const PART: usize = 1 << 20;

/// Why a file could not be read or saved. The texts are meant for the person.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum FileError {
    /// The person or the program stopped it.
    Stopped,
    /// What the system, the browser or the other side said.
    Failed(String),
}
impl std::fmt::Display for FileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Stopped => f.write_str("Stopped"),
            Self::Failed(why) => f.write_str(why),
        }
    }
}
impl std::error::Error for FileError {}
impl From<std::io::Error> for FileError {
    fn from(e: std::io::Error) -> Self {
        Self::Failed(e.to_string())
    }
}

struct Slot<T> {
    value: Option<Result<T, FileError>>,
    waker: Option<Waker>,
}
type Shared<T> = Arc<Mutex<Slot<T>>>;
fn lock<T>(slot: &Mutex<T>) -> MutexGuard<'_, T> {
    slot.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Something that comes later. Await it, or ask [`Self::take`] now and then.
#[must_use = "nothing tells whether it worked"]
pub struct Reply<T>(Shared<T>);
impl<T> std::fmt::Debug for Reply<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Reply")
            .field("ready", &self.is_ready())
            .finish()
    }
}
impl<T> Reply<T> {
    /// One that is here already.
    pub fn ready(value: Result<T, FileError>) -> Self {
        Self(Arc::new(Mutex::new(Slot {
            value: Some(value),
            waker: None,
        })))
    }
    /// Whether [`Self::take`] has something.
    #[must_use]
    pub fn is_ready(&self) -> bool {
        lock(&self.0).value.is_some()
    }
    /// What came, once.
    pub fn take(&mut self) -> Option<Result<T, FileError>> {
        lock(&self.0).value.take()
    }
}
impl<T> Future for Reply<T> {
    type Output = Result<T, FileError>;
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let mut slot = lock(&self.0);
        match slot.value.take() {
            Some(value) => Poll::Ready(value),
            None => {
                slot.waker = Some(cx.waker().clone());
                Poll::Pending
            }
        }
    }
}

/// The other end of a [`Reply`]. Dropped without an answer, it says [`FileError::Stopped`].
#[derive(Debug)]
pub struct Answer<T>(Option<Shared<T>>);
impl<T> std::fmt::Debug for Slot<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Slot")
    }
}
impl<T> Answer<T> {
    /// Hands the value over and wakes whoever waits for it.
    pub fn send(mut self, value: Result<T, FileError>) {
        self.put(value);
    }
    fn put(&mut self, value: Result<T, FileError>) {
        let Some(slot) = self.0.take() else { return };
        let waker = {
            let mut slot = lock(&slot);
            slot.value = Some(value);
            slot.waker.take()
        };
        match waker {
            Some(waker) => waker.wake(),
            // A widget looks for it when its window wakes.
            None if !calls::hosted() => crate::platform::wake::wake_native_windows(),
            None => {}
        }
    }
}
impl<T> Drop for Answer<T> {
    fn drop(&mut self) {
        self.put(Err(FileError::Stopped));
    }
}

/// Both ends of something that comes later.
pub fn reply<T>() -> (Answer<T>, Reply<T>) {
    let slot = Arc::new(Mutex::new(Slot {
        value: None,
        waker: None,
    }));
    (Answer(Some(slot.clone())), Reply(slot))
}

/// Answers after `time`.
pub fn pause(time: Duration) -> Reply<()> {
    let (answer, reply) = reply();
    if calls::hosted() {
        let ms = time.as_secs_f64() * 1000.;
        calls::ask(Ask::Pause, 0, ms, 0., &[], move |_| answer.send(Ok(())));
    } else {
        disk::later(time, move || answer.send(Ok(())));
    }
    reply
}

#[derive(Debug)]
enum Origin {
    Path(PathBuf),
    /// Our own copy, which goes with the last use of it.
    Kept(PathBuf),
    Bytes(Arc<[u8]>),
    /// The page or app around this surface has it.
    Host(u32),
    /// The same, at a place this program can read.
    HostAt(u32, PathBuf),
}
#[derive(Debug)]
struct Inner {
    name: String,
    size: u64,
    kind: String,
    origin: Origin,
}
impl Drop for Inner {
    fn drop(&mut self) {
        match &self.origin {
            Origin::Kept(path) => drop(std::fs::remove_file(path)),
            Origin::Host(id) | Origin::HostAt(id, _) => calls::tell(Ask::Forget, *id),
            _ => {}
        }
    }
}

/// A file somebody chose or dropped. Clones share it. Its name and type come from outside: show the
/// name with [`display_text`](crate::untrusted::display_text), and believe the content, not the type.
#[derive(Debug, Clone)]
pub struct PickedFile(Arc<Inner>);
impl PartialEq for PickedFile {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}
impl Eq for PickedFile {}
impl PickedFile {
    fn new(name: String, size: u64, kind: String, origin: Origin) -> Self {
        Self(Arc::new(Inner {
            name,
            size,
            kind,
            origin,
        }))
    }
    /// The file at `path`.
    ///
    /// # Errors
    /// When there is no file there.
    pub fn from_path(path: impl Into<PathBuf>) -> Result<Self, FileError> {
        let path = path.into();
        let about = std::fs::metadata(&path)?;
        if !about.is_file() {
            return Err(FileError::Failed("This is not a file".into()));
        }
        let name = path.file_name().unwrap_or(path.as_os_str());
        let name = name.to_string_lossy().into_owned();
        Ok(Self::new(
            name,
            about.len(),
            String::new(),
            Origin::Path(path),
        ))
    }
    /// A file that exists only here.
    #[must_use]
    pub fn from_bytes(name: impl Into<String>, bytes: impl Into<Arc<[u8]>>) -> Self {
        let bytes = bytes.into();
        Self::new(
            name.into(),
            bytes.len() as u64,
            String::new(),
            Origin::Bytes(bytes),
        )
    }
    /// A file the page around a browser surface has. `id` is the number `fileStore().add(blob)` of
    /// `web/files.mjs` gave it. The page forgets it with the last clone of this.
    #[must_use]
    pub fn from_host(
        id: u32,
        name: impl Into<String>,
        size: u64,
        media_type: impl Into<String>,
    ) -> Self {
        Self::new(name.into(), size, media_type.into(), Origin::Host(id))
    }
    pub(crate) fn from_row(row: &JsonValue) -> Option<Self> {
        let text = |key| row.get(key).and_then(JsonValue::as_str).unwrap_or_default();
        let number = |key| row.get(key).and_then(JsonValue::as_f64);
        let id = number("file").filter(|v| (1. ..4e9).contains(v))?;
        let size = number("size").filter(|v| *v >= 0.)?;
        let id = id as u32;
        let origin = match text("path") {
            // A page has no files of this computer.
            _ if cfg!(target_arch = "wasm32") => Origin::Host(id),
            "" => Origin::Host(id),
            path => Origin::HostAt(id, path.into()),
        };
        let (name, kind) = (text("name").to_owned(), text("type").to_owned());
        Some(Self::new(name, size as u64, kind, origin))
    }
    /// Its name, without a folder.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.0.name
    }
    /// Bytes.
    #[must_use]
    pub fn size(&self) -> u64 {
        self.0.size
    }
    /// What a browser takes it for, such as `image/png`. Often empty.
    #[must_use]
    pub fn media_type(&self) -> &str {
        &self.0.kind
    }
    /// Where it is on this computer. A browser does not say.
    #[must_use]
    pub fn path(&self) -> Option<&Path> {
        match &self.0.origin {
            Origin::Path(path) | Origin::Kept(path) | Origin::HostAt(_, path) => Some(path),
            _ => None,
        }
    }
    /// Whether the player of this system, or of this browser, can open it as it is.
    pub(crate) fn is_where_players_read(&self) -> bool {
        match self.0.origin {
            Origin::Path(_) | Origin::Kept(_) | Origin::HostAt(..) => true,
            Origin::Host(_) => calls::plays(),
            Origin::Bytes(_) => false,
        }
    }
    pub(crate) fn host_id(&self) -> Option<u32> {
        match self.0.origin {
            Origin::Host(id) | Origin::HostAt(id, _) => Some(id),
            _ => None,
        }
    }
    /// The bytes from `offset`, at most `len`. Fewer at the end of the file, none behind it.
    pub fn read(&self, offset: u64, len: usize) -> Reply<Vec<u8>> {
        let (answer, reply) = reply();
        self.read_then(offset, len, move |bytes| answer.send(bytes));
        reply
    }
    /// [`Self::read`] that hands the bytes over, at once when they are here.
    pub(crate) fn read_then(
        &self,
        offset: u64,
        len: usize,
        done: impl FnOnce(Result<Vec<u8>, FileError>) + Send + 'static,
    ) {
        let len = (self.0.size.saturating_sub(offset)).min(len as u64) as usize;
        if len == 0 {
            return done(Ok(Vec::new()));
        }
        let file = self.clone();
        match &self.0.origin {
            Origin::Bytes(bytes) => {
                done(Ok(bytes[offset as usize..offset as usize + len].to_vec()))
            }
            Origin::Host(id) => {
                let done = move |bytes| {
                    // The host keeps the file until here.
                    drop(file);
                    done(bytes);
                };
                read_on(*id, offset, len, Vec::new(), Box::new(done));
            }
            Origin::Path(_) | Origin::Kept(_) | Origin::HostAt(..) => disk::work(move || {
                let read = file.path().map(|path| disk::read(path, offset, len));
                drop(file);
                done(read.unwrap_or(Err(FileError::Stopped)));
            }),
        }
    }
    /// All of it. For a file of a size the program can hold.
    pub fn read_all(&self) -> Reply<Vec<u8>> {
        self.read(0, usize::MAX)
    }
}

type ReadDone = Box<dyn FnOnce(Result<Vec<u8>, FileError>) + Send>;

/// Asks the host for the next part until all of them are here.
fn read_on(id: u32, offset: u64, len: usize, mut have: Vec<u8>, done: ReadDone) {
    let part = (len - have.len()).min(PART);
    let at = offset + have.len() as u64;
    calls::ask(Ask::Read, id, at as f64, part as f64, &[], move |bytes| {
        match bytes {
            Err(why) => done(Err(FileError::Failed(why))),
            // The file became shorter meanwhile.
            Ok(bytes) if bytes.len() != part => done(Err(FileError::Failed(
                "The file changed. Choose it again.".into(),
            ))),
            Ok(bytes) => {
                have.extend(bytes);
                if have.len() == len {
                    done(Ok(have));
                } else {
                    read_on(id, offset, len, have, done);
                }
            }
        }
    });
}

#[derive(Debug)]
enum Place {
    Disk(Mutex<disk::Part>),
    Host(u32),
}
#[derive(Debug)]
struct Opened {
    name: String,
    place: Place,
    over: std::sync::atomic::AtomicBool,
}
impl Opened {
    /// Whether it was open until now.
    fn end(&self) -> bool {
        !self.over.swap(true, std::sync::atomic::Ordering::AcqRel)
    }
}
impl Drop for Opened {
    fn drop(&mut self) {
        if let (true, Place::Host(id)) = (self.end(), &self.place) {
            calls::tell(Ask::Discard, *id);
        }
    }
}

/// A file being written. It shows up at its place only when it is complete. Dropping the last clone
/// of it before [`Self::finish`] leaves nothing behind.
#[derive(Debug, Clone)]
pub struct SaveFile(Arc<Opened>);
impl SaveFile {
    fn new(name: String, place: Place) -> Self {
        Self(Arc::new(Opened {
            name,
            place,
            over: false.into(),
        }))
    }
    /// A new file called `name` where downloads go. One of that name stays, and the new one gets a
    /// number. `size` lets a browser choose where to collect a large one.
    pub fn in_downloads(name: &str, size: Option<u64>) -> Reply<Self> {
        let name = safe_file_name(name);
        let (answer, reply) = reply();
        if calls::hosted() {
            ask_place(&name.clone(), size, false, move |place| {
                answer.send(place.and_then(|place| match place {
                    Some(place) => Ok(Self::new(name, place)),
                    None => Err(FileError::Stopped),
                }));
            });
        } else {
            disk::work(move || {
                let part = disk::downloads().and_then(|folder| disk::Part::beside(&folder));
                answer.send(part.map(|part| Self::new(name, Place::Disk(Mutex::new(part)))));
            });
        }
        reply
    }
    /// One for this program alone, to be [kept](Self::keep).
    pub(crate) fn temporary(name: &str, size: u64) -> Reply<Self> {
        if calls::hosted() {
            return Self::in_downloads(name, Some(size));
        }
        let name = safe_file_name(name);
        let (answer, reply) = reply();
        disk::work(move || {
            let end = Path::new(&name).extension().and_then(|e| e.to_str());
            let part = disk::Part::temporary(end.unwrap_or("part"));
            answer.send(part.map(|part| Self::new(name, Place::Disk(Mutex::new(part)))));
        });
        reply
    }
    /// Its name. A person may have given it another one in a browser, which does not say.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.0.name
    }
    /// Puts `bytes` at `offset`. Parts may come in any order.
    pub fn write(&self, offset: u64, bytes: Vec<u8>) -> Reply<()> {
        let (answer, reply) = reply();
        match self.0.place {
            Place::Host(id) => {
                let to = self.clone();
                let done = move |wrote| {
                    // The host keeps the destination until here.
                    drop(to);
                    answer.send(wrote);
                };
                write_on(id, offset, bytes, 0, Box::new(done));
            }
            Place::Disk(_) => {
                let to = self.clone();
                disk::work(move || {
                    let wrote = match &to.0.place {
                        Place::Disk(part) => lock(part).write(offset, &bytes),
                        Place::Host(_) => return,
                    };
                    // Before the answer: whoever gives up after it is then the last to hold this,
                    // and nothing stays in the folder.
                    drop(to);
                    answer.send(wrote);
                });
            }
        }
        reply
    }
    /// Puts the file at its place. Says where, unless a browser did it.
    pub fn finish(self) -> Reply<Option<PathBuf>> {
        let (answer, reply) = reply();
        match self.0.place {
            Place::Host(id) => {
                self.0.end();
                calls::ask(Ask::Finish, id, 0., 0., &[], move |done| {
                    answer.send(done.map(|_| None).map_err(FileError::Failed));
                });
            }
            Place::Disk(_) => disk::work(move || {
                self.0.end();
                if let Place::Disk(part) = &self.0.place {
                    answer.send(lock(part).finish(&self.0.name).map(Some));
                }
            }),
        }
        reply
    }
    /// Keeps the file for this program, to read it or to play it, instead of handing it to the
    /// person. It goes with the last clone of the answer. `media_type` tells a browser what it is.
    pub fn keep(self, media_type: &str) -> Reply<PickedFile> {
        let (answer, reply) = reply();
        let kind = media_type.to_owned();
        match self.0.place {
            Place::Host(id) => {
                self.0.end();
                let data = kind.clone();
                calls::ask(Ask::Finish, id, 0., 1., data.as_bytes(), move |done| {
                    let file = done.map_err(FileError::Failed).and_then(|row| {
                        let lost = "The page did not keep the file";
                        let kept = picked(&row, None).pop();
                        kept.ok_or_else(|| FileError::Failed(lost.into()))
                    });
                    answer.send(file);
                });
            }
            Place::Disk(_) => disk::work(move || {
                self.0.end();
                if let Place::Disk(part) = &self.0.place {
                    answer.send(lock(part).keep().map(|(path, size)| {
                        PickedFile::new(self.0.name.clone(), size, kind, Origin::Kept(path))
                    }));
                }
            }),
        }
        reply
    }
}

type WriteDone = Box<dyn FnOnce(Result<(), FileError>)>;

/// Hands the host the next part until all of them are there.
fn write_on(id: u32, offset: u64, bytes: Vec<u8>, from: usize, done: WriteDone) {
    let end = bytes.len().min(from + PART);
    let part = bytes[from..end].to_vec();
    let at = (offset + from as u64) as f64;
    calls::ask(Ask::Write, id, at, 0., &part, move |wrote| match wrote {
        Err(why) => done(Err(FileError::Failed(why))),
        Ok(_) if end == bytes.len() => done(Ok(())),
        Ok(_) => write_on(id, offset, bytes, end, done),
    });
}

/// Asks the host for a destination. `None` when the person chose none.
fn ask_place(
    name: &str,
    size: Option<u64>,
    choose: bool,
    done: impl FnOnce(Result<Option<Place>, FileError>) + 'static,
) {
    let size = size.map_or(-1., |n| n as f64);
    let choose = f64::from(u8::from(choose));
    calls::ask(Ask::Save, 0, size, choose, name.as_bytes(), move |answer| {
        done(answer.map_err(FileError::Failed).map(|id| {
            let id = String::from_utf8_lossy(&id).parse().ok()?;
            Some(Place::Host(id))
        }));
    });
}

/// Files instead of paths, also in a browser.
impl FileDialog {
    /// Lets the person choose files, none when they cancelled. A browser shows its dialog only right
    /// after a press or a key, so call it while the event is handled.
    pub fn choose_files(&self) -> Reply<Vec<PickedFile>> {
        self.choose(true)
    }
    /// Lets the person choose one file.
    pub fn choose_file(&self) -> Reply<Option<PickedFile>> {
        let (answer, reply) = reply();
        self.choose_then(false, move |files| {
            answer.send(files.map(|mut files| files.pop()));
        });
        reply
    }
    fn choose(&self, many: bool) -> Reply<Vec<PickedFile>> {
        let (answer, reply) = reply();
        self.choose_then(many, move |files| answer.send(files));
        reply
    }
    fn choose_then(
        &self,
        many: bool,
        done: impl FnOnce(Result<Vec<PickedFile>, FileError>) + Send + 'static,
    ) {
        if calls::hosted() {
            let kinds = self.filters.iter().flat_map(|f| &f.extensions);
            let kinds: Vec<String> = kinds.map(|e| format!(".{e}")).collect();
            let many = f64::from(u8::from(many));
            let kinds = kinds.join(",");
            calls::ask(Ask::Choose, 0, many, 0., kinds.as_bytes(), move |rows| {
                done(
                    rows.map(|rows| picked(&rows, None))
                        .map_err(FileError::Failed),
                );
            });
            return;
        }
        let kind = if many {
            DialogKind::OpenFiles
        } else {
            DialogKind::OpenFile
        };
        self.start_with(kind, move |paths| {
            done(paths.map_err(FileError::Failed).and_then(|paths| {
                let paths = paths.unwrap_or_default();
                paths.into_iter().map(PickedFile::from_path).collect()
            }));
        });
    }
    /// Lets the person say where to save, none when they cancelled. Proposes
    /// [`FileDialog::default_name`]. Firefox and Safari have no such dialog for a page, and the file
    /// becomes a download there.
    pub fn choose_destination(&self, size: Option<u64>) -> Reply<Option<SaveFile>> {
        let (answer, reply) = reply();
        if calls::hosted() {
            let name = self
                .safe_default_name()
                .unwrap_or_else(|| "download".into());
            ask_place(&name.clone(), size, true, move |place| {
                answer.send(place.map(|place| Some(SaveFile::new(name, place?))));
            });
        } else {
            self.start_with(DialogKind::SaveFile, move |paths| {
                let path = paths.map(|paths| paths.and_then(|mut paths| paths.pop()));
                answer.send(path.map_err(FileError::Failed).and_then(|path| {
                    let Some(path) = path else { return Ok(None) };
                    let name = path.file_name().unwrap_or_default();
                    let name = name.to_string_lossy().into_owned();
                    let part = disk::Part::at(path)?;
                    Ok(Some(SaveFile::new(name, Place::Disk(Mutex::new(part)))))
                }));
            });
        }
        reply
    }
}

/// The files of a list the host wrote, below `key` when there is one.
pub(crate) fn picked(rows: &[u8], key: Option<&str>) -> Vec<PickedFile> {
    let Ok(all) = parse_json(&String::from_utf8_lossy(rows)) else {
        return Vec::new();
    };
    let list = match key {
        Some(key) => all.get(key),
        None => Some(&all),
    };
    let list = list.and_then(JsonValue::as_array).unwrap_or_default();
    list.iter().filter_map(PickedFile::from_row).collect()
}

impl crate::DropPayload {
    /// The files of a drop, from any system. Folders and files that cannot be read are left out.
    #[must_use]
    pub fn into_files(self) -> Vec<PickedFile> {
        match self {
            Self::Picked(files) => files,
            Self::Files(paths) => paths
                .into_iter()
                .filter_map(|path| PickedFile::from_path(path).ok())
                .collect(),
            Self::Png(bytes) => vec![PickedFile::from_bytes("image.png", bytes)],
            Self::Text(_) => Vec::new(),
        }
    }
}

/// Lets `make` write a file of this program, on a thread of its own. `None` when it made none.
#[cfg(any(target_os = "macos", target_os = "ios"))]
pub(crate) fn in_temporary_file(
    end: &'static str,
    make: impl FnOnce(&mut std::fs::File) -> Result<bool, FileError> + Send + 'static,
) -> Reply<Option<PickedFile>> {
    let (answer, reply) = reply();
    disk::work(move || {
        let made = disk::Part::temporary(end).and_then(|mut part| {
            if !make(part.file()?)? {
                return Ok(None);
            }
            let (path, size) = part.keep()?;
            let file = PickedFile::new(String::new(), size, String::new(), Origin::Kept(path));
            Ok(Some(file))
        });
        answer.send(made);
    });
    reply
}
