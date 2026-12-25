//! Opening links.
use std::io;

/// Opens a link in the browser, or in the mail or phone app: on a computer, a phone and in a web page.
///
/// Only `https`, `http`, `mailto` and `tel` addresses are opened. A link may come from a stranger,
/// and an address of any other kind can start a program with words of theirs.
///
/// # Errors
/// `InvalidInput` for any other address; otherwise whatever the system reports.
pub fn open_address(address: &str) -> io::Result<()> {
    if !opens(address) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "only web, mail and phone addresses are opened",
        ));
    }
    if super::portable::calls::hosted() {
        use super::portable::calls::{Ask, note};
        note(Ask::Open, 0, 0., address.as_bytes());
        return Ok(());
    }
    #[cfg(any(unix, windows))]
    return super::safe_open::open_checked(address);
    #[cfg(not(any(unix, windows)))]
    Err(io::ErrorKind::Unsupported.into())
}

fn opens(address: &str) -> bool {
    let known = |scheme: &str| {
        let own = address.get(..scheme.len());
        own.is_some_and(|own| own.eq_ignore_ascii_case(scheme)) && address.len() > scheme.len()
    };
    ["https://", "http://", "mailto:", "tel:"]
        .into_iter()
        .any(known)
        && !address.chars().any(|c| c.is_control() || c.is_whitespace())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_addresses_that_start_no_program_are_opened() {
        for good in [
            "https://example.com/a?b=c",
            "HTTP://example.com",
            "mailto:ada@example.com",
            "tel:+15550100",
        ] {
            assert!(opens(good), "{good}");
        }
        for bad in [
            "",
            "https://",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "-a Terminal",
            "https://a b",
            "tel:1\n2",
            "ms-word:x",
        ] {
            assert!(!opens(bad), "{bad}");
        }
    }
}
