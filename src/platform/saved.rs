//! What an application remembers until its next start: settings, the last page, a draft.
//!
//! On a computer each `name` is a file in the folder the system has for that, on a phone in the
//! folder of the app, and in a browser an entry of `localStorage`. The text is stored as it is, so
//! passwords belong into [`keystore`](super::keystore).
//!
//! ```no_run
//! use rusty_gui::platform::saved;
//!
//! let dark = saved::read("reading-room", "dark").as_deref() == Some("yes");
//! saved::write("reading-room", "dark", if dark { "no" } else { "yes" })?;
//! # Ok::<(), std::io::Error>(())
//! ```
//!
//! [`rows_to_text`] turns a list into text and [`text_to_rows`] turns it back. For data in several
//! levels use JSON: [`ipc::parse_json`](crate::ipc::parse_json) reads it.
//!
//! Only Java can ask Android for the folder of the app. The activity in `mobile/android` hands it
//! on as `HOME` before it starts Rust. An activity of your own does the same, or `write` says that
//! there is no home folder:
//!
//! ```java
//! android.system.Os.setenv("HOME", getFilesDir().getPath(), true);
//! ```

use std::io;
#[cfg(not(target_arch = "wasm32"))]
use std::path::{Path, PathBuf};

/// What `app` wrote as `name`, or `None` when there is nothing yet or it cannot be read.
#[must_use]
pub fn read(app: &str, name: &str) -> Option<String> {
    check(app, name).ok()?;
    #[cfg(target_arch = "wasm32")]
    return page::read(&format!("{app}/{name}"));
    #[cfg(not(target_arch = "wasm32"))]
    std::fs::read_to_string(folder(app)?.join(name)).ok()
}

/// Remembers `text` as `name` for `app`. The old text stays when this fails, also when the computer
/// stops in the middle.
///
/// # Errors
/// `InvalidInput` for a name that is no plain file name, otherwise why the system refused: a full
/// disk, no home folder, or a browser that keeps nothing for the page.
pub fn write(app: &str, name: &str, text: &str) -> io::Result<()> {
    check(app, name)?;
    #[cfg(target_arch = "wasm32")]
    return page::write(&format!("{app}/{name}"), text);
    #[cfg(not(target_arch = "wasm32"))]
    {
        let folder = folder(app).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                "There is no home folder to save in",
            )
        })?;
        write_in(&folder, name, text)
    }
}

/// A list as text for [`write()`], a line for each row. The cells may hold anything, also line breaks.
///
/// ```
/// use rusty_gui::platform::saved::{rows_to_text, text_to_rows};
///
/// struct Task {
///     name: String,
///     done: bool,
/// }
/// let tasks = [Task { name: "Water the plants".into(), done: true }];
///
/// let text = rows_to_text(tasks.iter().map(|t| [t.name.clone(), t.done.to_string()]));
/// // … and at the next start:
/// let tasks: Vec<Task> = text_to_rows(&text)
///     .iter()
///     .filter_map(|row| match row.as_slice() {
///         [name, done, ..] => Some(Task { name: name.clone(), done: done == "true" }),
///         _ => None,
///     })
///     .collect();
/// assert!(tasks[0].done);
/// ```
///
/// Add new cells at the end, so that an older list can still be read.
#[must_use]
pub fn rows_to_text<R>(rows: impl IntoIterator<Item = R>) -> String
where
    R: IntoIterator,
    R::Item: AsRef<str>,
{
    let mut text = String::new();
    for row in rows {
        for (i, cell) in row.into_iter().enumerate() {
            if i > 0 {
                text.push('\t');
            }
            for c in cell.as_ref().chars() {
                match c {
                    '\\' => text.push_str("\\\\"),
                    '\t' => text.push_str("\\t"),
                    '\n' => text.push_str("\\n"),
                    '\r' => text.push_str("\\r"),
                    c => text.push(c),
                }
            }
        }
        text.push('\n');
    }
    text
}

/// The rows that [`rows_to_text`] wrote. Every row has at least one cell.
#[must_use]
pub fn text_to_rows(text: &str) -> Vec<Vec<String>> {
    let cell = |part: &str| {
        let mut cell = String::with_capacity(part.len());
        let mut chars = part.chars();
        while let Some(c) = chars.next() {
            cell.push(match c {
                '\\' => match chars.next() {
                    Some('t') => '\t',
                    Some('n') => '\n',
                    Some('r') => '\r',
                    Some(c) => c,
                    None => '\\',
                },
                c => c,
            });
        }
        cell
    };
    text.lines()
        .map(|line| line.split('\t').map(cell).collect())
        .collect()
}

