//! Unified-patch parsing (`git diff`, `diff -u`).

/// One hunk of a unified patch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PatchHunk {
    /// First old line the hunk covers (1-based; `0` for an empty old range).
    pub old_start: usize,
    /// First new line the hunk covers.
    pub new_start: usize,
    /// The full `@@ -a,b +c,d @@ section` line.
    pub header: String,
    /// Body lines as `(marker, text)` where marker is `' '`, `'+'` or `'-'`.
    pub lines: Vec<(char, String)>,
}

/// The changes to one file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FilePatch {
    /// Old path with any `a/` prefix removed; `None` for a new file.
    pub old_path: Option<String>,
    /// New path with any `b/` prefix removed; `None` for a deleted file.
    pub new_path: Option<String>,
    /// `true` when git reported a binary difference instead of hunks.
    pub binary: bool,
    /// Hunks in file order.
    pub hunks: Vec<PatchHunk>,
}

/// Decodes a path git wrote as a C string: `s` starts after the opening quote.
/// Returns the path and what follows the closing quote.
fn unquote(s: &str) -> Option<(String, &str)> {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'"' => {
                let path = String::from_utf8_lossy(&out).into_owned();
                return Some((path, &s[i + 1..]));
            }
            b'\\' => {
                i += 1;
                let c = *b.get(i)?;
                out.push(match c {
                    b'a' => 7,
                    b'b' => 8,
                    b't' => b'\t',
                    b'n' => b'\n',
                    b'v' => 11,
                    b'f' => 12,
                    b'r' => b'\r',
                    b'0'..=b'3' => {
                        let digit = |at: usize| {
                            b.get(at)
                                .filter(|d| matches!(d, b'0'..=b'7'))
                                .map(|d| d - b'0')
                        };
                        let value = (c - b'0') * 64 + digit(i + 1)? * 8 + digit(i + 2)?;
                        i += 2;
                        value
                    }
                    other => other,
                });
            }
            c => out.push(c),
        }
        i += 1;
    }
    None
}

/// The two paths of a `diff --git` line. Unquoted paths may hold spaces and
/// ` b/`, so the split is the one where both sides name the same file.
fn git_paths(rest: &str) -> Option<(Option<String>, Option<String>)> {
    if let Some(quoted) = rest.strip_prefix('"') {
        let (a, tail) = unquote(quoted)?;
        return Some((strip_prefix(&a), strip_path(tail.trim_start())));
    }
    if rest.ends_with('"') {
        if let Some((a, b)) = rest.split_once(" \"") {
            return Some((strip_path(a), strip_path(&format!("\"{b}"))));
        }
    }
    let same = rest
        .match_indices(" b/")
        .find(|&(at, _)| rest[..at].strip_prefix("a/") == Some(&rest[at + 3..]))
        .map(|(at, _)| at);
    let at = same.or_else(|| rest.find(" b/"))?;
    Some((strip_path(&rest[..at]), strip_path(&rest[at + 1..])))
}

fn strip_path(p: &str) -> Option<String> {
    if let Some((path, _)) = p.strip_prefix('"').and_then(unquote) {
        return strip_prefix(&path);
    }
    strip_prefix(p.split('\t').next().unwrap_or(p).trim())
}

fn strip_prefix(p: &str) -> Option<String> {
    if p == "/dev/null" {
        return None;
    }
    let p = p
        .strip_prefix("a/")
        .or_else(|| p.strip_prefix("b/"))
        .unwrap_or(p);
    Some(p.to_owned())
}

fn parse_range(s: &str) -> Option<(usize, usize)> {
    let s = s.trim_start_matches(['-', '+']);
    let (start, count): (usize, usize) = match s.split_once(',') {
        Some((a, b)) => (a.parse().ok()?, b.parse().ok()?),
        None => (s.parse().ok()?, 1),
    };
    // Gutter numbers and fold keys are computed from the start.
    u32::try_from(start).ok()?;
    Some((start, count))
}

fn parse_header(line: &str) -> Option<(usize, usize, usize, usize)> {
    let rest = line.strip_prefix("@@ ")?;
    let (ranges, _) = rest.split_once(" @@")?;
    let (old, new) = ranges.split_once(' ')?;
    let (os, oc) = parse_range(old)?;
    let (ns, nc) = parse_range(new)?;
    Some((os, oc, ns, nc))
}

/// Parses a unified patch into per-file changes. Text with no file headers
/// yields one anonymous file. Malformed hunk headers are skipped.
#[must_use]
pub fn parse_patch(text: &str) -> Vec<FilePatch> {
    let lines: Vec<&str> = text.lines().collect();
    let mut files: Vec<FilePatch> = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        if let Some(rest) = line.strip_prefix("diff --git ") {
            let mut file = FilePatch::default();
            if let Some((old, new)) = git_paths(rest) {
                file.old_path = old;
                file.new_path = new;
            }
            files.push(file);
        } else if let Some(p) = line.strip_prefix("--- ") {
            if files.last().is_none_or(|f| !f.hunks.is_empty()) {
                files.push(FilePatch::default());
            }
            if let Some(f) = files.last_mut() {
                f.old_path = strip_path(p);
            }
        } else if let Some(p) = line.strip_prefix("+++ ") {
            if let Some(f) = files.last_mut() {
                f.new_path = strip_path(p);
            }
        } else if line.starts_with("Binary files ") || line.starts_with("GIT binary patch") {
            if let Some(f) = files.last_mut() {
                f.binary = true;
            }
        } else if let Some((os, oc, ns, nc)) = parse_header(line) {
            if files.is_empty() {
                files.push(FilePatch::default());
            }
            let (mut old_left, mut new_left) = (oc, nc);
            let mut body = Vec::new();
            i += 1;
            while i < lines.len() && (old_left > 0 || new_left > 0) {
                let l = lines[i];
                let (marker, rest) = match l.chars().next() {
                    Some(m @ (' ' | '+' | '-')) => (m, &l[1..]),
                    Some('\\') => {
                        i += 1;
                        continue;
                    }
                    None => (' ', ""),
                    _ => break,
                };
                match marker {
                    ' ' => {
                        old_left = old_left.saturating_sub(1);
                        new_left = new_left.saturating_sub(1);
                    }
                    '-' => old_left = old_left.saturating_sub(1),
                    _ => new_left = new_left.saturating_sub(1),
                }
                body.push((marker, rest.to_owned()));
                i += 1;
            }
            if let Some(f) = files.last_mut() {
                f.hunks.push(PatchHunk {
                    old_start: os,
                    new_start: ns,
                    header: line.to_owned(),
                    lines: body,
                });
            }
            continue;
        }
        i += 1;
    }
    files
}
