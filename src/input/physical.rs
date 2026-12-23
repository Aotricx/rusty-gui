//! What a key press reports, by one rule on every platform.
//!
//! The systems disagree: X11 applies Caps Lock to a shortcut's letter, Windows leaves Shift
//! out, and a Russian, Greek or Hebrew layout reports a letter no shortcut is written with.
//! Every platform layer passes its answer through [`shortcut_character`], so a shortcut that
//! works on one system works on the others.

use crate::Modifiers;

/// The character on a US keyboard for a Linux input code (`evdev`), which a Windows scan code
/// also is for these keys. An X11 key code is eight higher. `None` for other keys.
#[must_use]
pub const fn us_character(code: u32) -> Option<char> {
    const ROWS: [(u32, &[u8]); 5] = [
        (2, b"1234567890-="),
        (16, b"qwertyuiop[]"),
        (30, b"asdfghjkl;'`"),
        (43, b"\\zxcvbnm,./"),
        (57, b" "),
    ];
    let mut i = 0;
    while i < ROWS.len() {
        let (first, keys) = ROWS[i];
        if code >= first && ((code - first) as usize) < keys.len() {
            return Some(keys[(code - first) as usize] as char);
        }
        i += 1;
    }
    None
}

/// The character on a US keyboard for a macOS virtual key code.
#[must_use]
pub const fn us_character_mac(code: u16) -> Option<char> {
    const KEYS: &[u8; 51] = b"asdfhgzxcv\0bqweryt123465=97-80]ou[ip\0lj'k;\\,/nm.\0 `";
    // 10 is the extra key of ISO keyboards, 36 Return and 48 Tab.
    if (code as usize) < KEYS.len() && KEYS[code as usize] != 0 {
        Some(KEYS[code as usize] as char)
    } else {
        None
    }
}

/// The character a key press with `modifiers` reports: `typed` is what the layout gives with
/// Shift applied, `us` what the same key gives on a US keyboard.
///
/// With Control or Command held, letters are lowercase whatever Shift and Caps Lock say, and a
/// letter outside the Latin alphabet becomes the Latin letter printed on the same key. Without
/// them the character is the typed one.
#[must_use]
pub fn shortcut_character(
    typed: Option<char>,
    us: Option<char>,
    modifiers: Modifiers,
) -> Option<char> {
    if !(modifiers.ctrl || modifiers.meta) {
        return typed;
    }
    // Function keys are private-use characters. Accented letters of Latin layouts keep their
    // own shortcuts, except where they sit on a letter or a digit (French 2 and 7).
    let foreign = typed.is_none_or(|c| {
        !c.is_ascii()
            && !('\u{e000}'..='\u{f8ff}').contains(&c)
            && (c as u32 > 0x24f || us.is_some_and(|u| u.is_ascii_alphanumeric()))
    });
    let c = if foreign { us.or(typed) } else { typed }?;
    Some(c.to_lowercase().next().unwrap_or(c))
}

#[cfg(test)]
mod tests {
    use super::*;

    const CTRL: Modifiers = Modifiers {
        shift: false,
        ctrl: true,
        alt: false,
        meta: false,
    };

    #[test]
    fn a_shortcut_is_the_same_letter_on_every_layout() {
        let shift = Modifiers {
            shift: true,
            ..CTRL
        };
        let none = Modifiers::default();
        for (typed, us, held, want) in [
            // Shift and Caps Lock.
            (Some('R'), Some('r'), shift, Some('r')),
            (Some('C'), Some('c'), CTRL, Some('c')),
            (Some('R'), Some('r'), none, Some('R')),
            (Some('?'), Some('/'), shift, Some('?')),
            // Russian, Greek, Hebrew.
            (Some('с'), Some('c'), CTRL, Some('c')),
            (Some('Ψ'), Some('c'), CTRL, Some('c')),
            (Some('х'), Some('['), CTRL, Some('[')),
            (None, Some('c'), CTRL, Some('c')),
            (Some('с'), Some('c'), none, Some('с')),
            // Latin layouts keep what is printed on the key.
            (Some('q'), Some('a'), CTRL, Some('q')),
            (Some('z'), Some('y'), CTRL, Some('z')),
            (Some('ö'), Some(';'), CTRL, Some('ö')),
            (Some('é'), Some('2'), CTRL, Some('2')),
            // F5 stays F5.
            (Some('\u{f708}'), None, CTRL, Some('\u{f708}')),
            (Some('\u{f708}'), Some('5'), CTRL, Some('\u{f708}')),
        ] {
            assert_eq!(
                shortcut_character(typed, us, held),
                want,
                "{typed:?} {us:?} {held:?}"
            );
        }
    }

    #[test]
    fn both_key_code_tables_name_the_same_keyboard() {
        let mut linux: Vec<char> = (0..120).filter_map(us_character).collect();
        let mut mac: Vec<char> = (0..120).filter_map(us_character_mac).collect();
        linux.sort_unstable();
        mac.sort_unstable();
        assert_eq!(linux, mac);
        assert_eq!(linux.len(), 48);
        for (code, c) in [(2, '1'), (19, 'r'), (41, '`'), (46, 'c'), (53, '/')] {
            assert_eq!(us_character(code), Some(c));
        }
        for (code, c) in [(8, 'c'), (15, 'r'), (18, '1'), (44, '/'), (50, '`')] {
            assert_eq!(us_character_mac(code), Some(c));
        }
    }
}
