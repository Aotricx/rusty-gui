//! Detached runtime images. Never edit load commands or re-sign nested code.
use super::{Path, PathBuf, Read, fs, invalid, io};
use crate::crypto::{Sha256, hex_encode};

/// A content-addressed executable and its sibling runtime libraries.
/// Discovery includes all sibling dylibs, including indirectly loaded and versioned libraries.
pub struct DaemonRuntime {
    source: PathBuf,
    names: Vec<PathBuf>,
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
        // A signature on a bundle executable also covers Info.plist and the
        // resource seal. Preserve their locations relative to the executable.
        if let Some(app) = source.parent().and_then(Path::parent).filter(|p| {
            p.extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("app"))
                && source == p.join("Contents/MacOS")
                && p.join("Contents/Info.plist").is_file()
        }) {
            let root = app
                .parent()
                .ok_or_else(|| invalid("missing bundle parent"))?;
            let command = program
                .strip_prefix(root)
                .map_err(|_| invalid("invalid bundle executable"))?;
            let mut names = vec![command.to_owned()];
            bundle_files(root, app, &mut names)?;
            names[1..].sort();
            let digest = fingerprint(root, &names)?;
            return Ok(Self {
                source: root.into(),
                names,
                digest,
            });
        }
        let mut names = vec![PathBuf::from(name)];
        for item in fs::read_dir(source)? {
            let item = item?;
            if item
                .path()
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("dylib"))
                && item.file_name() != name
            {
                names.push(item.file_name().into());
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

    /// Executable path relative to the staged or published runtime directory.
    #[must_use]
    pub fn executable(&self) -> &Path {
        &self.names[0]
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
            let output = stage.join(name);
            if let Some(parent) = output.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::copy(self.source.join(name), output)?;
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
                for parent in name.ancestors().skip(1) {
                    if !fs::symlink_metadata(dir.join(parent))?.is_dir() {
                        return Ok(false);
                    }
                }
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

fn bundle_files(root: &Path, dir: &Path, names: &mut Vec<PathBuf>) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let ty = entry.file_type()?;
        if ty.is_dir() {
            bundle_files(root, &path, names)?;
        } else if ty.is_file() {
            let name = path
                .strip_prefix(root)
                .map_err(|_| invalid("invalid bundle member"))?;
            if name != names[0] {
                names.push(name.into());
            }
        } else {
            return Err(invalid(
                "unsupported link or special file in runtime bundle",
            ));
        }
    }
    Ok(())
}

fn fingerprint(dir: &Path, names: &[PathBuf]) -> io::Result<String> {
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 128 * 1024];
    for name in names {
        let path = dir.join(name);
        if !fs::metadata(&path)?.is_file() {
            return Err(invalid("runtime component is not a regular file"));
        }
        let mut file = fs::File::open(path)?;
        let bytes = name.as_os_str().as_encoded_bytes();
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
