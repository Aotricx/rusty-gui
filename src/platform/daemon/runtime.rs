//! Detached runtime images. Never edit load commands or re-sign nested code.
use super::{Path, PathBuf, Read, fs, invalid, io};
use crate::crypto::{Sha256, hex_encode};
use std::ffi::OsString;

/// A content-addressed executable and its sibling runtime libraries.
/// Discovery includes all sibling dylibs, including indirectly loaded and versioned libraries.
pub struct DaemonRuntime {
    source: PathBuf,
    names: Vec<OsString>,
    digest: String,
}

impl DaemonRuntime {
    /// Hashes a launch image. Call on a worker thread.
    ///
    /// # Errors
    /// Returns an error if any input cannot be read or is not a regular file.
    pub fn discover(program: &Path) -> io::Result<Self> {
        let source = program
            .parent()
            .ok_or_else(|| invalid("missing runtime directory"))?;
        let name = program
            .file_name()
            .ok_or_else(|| invalid("missing program name"))?;
        let mut names = vec![name.to_owned()];
        for item in fs::read_dir(source)? {
            let item = item?;
            if item
                .path()
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("dylib"))
                && item.file_name() != name
            {
                names.push(item.file_name());
            }
        }
        names[1..].sort();
        let digest = fingerprint(source, &names)?;
        Ok(Self {
            source: source.into(),
            names,
            digest,
        })
    }

    /// SHA-256 covering each filename, length and file's contents, executable first.
    #[must_use]
    pub fn digest(&self) -> &str {
        &self.digest
    }

    /// Copies the image into a private, empty staging directory and verifies the
    /// bytes before the caller atomically renames the directory into place.
    /// Use the actual daemon's readiness handshake to validate the loader and signatures.
    ///
    /// # Errors
    /// Propagates copy failures or a changed source during staging.
    pub fn copy_into(&self, stage: &Path) -> io::Result<()> {
        for name in &self.names {
            fs::copy(self.source.join(name), stage.join(name))?;
        }
        if !self.matches(stage)? {
            return Err(io::Error::other("runtime changed while staging"));
        }
        Ok(())
    }

    /// Checks a cached or staged image, rejecting missing files and symlinks.
    ///
    /// # Errors
    /// Propagates unexpected I/O failures while verifying the image.
    pub fn matches(&self, dir: &Path) -> io::Result<bool> {
        let verify = || -> io::Result<bool> {
            if !fs::symlink_metadata(dir)?.is_dir() {
                return Ok(false);
            }
            for name in &self.names {
                if !fs::symlink_metadata(dir.join(name))?.is_file() {
                    return Ok(false);
                }
            }
            Ok(fingerprint(dir, &self.names)? == self.digest)
        };
        match verify() {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
            other => other,
        }
    }
}

fn fingerprint(dir: &Path, names: &[OsString]) -> io::Result<String> {
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 128 * 1024];
    for name in names {
        let path = dir.join(name);
        if !fs::metadata(&path)?.is_file() {
            return Err(invalid("runtime component is not a regular file"));
        }
        let mut file = fs::File::open(path)?;
        let bytes = name.as_encoded_bytes();
        hash.update(&(bytes.len() as u64).to_be_bytes());
        hash.update(bytes);
        let size = file.metadata()?.len();
        hash.update(&size.to_be_bytes());
        let mut read = 0;
        loop {
            let n = file.read(&mut buffer)?;
            if n == 0 {
                break;
            }
            hash.update(&buffer[..n]);
            read += n as u64;
        }
        if read != size {
            return Err(io::Error::other("runtime component changed during read"));
        }
    }
    Ok(hex_encode(&hash.finalize()))
}
