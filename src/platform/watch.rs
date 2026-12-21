//! Recursive, debounced file watching without polling.
//!
//! A [`Watcher`] watches one directory tree with the operating system's change
//! notification: `FSEvents` on macOS, `inotify` on Linux and `ReadDirectoryChangesW` on
//! Windows. Its thread sleeps in the kernel until something changes (or a pending batch is
//! due); an idle tree costs nothing.
//!
//! Changes are **debounced**: paths that change within `debounce` of each other arrive as
//! one [`WatchEvent`] on the [`EventSink`], with every path listed once. A tree that never
//! stops changing still reports at least every ten debounce periods (Linux, Windows) or
//! as the system coalesces it (macOS).
//!
//! Directories created after the watcher started are watched too. Paths are reported as
//! the operating system names them: on macOS that is the resolved path (`/private/var/..`
//! rather than `/var/..`), so canonicalize the root when comparing.
//!
//! When changes may have been lost (a queue overflow, a directory the system had no room to
//! watch, or a watcher that had to stop) the event has [`rescan`](WatchEvent::rescan) set:
//! the caller must re-read the tree instead of trusting `paths`.
//!
//! Deliver to a window with [`window_sink`](super::events::window_sink) (decode with
//! [`ServiceEvent::from_event`]) or to a channel with
//! [`channel_sink`](super::events::channel_sink). The sink runs on the watcher's thread.

use super::events::{EventSink, ServiceEvent, json_parse, json_string};
use crate::ipc::json::JsonValue;
use std::io;
use std::path::PathBuf;
use std::time::Duration;

/// A debounced batch of changes under a watched root.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WatchEvent {
    /// The directory the watcher was created for.
    pub root: PathBuf,
    /// Paths that were created, modified, removed or renamed, each once, sorted.
    pub paths: Vec<PathBuf>,
    /// The system lost changes: re-read the tree.
    pub rescan: bool,
}

impl ServiceEvent for WatchEvent {
    const TAG: u64 = 0x5247_0004;

    fn encode(&self) -> String {
        let path = |p: &PathBuf| JsonValue::String(p.to_string_lossy().into_owned());
        json_string(&JsonValue::Object(vec![
            ("root".into(), path(&self.root)),
            (
                "paths".into(),
                JsonValue::Array(self.paths.iter().map(path).collect()),
            ),
            ("rescan".into(), JsonValue::Bool(self.rescan)),
        ]))
    }

    fn decode(data: &str) -> Option<Self> {
        let v = json_parse(data)?;
        Some(Self {
            root: PathBuf::from(v.get("root")?.as_str()?),
            paths: v
                .get("paths")?
                .as_array()?
                .iter()
                .map(|p| p.as_str().map(PathBuf::from))
                .collect::<Option<_>>()?,
            rescan: v.get("rescan")?.as_bool()?,
        })
    }
}

/// Watches a directory tree until dropped.
pub struct Watcher {
    _inner: sys::Inner,
}

impl Watcher {
    /// Starts watching `root` and everything below it.
    ///
    /// # Errors
    /// `NotFound` / `NotADirectory`-style errors for a bad root, `Unsupported` on a
    /// platform without a backend, otherwise the OS error setting up the notification.
    pub fn new(
        root: impl Into<PathBuf>,
        debounce: Duration,
        sink: EventSink<WatchEvent>,
    ) -> io::Result<Self> {
        let root = root.into();
        if !root.is_dir() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "the watch root is not a directory",
            ));
        }
        Ok(Self {
            _inner: sys::Inner::start(root, debounce.max(Duration::from_millis(1)), sink)?,
        })
    }
}

impl std::fmt::Debug for Watcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Watcher").finish_non_exhaustive()
    }
}

/// Batches changes: due after `debounce` of quiet or `10 × debounce` since the first.
#[cfg(any(target_os = "linux", windows))]
struct Pending {
    paths: std::collections::BTreeSet<PathBuf>,
    rescan: bool,
    first: Option<std::time::Instant>,
    last: Option<std::time::Instant>,
}

