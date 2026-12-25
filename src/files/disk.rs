//! Files of this computer, read and written on threads of their own.
use super::FileError;
use crate::runtime::BlockingPool;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

/// Runs `job` where it may block.
pub(super) fn work(job: impl FnOnce() + Send + 'static) {
    static POOL: OnceLock<BlockingPool> = OnceLock::new();
    POOL.get_or_init(|| BlockingPool::new(4)).spawn(job);
}
pub(super) fn later(time: Duration, job: impl FnOnce() + Send + 'static) {
    // Without a thread the job is dropped, and who waits hears that it stopped.
    let _ = std::thread::Builder::new()
        .name("rusty-gui-pause".into())
        .spawn(move || {
            std::thread::sleep(time);
            job();
        });
}

pub(super) fn read(path: &Path, offset: u64, len: usize) -> Result<Vec<u8>, FileError> {
    let mut file = File::open(path)?;
    file.seek(SeekFrom::Start(offset))?;
    let mut bytes = Vec::new();
    file.take(len as u64).read_to_end(&mut bytes)?;
    if bytes.len() != len {
        return Err(FileError::Failed(
            "The file changed. Choose it again.".into(),
        ));
    }
    Ok(bytes)
}

/// Where this system puts downloads.
pub(super) fn downloads() -> Result<PathBuf, FileError> {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
    let home = PathBuf::from(home.filter(|h| !h.is_empty()).ok_or(FileError::Failed(
        "There is no home folder to save into".into(),
    ))?);
    let named = if cfg!(target_os = "linux") {
        chosen_folder(&home)
    } else {
        None
    };
    let folder = named.unwrap_or_else(|| home.join("Downloads"));
    std::fs::create_dir_all(&folder)?;
    Ok(folder)
}
/// The folder `user-dirs.dirs` names on a Linux desktop, which has another name in each language.
fn chosen_folder(home: &Path) -> Option<PathBuf> {
    let config = std::env::var_os("XDG_CONFIG_HOME").filter(|c| !c.is_empty());
    let config = config.map_or_else(|| home.join(".config"), PathBuf::from);
    let text = std::fs::read_to_string(config.join("user-dirs.dirs")).ok()?;
    let line = text
        .lines()
        .find_map(|line| line.trim().strip_prefix("XDG_DOWNLOAD_DIR="))?;
    let value = line.trim_matches('"');
    match value.strip_prefix("$HOME") {
        Some(rest) => Some(home.join(rest.trim_start_matches('/'))),
        None => Some(PathBuf::from(value)).filter(|path| path.is_absolute()),
    }
}

/// A file that is not complete yet, beside the place it goes to.
#[derive(Debug)]
pub(super) struct Part {
    file: Option<File>,
    path: PathBuf,
    /// Where the person said it goes. Otherwise a free name in the folder.
    goal: Option<PathBuf>,
}
impl Part {
    pub fn beside(folder: &Path) -> Result<Self, FileError> {
        Self::with_end(folder, "part")
    }
    /// One for this program alone. Players go by the end of a name.
    pub fn temporary(end: &str) -> Result<Self, FileError> {
        Self::with_end(&std::env::temp_dir(), end)
    }
    fn with_end(folder: &Path, end: &str) -> Result<Self, FileError> {
        static LAST: AtomicU64 = AtomicU64::new(0);
        loop {
            let n = LAST.fetch_add(1, Ordering::Relaxed);
            let path = folder.join(format!(".{}-{n}.{end}", std::process::id()));
            match OpenOptions::new()
                .read(true)
                .write(true)
                .create_new(true)
                .open(&path)
            {
                Ok(file) => {
                    return Ok(Self {
                        file: Some(file),
                        path,
                        goal: None,
                    });
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e.into()),
            }
        }
    }
    pub fn at(goal: PathBuf) -> Result<Self, FileError> {
        let folder = goal
            .parent()
            .ok_or(FileError::Failed("There is no such folder".into()))?;
        let mut part = Self::beside(folder)?;
        part.goal = Some(goal);
        Ok(part)
    }
    pub fn write(&mut self, offset: u64, bytes: &[u8]) -> Result<(), FileError> {
        let file = self.file()?;
        file.seek(SeekFrom::Start(offset))?;
        file.write_all(bytes)?;
        Ok(())
    }
    /// The open file itself.
    pub fn file(&mut self) -> Result<&mut File, FileError> {
        self.file.as_mut().ok_or(FileError::Stopped)
    }
    fn close(&mut self) -> Result<u64, FileError> {
        let file = self.file.take().ok_or(FileError::Stopped)?;
        file.sync_all()?;
        Ok(file.metadata()?.len())
    }
    /// Puts it at its place and says where that is.
    pub fn finish(&mut self, name: &str) -> Result<PathBuf, FileError> {
        self.close()?;
        let done = match self.goal.take() {
            // The dialog asked about a file that is there.
            Some(goal) => std::fs::rename(&self.path, &goal).map(|()| goal),
            None => free(&self.path, name),
        };
        if done.is_err() {
            let _ = std::fs::remove_file(&self.path);
        }
        self.path = PathBuf::new();
        Ok(done?)
    }
    /// Leaves it where it is for this program, and says where and how large.
    pub fn keep(&mut self) -> Result<(PathBuf, u64), FileError> {
        let size = self.close()?;
        Ok((std::mem::take(&mut self.path), size))
    }
}
impl Drop for Part {
    fn drop(&mut self) {
        self.file = None;
        if !self.path.as_os_str().is_empty() {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

/// Moves `from` to `name` in its folder, or to `name (1)` and so on. Never over another file.
fn free(from: &Path, name: &str) -> io::Result<PathBuf> {
    let folder = from.parent().unwrap_or(Path::new(""));
    let (stem, end) = match name.rfind('.') {
        Some(at) if at > 0 => name.split_at(at),
        _ => (name, ""),
    };
    let mut n = 0;
    loop {
        let to = match n {
            0 => folder.join(name),
            _ => folder.join(format!("{stem} ({n}){end}")),
        };
        // Taking the name first keeps it from anybody else.
        match OpenOptions::new().write(true).create_new(true).open(&to) {
            Ok(_) => {
                if let Err(e) = std::fs::rename(from, &to) {
                    let _ = std::fs::remove_file(&to);
                    return Err(e);
                }
                return Ok(to);
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists && n < 10_000 => n += 1,
            Err(e) => return Err(e),
        }
    }
}
