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

fn strip_path(p: &str) -> Option<String> {
    let p = p.split('\t').next().unwrap_or(p).trim();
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
    match s.split_once(',') {
        Some((a, b)) => Some((a.parse().ok()?, b.parse().ok()?)),
        None => Some((s.parse().ok()?, 1)),
    }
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
            if let Some((a, b)) = rest.split_once(" b/") {
                file.old_path = strip_path(a);
                file.new_path = strip_path(&format!("b/{b}"));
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