#[cfg(any(target_os = "linux", windows))]
impl Pending {
    fn new() -> Self {
        Self {
            paths: std::collections::BTreeSet::new(),
            rescan: false,
            first: None,
            last: None,
        }
    }
    fn note(&mut self) {
        let now = std::time::Instant::now();
        self.first.get_or_insert(now);
        self.last = Some(now);
    }
    fn add(&mut self, path: PathBuf) {
        self.paths.insert(path);
        self.note();
    }
    fn overflow(&mut self) {
        self.rescan = true;
        self.note();
    }
    /// How long to sleep before the batch is due; `None` sleeps until something happens.
    fn timeout(&self, debounce: Duration) -> Option<Duration> {
        let (first, last) = (self.first?, self.last?);
        let due = (last + debounce).min(first + debounce * 10);
        Some(due.saturating_duration_since(std::time::Instant::now()))
    }
    fn take_if_due(
        &mut self,
        debounce: Duration,
        root: &std::path::Path,
        sink: &EventSink<WatchEvent>,
    ) {
        if self.timeout(debounce) != Some(Duration::ZERO) {
            return;
        }
        let event = WatchEvent {
            root: root.to_path_buf(),
            paths: std::mem::take(&mut self.paths).into_iter().collect(),
            rescan: std::mem::take(&mut self.rescan),
        };
        self.first = None;
        self.last = None;
        sink(event);
    }
}

#[cfg(target_os = "linux")]
use linux as sys;
#[cfg(target_os = "macos")]
use macos as sys;
#[cfg(windows)]
use windows_impl as sys;

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
mod sys {
    use super::*;
    pub struct Inner;
    impl Inner {
        pub fn start(_: PathBuf, _: Duration, _: EventSink<WatchEvent>) -> io::Result<Self> {
            Err(io::ErrorKind::Unsupported.into())
        }
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use std::collections::HashMap;
    use std::ffi::{CString, c_int};
    use std::fs::File;
    use std::io::{Read, Write};
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;
    use std::thread::JoinHandle;

    unsafe extern "C" {
        fn inotify_init1(flags: c_int) -> c_int;
        fn inotify_add_watch(fd: c_int, path: *const std::ffi::c_char, mask: u32) -> c_int;
        fn pipe2(fds: *mut c_int, flags: c_int) -> c_int;
        fn poll(fds: *mut std::ffi::c_void, n: std::ffi::c_ulong, timeout: c_int) -> c_int;
    }
    #[repr(C)]
    struct PollFd {
        fd: c_int,
        events: i16,
        revents: i16,
    }

    const IN_CLOEXEC: c_int = 0o2_000_000;
    const IN_NONBLOCK: c_int = 0o4000;
    const O_CLOEXEC: c_int = 0o2_000_000;
    const POLLIN: i16 = 1;
    const WATCH_MASK: u32 = 0x2 // modify
        | 0x4 // attrib
        | 0x8 // close_write
        | 0x40 // moved_from
        | 0x80 // moved_to
        | 0x100 // create
        | 0x200 // delete
        | 0x400 // delete_self
        | 0x800 // move_self
        | 0x0100_0000 // only a directory
        | 0x0200_0000; // do not follow symlinks
    const IN_ISDIR: u32 = 0x4000_0000;
    const IN_Q_OVERFLOW: u32 = 0x4000;
    const IN_IGNORED: u32 = 0x8000;
    const IN_CREATE_OR_MOVED_TO: u32 = 0x100 | 0x80;
    const HEADER: usize = 16;

    const ENOMEM: i32 = 12;
    const ENOSPC: i32 = 28;

    /// A watch refused for lack of room leaves changes unseen, so ask for a rescan. Other
    /// failures mean the directory vanished or cannot be read.
    fn watch_failed(pending: &mut Pending, error: &io::Error) {
        if matches!(error.raw_os_error(), Some(ENOSPC | ENOMEM)) {
            pending.overflow();
        }
    }

    pub struct Inner {
        stop: File,
        thread: Option<JoinHandle<()>>,
    }

    struct State {
        inotify: File,
        dirs: HashMap<i32, PathBuf>,
        pending: Pending,
    }