/// The folder `app` saves in, for files of its own. It may not exist yet.
///
/// `~/.config/app` on Linux, `~/Library/Application Support/app` on macOS and iOS,
/// `%APPDATA%\app` on Windows, and `app` in the files of the app on Android.
#[cfg(not(target_arch = "wasm32"))]
#[must_use]
pub fn folder(app: &str) -> Option<PathBuf> {
    let from = |name: &str| {
        let path = PathBuf::from(std::env::var_os(name)?);
        path.is_absolute().then_some(path)
    };
    let base = if cfg!(windows) {
        from("APPDATA")?
    } else if cfg!(target_vendor = "apple") {
        from("HOME")?.join("Library/Application Support")
    } else if cfg!(target_os = "android") {
        // A shell has the root of the system there, where nobody may write.
        from("HOME").filter(|home| home.parent().is_some())?
    } else {
        from("XDG_CONFIG_HOME").or_else(|| Some(from("HOME")?.join(".config")))?
    };
    Some(base.join(app))
}

/// Names become file names, so they must not lead anywhere else.
fn check(app: &str, name: &str) -> io::Result<()> {
    let plain = |s: &str| {
        !s.is_empty()
            && !s.starts_with('.')
            && !s.ends_with([' ', '.'])
            && !s.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
            && !s.chars().any(char::is_control)
    };
    if plain(app) && plain(name) {
        return Ok(());
    }
    Err(io::Error::new(
        io::ErrorKind::InvalidInput,
        format!("{app:?} and {name:?} must be plain file names"),
    ))
}

#[cfg(not(target_arch = "wasm32"))]
fn write_in(folder: &Path, name: &str, text: &str) -> io::Result<()> {
    use std::io::Write;
    std::fs::create_dir_all(folder)?;
    let new = folder.join(format!(".{name}.{}.new", std::process::id()));
    let result = std::fs::File::create(&new)
        .and_then(|mut file| {
            file.write_all(text.as_bytes())?;
            file.sync_all()
        })
        .and_then(|()| std::fs::rename(&new, folder.join(name)));
    if result.is_err() {
        let _ = std::fs::remove_file(&new);
    }
    result
}

#[cfg(target_arch = "wasm32")]
mod page {
    use std::io;
    #[link(wasm_import_module = "env")]
    unsafe extern "C" {
        fn rg_saved_read(key: *const u8, key_len: usize, out: *mut u8, room: usize) -> i32;
        fn rg_saved_write(key: *const u8, key_len: usize, text: *const u8, len: usize) -> i32;
    }
    pub fn read(key: &str) -> Option<String> {
        let ask = |out: *mut u8, room| {
            // SAFETY: the page reads the key and writes at most `room` bytes during the call.
            unsafe { rg_saved_read(key.as_ptr(), key.len(), out, room) }
        };
        let len = usize::try_from(ask(std::ptr::null_mut(), 0)).ok()?;
        let mut text = vec![0; len];
        let got = usize::try_from(ask(text.as_mut_ptr(), len)).ok()?;
        text.truncate(got);
        String::from_utf8(text).ok()
    }
    pub fn write(key: &str, text: &str) -> io::Result<()> {
        // SAFETY: the page copies both during the call.
        let kept = unsafe { rg_saved_write(key.as_ptr(), key.len(), text.as_ptr(), text.len()) };
        if kept == 1 {
            return Ok(());
        }
        Err(io::Error::other("The browser keeps nothing for this page"))
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    #[test]
    fn what_was_saved_last_is_there_and_nothing_else() {
        let folder = std::env::temp_dir().join(format!("rusty-gui-saved-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        for text in ["dark", "", "größer 😀"] {
            write_in(&folder, "look", text).unwrap();
            assert_eq!(std::fs::read_to_string(folder.join("look")).unwrap(), text);
        }
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_list_comes_back_as_it_was() {
        let rows = [
            vec!["Tea\tand cake", "a\r\nb", "C:\\new"],
            vec![""],
            vec!["", "größer 😀", ""],
        ];
        assert_eq!(text_to_rows(&rows_to_text(&rows)), rows);
        assert!(text_to_rows("").is_empty());
        assert_eq!(rows_to_text(Vec::<Vec<String>>::new()), "");
    }

    #[test]
    fn a_name_leads_nowhere_else() {
        for name in ["", ".", "../look", "a/b", "a\\b", "C:look", "look\n"] {
            let error = write("some-app", name, "x").unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::InvalidInput, "{name:?}");
            assert_eq!(read(name, "look"), None);
        }
    }
}
