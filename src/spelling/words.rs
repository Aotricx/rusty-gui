//! Which parts of a text are language, and which are names of files, addresses and code.
use std::ops::Range;

/// The most text that is checked in one go. A paragraph is rarely longer.
const PIECE: usize = 1000;

/// `text` in pieces that end at a space. The pieces before a change stay what they were.
pub(super) fn pieces(text: &str) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let mut start = 0;
    while start < text.len() {
        let mut end = text.len();
        if end - start > PIECE {
            let from = (start + PIECE..end).find(|at| text.is_char_boundary(*at));
            let from = from.unwrap_or(end);
            let space = text[from..].find(char::is_whitespace);
            end = space.map_or(text.len(), |at| from + at);
        }
        if text[start..end].chars().any(char::is_alphabetic) {
            found.push(start..end);
        }
        start = end;
    }
    found
}

/// Whether the word at `word` is language, by what stands around it without a space.
pub(super) fn is_language(text: &str, word: &Range<usize>) -> bool {
    let Some(own) = text.get(word.clone()) else {
        return false;
    };
    if own.chars().nth(1).is_none() || in_backticks(text, word.start) {
        return false;
    }
    let before = &text[..word.start];
    let start = before
        .char_indices()
        .rfind(|(_, c)| c.is_whitespace())
        .map_or(0, |(at, c)| at + c.len_utf8());
    let after = &text[word.end..];
    let end = word.end + after.find(char::is_whitespace).unwrap_or(after.len());
    let whole = &text[start..end];
    // Signs that open a word of a program or a person: an option, a command, a name, a tag.
    if whole.starts_with(['/', '@', '#', '$', '~', '\\', '<', '%'])
        || whole.starts_with('-') && whole.chars().nth(1).is_some_and(|c| c != ' ')
    {
        return false;
    }
    let core = whole.trim_matches(|c: char| !c.is_alphanumeric());
    let mut last = ' ';
    let mut lower = false;
    for (at, c) in core.char_indices() {
        let next = core[at + c.len_utf8()..].chars().next();
        let joins = next.is_some_and(char::is_alphanumeric);
        if c.is_numeric() || matches!(c, '_' | '\\' | '=' | '@' | '|' | '<' | '>' | '{' | '}') {
            return false;
        }
        // `and/or` is language, `src/main` could be: a path has two slashes or a dot as well.
        if matches!(c, '.' | ':') && joins && last.is_alphanumeric() {
            return false;
        }
        if c == '/' && core.matches('/').count() > 1 {
            return false;
        }
        if c.is_uppercase() && last.is_lowercase() {
            return false;
        }
        lower |= c.is_lowercase();
        last = c;
    }
    // A script without capitals has no lower case either.
    lower || !own.chars().any(char::is_uppercase)
}

/// Whether `at` stands between two backticks.
fn in_backticks(text: &str, at: usize) -> bool {
    text[..at].matches('`').count() % 2 == 1 && text[at..].contains('`')
}

/// The words of `text` for a dictionary that knows single words.
pub(crate) fn words(text: &str) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let mut start = None;
    let mut chars = text.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        let next = chars.peek().map(|(_, c)| *c);
        // The accent of a letter belongs to it, and so does an apostrophe between two letters.
        let inside = c.is_alphabetic()
            || start.is_some()
                && (('\u{300}'..='\u{36f}').contains(&c)
                    || matches!(c, '\'' | '’') && next.is_some_and(char::is_alphabetic));
        if inside {
            start.get_or_insert(at);
        } else if let Some(from) = start.take() {
            found.push(from..at);
        }
    }
    found.extend(start.map(|from| from..text.len()));
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn marked(text: &str) -> Vec<&str> {
        let found = words(text).into_iter().filter(|w| is_language(text, w));
        found.map(|w| &text[w]).collect()
    }

    #[test]
    fn only_language_is_checked() {
        for (text, language) in [
            (
                "I'll do it, he’s sure.",
                &["I'll", "do", "it", "he’s", "sure"][..],
            ),
            ("open src/main.rs or ~/notes", &["open", "or"]),
            ("see https://example.com/teh?a=b now", &["see", "now"]),
            ("mail ada@example.com, ask @adda #teh", &["mail", "ask"]),
            ("run `cargo tset` again", &["run", "again"]),
            ("set maxWidht, max_widht and --verbos", &["set", "and"]),
            ("the NATO, v2 and 3rd", &["the", "and"]),
            (
                "either and/or (both) \"quoted\"",
                &["either", "and", "or", "both", "quoted"],
            ),
            ("a well-known thing", &["well", "known", "thing"]),
            ("- first point", &["first", "point"]),
            ("Übergröße, naïve. Конец", &["Übergröße", "naïve", "Конец"]),
        ] {
            assert_eq!(marked(text), language, "{text}");
        }
    }

    #[test]
    fn a_long_paragraph_is_cut_at_a_space_and_stays_cut_there() {
        let text = "wörter ".repeat(1000);
        let cut = pieces(&text);
        assert!(cut.len() > 5);
        assert!(cut.windows(2).all(|w| w[0].end == w[1].start));
        assert!(
            cut.iter()
                .all(|p| text[..p.start].ends_with('r') || p.start == 0)
        );
        let longer = format!("{text}more");
        assert_eq!(pieces(&longer)[..cut.len() - 1], cut[..cut.len() - 1]);
        assert!(pieces(" 12 -- ").is_empty());
    }
}
