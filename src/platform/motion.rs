//! Native preference merging and XSETTINGS decoding.

use crate::Theme;

/// A window's explicit opt-out is independent of the live OS setting.
pub(super) struct MotionPreference(bool);
impl MotionPreference {
    pub(super) fn new(theme: &Theme) -> Self {
        Self(theme.motion.reduced)
    }
    pub(super) fn apply(&self, theme: &mut Theme, system: bool) -> bool {
        let effective = self.0 || system;
        std::mem::replace(&mut theme.motion.reduced, effective) != effective
    }
}

// https://specifications.freedesktop.org/xsettings/latest/ section 4.
// All variable-length fields have 4-byte alignment. Reject truncated values,
// unsupported encodings and unreasonable lengths without allocation.
#[cfg(any(target_os = "linux", test))]
pub(super) fn xsettings_reduced(data: &[u8]) -> Option<bool> {
    xsettings_integer(data, b"Gtk/EnableAnimations").map(|on| on == 0)
}

/// The whole number an XSETTINGS property holds for `wanted`.
#[cfg(any(target_os = "linux", target_os = "android", target_os = "ios", test))]
pub(super) fn xsettings_integer(data: &[u8], wanted: &[u8]) -> Option<i32> {
    let (kind, value) = xsettings_value(data, wanted)?;
    (kind == 0).then(|| xsettings_word(data, value).map(|n| n as i32))?
}

/// The text an XSETTINGS property holds for `wanted`.
#[cfg(any(target_os = "linux", test))]
pub(super) fn xsettings_text<'a>(data: &'a [u8], wanted: &[u8]) -> Option<&'a str> {
    let (kind, value) = xsettings_value(data, wanted)?;
    let len = xsettings_word(data, value)? as usize;
    let text = value.get(4..)?.get(..len)?;
    (kind == 1).then(|| std::str::from_utf8(text).ok())?
}

/// The number at the start of `bytes`, in the byte order `data` names in its first byte.
#[cfg(any(target_os = "linux", target_os = "android", target_os = "ios", test))]
fn xsettings_word(data: &[u8], bytes: &[u8]) -> Option<u32> {
    let raw = bytes.get(..4)?.try_into().ok()?;
    match data.first()? {
        0 => Some(u32::from_le_bytes(raw)),
        1 => Some(u32::from_be_bytes(raw)),
        _ => None,
    }
}

/// The kind of the setting `wanted` and the bytes from its value on.
#[cfg(any(target_os = "linux", target_os = "android", target_os = "ios", test))]
fn xsettings_value<'a>(all: &'a [u8], wanted: &[u8]) -> Option<(u8, &'a [u8])> {
    let read = |bytes| xsettings_word(all, bytes);
    let count = read(all.get(8..)?)?;
    let mut data = all.get(12..)?;
    for _ in 0..count {
        let kind = *data.first()?;
        let raw = data.get(2..4)?.try_into().ok()?;
        let len = usize::from(if all.first() == Some(&1) {
            u16::from_be_bytes(raw)
        } else {
            u16::from_le_bytes(raw)
        });
        let name = data.get(4..4 + len)?;
        data = data.get(8 + len.next_multiple_of(4)..)?;
        if name == wanted {
            return Some((kind, data));
        }
        let skip = match kind {
            0 => 4,
            1 => 4usize.checked_add((read(data)? as usize).checked_next_multiple_of(4)?)?,
            2 => 8,
            _ => return None,
        };
        data = data.get(skip..)?;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restoring_desktop_animation_never_overrides_an_app_opt_out() {
        for reduced in [false, true] {
            let mut theme = crate::Theme::default_light();
            theme.motion.reduced = reduced;
            let preference = MotionPreference::new(&theme);
            assert_eq!(preference.apply(&mut theme, true), !reduced);
            assert!(theme.motion.reduced);
            assert!(!preference.apply(&mut theme, true));
            assert_eq!(preference.apply(&mut theme, false), !reduced);
            assert_eq!(theme.motion.reduced, reduced);
        }
    }
    #[test]
    fn xsettings_supports_both_endians_padded_strings_colors_and_truncation() {
        for big in [false, true] {
            let word = |n: u32| {
                if big {
                    n.to_be_bytes()
                } else {
                    n.to_le_bytes()
                }
            };
            let record = |bytes: &mut Vec<u8>, kind: u8, name: &str| {
                bytes.extend_from_slice(&[kind, 0]);
                let len = name.len() as u16;
                bytes.extend(if big {
                    len.to_be_bytes()
                } else {
                    len.to_le_bytes()
                });
                bytes.extend_from_slice(name.as_bytes());
                bytes.resize(bytes.len().next_multiple_of(4) + 4, 0);
            };
            let mut bytes = vec![u8::from(big), 0, 0, 0, 0, 0, 0, 0];
            bytes.extend(word(3));
            record(&mut bytes, 1, "Gtk/FontName");
            bytes.extend(word(3));
            bytes.extend_from_slice(b"ABC\0");
            record(&mut bytes, 2, "Color");
            bytes.extend([0; 8]);
            record(&mut bytes, 0, "Gtk/EnableAnimations");
            bytes.extend(word(0));
            for end in 0..bytes.len() {
                assert_eq!(xsettings_reduced(&bytes[..end]), None);
            }
            assert_eq!(xsettings_text(&bytes, b"Gtk/FontName"), Some("ABC"));
            assert_eq!(xsettings_text(&bytes, b"Gtk/EnableAnimations"), None);
            assert_eq!(xsettings_text(&bytes[..30], b"Gtk/FontName"), None);
            assert_eq!(xsettings_reduced(&bytes), Some(true));
            bytes.truncate(bytes.len() - 4);
            bytes.extend(word(1));
            assert_eq!(xsettings_reduced(&bytes), Some(false));
            bytes[0] = 4;
            assert_eq!(xsettings_reduced(&bytes), None);
        }
    }
}
