//! A login Keychain item that belongs to `/usr/bin/security`.
//!
//! macOS admits a program to an item by its partition: the Apple team for programs signed
//! through Apple, the hash of the exact build for all others, `apple-tool:` for this tool. Only
//! the last stays the same for every build of an app without a team. Secrets go through pipes,
//! never through arguments, which every user of the computer can list.

use super::file::wipe;
use super::{KeyStore, KeyStoreError, check_key};
use std::io::Write;
use std::process::{Command, Output, Stdio};

const TOOL: &str = "/usr/bin/security";
/// The tool reads commands into a buffer of 4096 bytes.
const LINE_MAX: usize = 4000;
// Exit statuses: the low byte of the OSStatus.
const NOT_FOUND: i32 = 44;
const NO_KEYCHAIN: i32 = 37;

/// Text with a secret in it, overwritten when it is dropped.
pub(super) struct Wiped(pub(super) String);

impl Drop for Wiped {
    fn drop(&mut self) {
        wipe(&mut std::mem::take(&mut self.0).into_bytes());
    }
}

/// Quotes `text` for the tool's command reader.
pub(super) fn quoted(text: &str) -> Result<String, KeyStoreError> {
    if text.chars().any(char::is_control) {
        return Err(KeyStoreError::InvalidKey);
    }
    Ok(format!(
        "\"{}\"",
        text.replace('\\', "\\\\").replace('"', "\\\"")
    ))
}

/// `password`, quoted, in the forms to try for `set-generic-password-partition-list`. That command
/// takes the number of UTF-16 units for the number of bytes, so it cuts the end off a password
/// with other letters than ASCII. The second form is longer by just what gets lost.
pub(super) fn password_forms(password: &str) -> Result<Vec<Wiped>, KeyStoreError> {
    let lost = password.len() - password.encode_utf16().count();
    let mut forms = vec![Wiped(quoted(password)?)];
    if lost > 0 {
        let longer = Wiped(format!("{password}{}", "x".repeat(lost)));
        forms.push(Wiped(quoted(&longer.0)?));
    }
    Ok(forms)
}

fn unavailable(e: &std::io::Error) -> KeyStoreError {
    KeyStoreError::Unavailable(format!("the security tool did not run: {e}"))
}

/// Runs `lines` as commands of the tool, through its standard input.
pub(super) fn run_lines(lines: &str) -> Result<Output, KeyStoreError> {
    if lines.lines().any(|line| line.len() > LINE_MAX) {
        return Err(KeyStoreError::InvalidKey);
    }
    let mut child = Command::new(TOOL)
        .arg("-i")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| unavailable(&e))?;
    // The tool answers each line with little text, so the pipes cannot fill up on each other.
    let written = child
        .stdin
        .take()
        .map_or(Ok(()), |mut pipe| pipe.write_all(lines.as_bytes()));
    let output = child.wait_with_output().map_err(|e| unavailable(&e))?;
    written.map_err(|e| unavailable(&e))?;
    Ok(output)
}

/// Runs one command whose arguments are no secret.
pub(super) fn run(args: &[&str]) -> Result<Output, KeyStoreError> {
    Command::new(TOOL)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| unavailable(&e))
}

/// Removes a generic password. The tool may do so whichever program saved it.
pub(super) fn remove(service: &str, account: &str) -> Result<(), KeyStoreError> {
    let args = ["delete-generic-password", "-s", service, "-a", account];
    match run(&args)?.status.code() {
        Some(0 | NOT_FOUND) => Ok(()),
        code => Err(failure(code)),
    }
}

fn failure(code: Option<i32>) -> KeyStoreError {
    match code {
        Some(NO_KEYCHAIN) => KeyStoreError::Unavailable("there is no login Keychain".into()),
        _ => KeyStoreError::Denied("the login Keychain is locked or refused access".into()),
    }
}

/// Generic passwords of one service, saved and read by the tool.
pub(super) struct SecurityTool {
    service: String,
}

impl SecurityTool {
    pub(super) fn new(service: &str) -> Self {
        Self {
            service: service.to_owned(),
        }
    }
}

impl KeyStore for SecurityTool {
    fn get(&self, key: &str) -> Result<Option<String>, KeyStoreError> {
        check_key(key)?;
        let args = [
            "find-generic-password",
            "-s",
            &self.service,
            "-a",
            key,
            "-w",
        ];
        let output = run(&args)?;
        match output.status.code() {
            Some(0) => String::from_utf8(output.stdout)
                .map(|text| Some(text.trim_end_matches('\n').to_owned()))
                .map_err(|_| KeyStoreError::Corrupt("the stored secret is not UTF-8".into())),
            Some(NOT_FOUND) => Ok(None),
            code => Err(failure(code)),
        }
    }

    /// Saves `value` unless there is an item already, which then stays.
    fn set(&self, key: &str, value: &str) -> Result<(), KeyStoreError> {
        check_key(key)?;
        let line = Wiped(format!(
            "add-generic-password -s {} -a {} -w {}\n",
            quoted(&self.service)?,
            quoted(key)?,
            quoted(value)?
        ));
        run_lines(&line.0)?;
        // The status of a command line is not reported reliably, so look.
        match self.get(key)? {
            Some(_) => Ok(()),
            None => Err(KeyStoreError::Unavailable(
                "the login Keychain did not save the item".into(),
            )),
        }
    }

    fn delete(&self, key: &str) -> Result<(), KeyStoreError> {
        check_key(key)?;
        remove(&self.service, key)
    }

    fn describe(&self) -> String {
        "your Keychain".into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_password_with_other_letters_has_a_second_form() {
        let forms = |text: &str| -> Vec<String> {
            let forms = password_forms(text).unwrap();
            forms.iter().map(|form| form.0.clone()).collect()
        };
        assert_eq!(forms("plain"), ["\"plain\""]);
        assert_eq!(forms("aüb"), ["\"aüb\"", "\"aübx\""]);
        assert_eq!(forms("€😀"), ["\"€😀\"", "\"€😀xxxx\""]);
    }

    #[test]
    fn names_and_passwords_are_quoted_for_the_command_reader() {
        assert_eq!(quoted(r#"a b"c\d'é"#).unwrap(), r#""a b\"c\\d'é""#);
        for bad in ["a\nb", "a\0b", "a\rb"] {
            assert!(matches!(quoted(bad), Err(KeyStoreError::InvalidKey)));
        }
        assert!(run_lines(&"x".repeat(LINE_MAX + 1)).is_err());
    }
}