    impl State {
        /// Watches `dir` and every directory below it; returns the entries found below
        /// (so changes that happened before the watch existed are not lost).
        fn add_tree(&mut self, dir: &Path, found: &mut Vec<PathBuf>) {
            let Ok(c) = CString::new(dir.as_os_str().as_bytes()) else {
                return;
            };
            // SAFETY: valid descriptor and NUL-terminated path.
            let wd = unsafe { inotify_add_watch(self.inotify.as_raw_fd(), c.as_ptr(), WATCH_MASK) };
            if wd < 0 {
                watch_failed(&mut self.pending, &io::Error::last_os_error());
                return;
            }
            self.dirs.insert(wd, dir.to_path_buf());
            let Ok(entries) = std::fs::read_dir(dir) else {
                return;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if entry.file_type().is_ok_and(|t| t.is_dir()) {
                    found.push(path.clone());
                    self.add_tree(&path, found);
                } else {
                    found.push(path);
                }
            }
        }

        fn handle(&mut self, buf: &[u8]) {
            let mut at = 0;
            while at + HEADER <= buf.len() {
                let word = |i: usize| {
                    u32::from_ne_bytes(buf[at + i..at + i + 4].try_into().unwrap_or([0; 4]))
                };
                let (wd, mask, len) = (word(0) as i32, word(4), word(12) as usize);
                let name = &buf[at + HEADER..(at + HEADER + len).min(buf.len())];
                at += HEADER + len;
                if mask & IN_Q_OVERFLOW != 0 {
                    self.pending.overflow();
                    continue;
                }
                if mask & IN_IGNORED != 0 {
                    self.dirs.remove(&wd);
                    continue;
                }
                let Some(dir) = self.dirs.get(&wd).cloned() else {
                    continue;
                };
                let end = name.iter().position(|&b| b == 0).unwrap_or(name.len());
                let path = if end == 0 {
                    dir
                } else {
                    dir.join(std::ffi::OsStr::from_bytes(&name[..end]))
                };
                if mask & IN_ISDIR != 0 && mask & IN_CREATE_OR_MOVED_TO != 0 {
                    let mut found = Vec::new();
                    self.add_tree(&path, &mut found);
                    for p in found {
                        self.pending.add(p);
                    }
                }
                self.pending.add(path);
            }
        }
    }

    impl Inner {
        pub fn start(
            root: PathBuf,
            debounce: Duration,
            sink: EventSink<WatchEvent>,
        ) -> io::Result<Self> {
            // SAFETY: plain syscall; the descriptor is owned by the File below.
            let fd = unsafe { inotify_init1(IN_CLOEXEC | IN_NONBLOCK) };
            if fd < 0 {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: a successful inotify_init1 returned a fresh descriptor.
            let inotify = File::from(unsafe { OwnedFd::from_raw_fd(fd) });
            let mut ends = [0 as c_int; 2];
            // SAFETY: two-element out array.
            if unsafe { pipe2(ends.as_mut_ptr(), O_CLOEXEC) } < 0 {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: pipe2 returned two fresh descriptors.
            let (stop_read, stop) = unsafe {
                (
                    File::from(OwnedFd::from_raw_fd(ends[0])),
                    File::from(OwnedFd::from_raw_fd(ends[1])),
                )
            };
            let mut state = State {
                inotify,
                dirs: HashMap::new(),
                pending: Pending::new(),
            };
            let mut ignored = Vec::new();
            state.add_tree(&root, &mut ignored);
            if state.dirs.is_empty() {
                return Err(io::Error::other("could not watch the directory"));
            }
            let thread = std::thread::Builder::new()
                .name("file-watch".into())
                .spawn(move || run(state, stop_read, root, debounce, sink))?;
            Ok(Self {
                stop,
                thread: Some(thread),
            })
        }
    }

    fn run(
        mut state: State,
        stop: File,
        root: PathBuf,
        debounce: Duration,
        sink: EventSink<WatchEvent>,
    ) {
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            let timeout = state
                .pending
                .timeout(debounce)
                .map_or(-1, |d| d.as_millis().min(i32::MAX as u128) as c_int + 1);
            let mut fds = [
                PollFd {
                    fd: state.inotify.as_raw_fd(),
                    events: POLLIN,
                    revents: 0,
                },
                PollFd {
                    fd: stop.as_raw_fd(),
                    events: POLLIN,
                    revents: 0,
                },
            ];
            // SAFETY: two valid records.
            let rc = unsafe { poll(fds.as_mut_ptr().cast(), 2, timeout) };
            if rc < 0 && io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
                return;
            }
            if fds[1].revents != 0 {
                return;
            }
            if fds[0].revents != 0 {
                loop {
                    match state.inotify.read(&mut buf) {
                        Ok(0) => break,
                        Ok(n) => state.handle(&buf[..n]),
                        Err(_) => break, // WouldBlock: drained
                    }
                }
            }
            state.pending.take_if_due(debounce, &root, &sink);
        }
    }

    impl Drop for Inner {
        fn drop(&mut self) {
            let _ = self.stop.write_all(&[1]);
            if let Some(t) = self.thread.take() {
                let _ = t.join();
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn reaching_the_watch_limit_asks_for_a_rescan() {
            let mut pending = Pending::new();
            watch_failed(&mut pending, &io::Error::from_raw_os_error(2));
            assert!(!pending.rescan);
            watch_failed(&mut pending, &io::Error::from_raw_os_error(ENOSPC));
            assert!(pending.rescan);
            assert!(pending.timeout(Duration::from_millis(1)).is_some());
        }
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use super::*;
    use std::collections::BTreeSet;
    use std::ffi::{CStr, c_char, c_long, c_void};
    use std::os::unix::ffi::OsStrExt;
    use std::sync::Arc;

    type Ref = *mut c_void;

    #[repr(C)]
    struct StreamContext {
        version: isize,
        info: *mut c_void,
        retain: Option<extern "C" fn(*const c_void) -> *const c_void>,
        release: Option<extern "C" fn(*const c_void)>,
        describe: Option<extern "C" fn(*const c_void) -> Ref>,
    }

    #[link(name = "CoreServices", kind = "framework")]
    unsafe extern "C" {
        fn FSEventStreamCreate(
            allocator: Ref,
            callback: extern "C" fn(Ref, *mut c_void, usize, *mut c_void, *const u32, *const u64),
            context: *const StreamContext,
            paths: Ref,
            since: u64,
            latency: f64,
            flags: u32,
        ) -> Ref;
        fn FSEventStreamSetDispatchQueue(stream: Ref, queue: Ref);
        fn FSEventStreamStart(stream: Ref) -> u8;
        fn FSEventStreamFlushSync(stream: Ref);
        fn FSEventStreamStop(stream: Ref);
        fn FSEventStreamInvalidate(stream: Ref);
        fn FSEventStreamRelease(stream: Ref);
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        static kCFTypeArrayCallBacks: [u8; 0];
        fn CFStringCreateWithBytes(
            alloc: Ref,
            bytes: *const u8,
            len: isize,
            encoding: u32,
            external: u8,
        ) -> Ref;
        fn CFArrayCreate(
            alloc: Ref,
            values: *const Ref,
            count: c_long,
            callbacks: *const u8,
        ) -> Ref;
        fn CFRelease(object: Ref);
    }
    unsafe extern "C" {
        fn dispatch_queue_create(label: *const c_char, attr: Ref) -> Ref;
        fn dispatch_release(object: Ref);
    }

    const SINCE_NOW: u64 = u64::MAX;
    const FILE_EVENTS: u32 = 0x10;
    const UTF8: u32 = 0x0800_0100;
    const MUST_SCAN: u32 = 0x1;
    const USER_DROPPED: u32 = 0x2;
    const KERNEL_DROPPED: u32 = 0x4;

    struct Shared {
        root: PathBuf,
        sink: EventSink<WatchEvent>,
    }

    extern "C" fn retain(info: *const c_void) -> *const c_void {
        // SAFETY: `info` is an `Arc<Shared>` pointer made by `Arc::into_raw`.
        unsafe { Arc::increment_strong_count(info.cast::<Shared>()) };
        info
    }
    extern "C" fn release(info: *const c_void) {
        // SAFETY: balances one `retain` (or the creation reference).
        unsafe { Arc::decrement_strong_count(info.cast::<Shared>()) };
    }

    extern "C" fn callback(
        _stream: Ref,
        info: *mut c_void,
        count: usize,
        paths: *mut c_void,
        flags: *const u32,
        _ids: *const u64,
    ) {
        // SAFETY: the stream keeps the `Arc<Shared>` alive while callbacks can run.
        let shared = unsafe { &*(info as *const Shared) };
        let mut out = BTreeSet::new();
        let mut rescan = false;
        for i in 0..count {
            // SAFETY: FSEvents passes `count` C strings and flag words.
            let (path, flag) = unsafe { (*(paths as *const *const c_char).add(i), *flags.add(i)) };
            rescan |= flag & (MUST_SCAN | USER_DROPPED | KERNEL_DROPPED) != 0;
            // SAFETY: each path is a NUL-terminated string valid for this call.
            let bytes = unsafe { CStr::from_ptr(path) }.to_bytes();
            out.insert(PathBuf::from(std::ffi::OsStr::from_bytes(bytes)));
        }
        (shared.sink)(WatchEvent {
            root: shared.root.clone(),
            paths: out.into_iter().collect(),
            rescan,
        });
    }

    pub struct Inner {
        stream: Ref,
        queue: Ref,
        _shared: Arc<Shared>,
    }
    // SAFETY: the stream and queue are thread-safe CoreFoundation/libdispatch objects that
    // are only used to stop the stream on drop.
    unsafe impl Send for Inner {}

    impl Inner {
        pub fn start(
            root: PathBuf,
            debounce: Duration,
            sink: EventSink<WatchEvent>,
        ) -> io::Result<Self> {
            let shared = Arc::new(Shared {
                root: root.to_path_buf(),
                sink,
            });
            let bytes = root.as_os_str().as_bytes();
            // SAFETY: every CF object created here is released below or owned by Inner.
            unsafe {
                let path = CFStringCreateWithBytes(
                    std::ptr::null_mut(),
                    bytes.as_ptr(),
                    bytes.len() as isize,
                    UTF8,
                    0,
                );
                if path.is_null() {
                    return Err(io::Error::other("watch path is not valid UTF-8"));
                }
                let array = CFArrayCreate(
                    std::ptr::null_mut(),
                    &path,
                    1,
                    kCFTypeArrayCallBacks.as_ptr(),
                );
                CFRelease(path);
                if array.is_null() {
                    return Err(io::Error::other("could not allocate the path list"));
                }
                let context = StreamContext {
                    version: 0,
                    info: Arc::as_ptr(&shared).cast_mut().cast(),
                    retain: Some(retain),
                    release: Some(release),
                    describe: None,
                };
                let stream = FSEventStreamCreate(
                    std::ptr::null_mut(),
                    callback,
                    &context,
                    array,
                    SINCE_NOW,
                    debounce.as_secs_f64(),
                    FILE_EVENTS,
                );
                CFRelease(array);
                if stream.is_null() {
                    return Err(io::Error::other("FSEventStreamCreate failed"));
                }
                let queue =
                    dispatch_queue_create(c"rusty-gui.file-watch".as_ptr(), std::ptr::null_mut());
                FSEventStreamSetDispatchQueue(stream, queue);
                if FSEventStreamStart(stream) == 0 {
                    FSEventStreamInvalidate(stream);
                    FSEventStreamRelease(stream);
                    dispatch_release(queue);
                    return Err(io::Error::other("FSEventStreamStart failed"));
                }
                Ok(Self {
                    stream,
                    queue,
                    _shared: shared,
                })
            }
        }
    }

    impl Drop for Inner {
        fn drop(&mut self) {
            // SAFETY: stream and queue are owned; the stream's context reference keeps
            // the shared state alive until its last callback returned.
            unsafe {
                FSEventStreamFlushSync(self.stream);
                FSEventStreamStop(self.stream);
                FSEventStreamInvalidate(self.stream);
                FSEventStreamRelease(self.stream);
                dispatch_release(self.queue);
            }
        }
    }
}

#[cfg(windows)]
mod windows_impl {
    use super::*;
    use std::ffi::{OsString, c_void};
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::thread::JoinHandle;

    type Handle = *mut c_void;

    #[repr(C)]
    struct Overlapped {
        internal: usize,
        internal_high: usize,
        offset: u32,
        offset_high: u32,
        event: Handle,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateFileW(
            name: *const u16,
            access: u32,
            share: u32,
            security: *const c_void,
            disposition: u32,
            flags: u32,
            template: Handle,
        ) -> Handle;
        fn ReadDirectoryChangesW(
            dir: Handle,
            buffer: *mut c_void,
            len: u32,
            subtree: i32,
            filter: u32,
            returned: *mut u32,
            overlapped: *mut Overlapped,
            completion: *const c_void,
        ) -> i32;
        fn GetOverlappedResult(file: Handle, ov: *mut Overlapped, n: *mut u32, wait: i32) -> i32;
        fn CancelIoEx(file: Handle, ov: *mut Overlapped) -> i32;
        fn CreateEventW(
            attrs: *const c_void,
            manual: i32,
            initial: i32,
            name: *const u16,
        ) -> Handle;
        fn SetEvent(event: Handle) -> i32;
        fn WaitForMultipleObjects(n: u32, handles: *const Handle, all: i32, ms: u32) -> u32;
        fn CloseHandle(handle: Handle) -> i32;
    }

    const FILE_LIST_DIRECTORY: u32 = 1;
    const SHARE_ALL: u32 = 7;
    const OPEN_EXISTING: u32 = 3;
    const BACKUP_SEMANTICS: u32 = 0x0200_0000;
    const OVERLAPPED_IO: u32 = 0x4000_0000;
    /// File and directory names, attributes, size, last write and creation.
    const FILTER: u32 = 0x1 | 0x2 | 0x4 | 0x8 | 0x10 | 0x40;
    const WAIT_OBJECT_0: u32 = 0;
    const INFINITE: u32 = 0xFFFF_FFFF;
    const ERROR_OPERATION_ABORTED: i32 = 995;

    struct Owned(Handle);
    // SAFETY: kernel handles may be used and closed from any thread.
    unsafe impl Send for Owned {}
    // SAFETY: see above.
    unsafe impl Sync for Owned {}
    impl Drop for Owned {
        fn drop(&mut self) {
            // SAFETY: owned handle closed once.
            unsafe { CloseHandle(self.0) };
        }
    }

    pub struct Inner {
        stop: std::sync::Arc<Owned>,
        thread: Option<JoinHandle<()>>,
    }

    impl Inner {
        pub fn start(
            root: PathBuf,
            debounce: Duration,
            sink: EventSink<WatchEvent>,
        ) -> io::Result<Self> {
            let wide: Vec<u16> = root.as_os_str().encode_wide().chain([0]).collect();
            // SAFETY: NUL-terminated path; no security attributes or template.
            let dir = unsafe {
                CreateFileW(
                    wide.as_ptr(),
                    FILE_LIST_DIRECTORY,
                    SHARE_ALL,
                    std::ptr::null(),
                    OPEN_EXISTING,
                    BACKUP_SEMANTICS | OVERLAPPED_IO,
                    std::ptr::null_mut(),
                )
            };
            if dir.is_null() || dir as isize == -1 {
                return Err(io::Error::last_os_error());
            }
            let dir = Owned(dir);
            let event = |manual| {
                // SAFETY: anonymous event.
                let h = unsafe { CreateEventW(std::ptr::null(), manual, 0, std::ptr::null()) };
                if h.is_null() {
                    Err(io::Error::last_os_error())
                } else {
                    Ok(Owned(h))
                }
            };
            let done = event(1)?;
            let stop = std::sync::Arc::new(event(1)?);
            let stop_for_thread = stop.clone();
            // Creating a directory handle does not start notifications. Do not
            // let callers mutate the tree until the first read is outstanding.
            let (ready, started) = std::sync::mpsc::channel();
            let thread = std::thread::Builder::new()
                .name("file-watch".into())
                .spawn(move || run(dir, done, stop_for_thread, root, debounce, sink, ready))?;
            let watcher = Self {
                stop,
                thread: Some(thread),
            };
            started
                .recv()
                .map_err(|_| io::Error::other("file watcher stopped during startup"))??;
            Ok(watcher)
        }
    }

    fn run(
        dir: Owned,
        done: Owned,
        stop: std::sync::Arc<Owned>,
        root: PathBuf,
        debounce: Duration,
        sink: EventSink<WatchEvent>,
        ready: std::sync::mpsc::Sender<io::Result<()>>,
    ) {
        let mut ready = Some(ready);
        // DWORD-aligned buffer, as the API requires.
        let mut buf = vec![0u32; 16 * 1024];
        let mut pending = Pending::new();
        // SAFETY: all-zero is a valid OVERLAPPED; the event is set below.
        let mut ov: Overlapped = unsafe { std::mem::zeroed() };
        ov.event = done.0;
        let mut armed = false;
        loop {
            if !armed {
                let mut returned = 0u32;
                // SAFETY: buffer and overlapped outlive the request: it is cancelled and
                // awaited before this function returns.
                let ok = unsafe {
                    ReadDirectoryChangesW(
                        dir.0,
                        buf.as_mut_ptr().cast(),
                        (buf.len() * 4) as u32,
                        1,
                        FILTER,
                        &mut returned,
                        &mut ov,
                        std::ptr::null(),
                    )
                };
                if ok == 0 {
                    if let Some(tx) = ready.take() {
                        let _ = tx.send(Err(io::Error::last_os_error()));
                    } else {
                        stopped(&mut pending, &root, &sink);
                    }
                    return;
                }
                armed = true;
                if let Some(tx) = ready.take() {
                    let _ = tx.send(Ok(()));
                }
            }
            let ms = pending.timeout(debounce).map_or(INFINITE, |d| {
                (d.as_millis().min(u128::from(INFINITE - 1)) as u32).saturating_add(1)
            });
            let handles = [done.0, stop.0];
            // SAFETY: two valid handles in a live array.
            let r = unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, ms) };
            if r == WAIT_OBJECT_0 + 1 {
                break;
            }
            if r == WAIT_OBJECT_0 {
                armed = false;
                let mut n = 0u32;
                // SAFETY: the request completed (its event is signalled).
                let ok = unsafe { GetOverlappedResult(dir.0, &mut ov, &mut n, 0) };
                if ok == 0 {
                    stopped(&mut pending, &root, &sink);
                    return;
                }
                if n == 0 {
                    pending.overflow(); // the buffer overflowed: changes were lost
                } else {
                    parse(&buf, n as usize, &root, &mut pending);
                }
            }
            pending.take_if_due(debounce, &root, &sink);
        }
        if armed {
            // SAFETY: cancel and await the outstanding request before freeing its buffer.
            unsafe {
                CancelIoEx(dir.0, &mut ov);
                let mut n = 0u32;
                if GetOverlappedResult(dir.0, &mut ov, &mut n, 1) == 0 {
                    let _ =
                        io::Error::last_os_error().raw_os_error() == Some(ERROR_OPERATION_ABORTED);
                }
            }
        }
    }

    /// The thread is giving up: tell the caller at once that changes will be missed.
    fn stopped(pending: &mut Pending, root: &std::path::Path, sink: &EventSink<WatchEvent>) {
        pending.overflow();
        pending.take_if_due(Duration::ZERO, root, sink);
    }

    /// Reads the `FILE_NOTIFY_INFORMATION` chain.
    fn parse(buf: &[u32], len: usize, root: &std::path::Path, pending: &mut Pending) {
        // SAFETY: reinterpreting the u32 buffer as bytes of the same extent.
        let bytes = unsafe { std::slice::from_raw_parts(buf.as_ptr().cast::<u8>(), buf.len() * 4) };
        let mut at = 0usize;
        while at + 12 <= len.min(bytes.len()) {
            let word = |i: usize| {
                u32::from_ne_bytes(bytes[at + i..at + i + 4].try_into().unwrap_or([0; 4]))
            };
            let (next, name_len) = (word(0) as usize, word(8) as usize);
            let name = bytes.get(at + 12..at + 12 + name_len).unwrap_or(&[]);
            let units: Vec<u16> = name
                .chunks_exact(2)
                .map(|c| u16::from_ne_bytes([c[0], c[1]]))
                .collect();
            pending.add(root.join(OsString::from_wide(&units)));
            if next == 0 {
                break;
            }
            at += next;
        }
    }

    impl Drop for Inner {
        fn drop(&mut self) {
            // SAFETY: valid event handle.
            unsafe { SetEvent(self.stop.0) };
            if let Some(t) = self.thread.take() {
                let _ = t.join();
            }
        }
    }
}
