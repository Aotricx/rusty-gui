//! Linear-space Myers diff over arbitrary equality-comparable items.

use std::ops::Range;

/// One maximal region where the two sequences differ. Either side may be empty
/// (a pure insertion or deletion).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    /// Removed items in the old sequence.
    pub old: Range<usize>,
    /// Added items in the new sequence.
    pub new: Range<usize>,
}

/// Longest edit path searched per bisection before the region is reported as
/// wholly replaced. Bounds worst-case time on unrelated multi-megabyte inputs.
const MAX_BISECT_COST: usize = 4096;

/// Computes the minimal edit script turning `a` into `b` (Myers, divide and
/// conquer, linear memory). Adjacent edits are merged, so the result lists
/// disjoint changes in order with equal runs between them.
#[must_use]
pub fn diff_slices<T: PartialEq>(a: &[T], b: &[T]) -> Vec<Change> {
    let mut out = Vec::new();
    diff_range(a, b, 0..a.len(), 0..b.len(), &mut out);
    out
}

fn push(out: &mut Vec<Change>, old: Range<usize>, new: Range<usize>) {
    if old.is_empty() && new.is_empty() {
        return;
    }
    if let Some(last) = out.last_mut() {
        if last.old.end == old.start && last.new.end == new.start {
            last.old.end = old.end;
            last.new.end = new.end;
            return;
        }
    }
    out.push(Change { old, new });
}

fn diff_range<T: PartialEq>(
    a: &[T],
    b: &[T],
    mut ra: Range<usize>,
    mut rb: Range<usize>,
    out: &mut Vec<Change>,
) {
    while !ra.is_empty() && !rb.is_empty() && a[ra.start] == b[rb.start] {
        ra.start += 1;
        rb.start += 1;
    }
    while !ra.is_empty() && !rb.is_empty() && a[ra.end - 1] == b[rb.end - 1] {
        ra.end -= 1;
        rb.end -= 1;
    }
    if ra.is_empty() || rb.is_empty() {
        push(out, ra, rb);
        return;
    }
    match bisect(&a[ra.clone()], &b[rb.clone()]) {
        Some((x, y)) => {
            diff_range(a, b, ra.start..ra.start + x, rb.start..rb.start + y, out);
            diff_range(a, b, ra.start + x..ra.end, rb.start + y..rb.end, out);
        }
        None => push(out, ra, rb),
    }
}

/// Finds the point where the forward and reverse edit paths meet.
fn bisect<T: PartialEq>(a: &[T], b: &[T]) -> Option<(usize, usize)> {
    let n = a.len() as isize;
    let m = b.len() as isize;
    let max_d = ((n + m + 1) / 2).min(MAX_BISECT_COST as isize);
    let offset = max_d;
    let len = (2 * max_d + 2) as usize;
    let mut v1 = vec![-1isize; len];
    let mut v2 = vec![-1isize; len];
    v1[(offset + 1) as usize] = 0;
    v2[(offset + 1) as usize] = 0;
    let delta = n - m;
    let front = delta % 2 != 0;
    let (mut k1s, mut k1e, mut k2s, mut k2e) = (0isize, 0isize, 0isize, 0isize);
    let at = |i: isize| i as usize;
    for d in 0..max_d {
        let mut k1 = -d + k1s;
        while k1 <= d - k1e {
            let o = offset + k1;
            let mut x1 = if k1 == -d || (k1 != d && v1[at(o - 1)] < v1[at(o + 1)]) {
                v1[at(o + 1)]
            } else {
                v1[at(o - 1)] + 1
            };
            let mut y1 = x1 - k1;
            while x1 < n && y1 < m && a[at(x1)] == b[at(y1)] {
                x1 += 1;
                y1 += 1;
            }
            v1[at(o)] = x1;
            if x1 > n {
                k1e += 2;
            } else if y1 > m {
                k1s += 2;
            } else if front {
                let o2 = offset + delta - k1;
                if o2 >= 0 && o2 < len as isize && v2[at(o2)] != -1 && x1 >= n - v2[at(o2)] {
                    return Some((at(x1), at(y1)));
                }
            }
            k1 += 2;
        }
        let mut k2 = -d + k2s;
        while k2 <= d - k2e {
            let o = offset + k2;
            let mut x2 = if k2 == -d || (k2 != d && v2[at(o - 1)] < v2[at(o + 1)]) {
                v2[at(o + 1)]
            } else {
                v2[at(o - 1)] + 1
            };
            let mut y2 = x2 - k2;
            while x2 < n && y2 < m && a[at(n - x2 - 1)] == b[at(m - y2 - 1)] {
                x2 += 1;
                y2 += 1;
            }
            v2[at(o)] = x2;
            if x2 > n {
                k2e += 2;
            } else if y2 > m {
                k2s += 2;
            } else if !front {
                let o1 = offset + delta - k2;
                if o1 >= 0 && o1 < len as isize && v1[at(o1)] != -1 {
                    let x1 = v1[at(o1)];
                    let y1 = offset + x1 - o1;
                    if x1 >= n - x2 {
                        return Some((at(x1), at(y1)));
                    }
                }
            }
            k2 += 2;
        }
    }
    None
}

/// Splits a line into word, whitespace and single-symbol tokens, returning
/// each token's char range.
fn tokens(line: &str) -> Vec<Range<usize>> {
    let chars: Vec<char> = line.chars().collect();
    let class = |c: char| {
        if c.is_alphanumeric() || c == '_' {
            0
        } else if c.is_whitespace() {
            1
        } else {
            2
        }
    };
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let k = class(chars[i]);
        let mut j = i + 1;
        if k != 2 {
            while j < chars.len() && class(chars[j]) == k {
                j += 1;
            }
        }
        out.push(i..j);
        i = j;
    }
    out
}

/// Longest line, in bytes, that [`intra_line`] compares word by word. Diff views
/// call it while painting, so minified files must not cost a bisection there.
const MAX_INTRA_BYTES: usize = 10_000;

/// Character ranges that differ inside a changed pair of lines: `(in old, in new)`.
/// Word-level, with adjacent ranges merged. Lines that share nothing return the
/// whole of each line, as editors do, and so does a differing pair with a line
/// over 10,000 bytes.
#[must_use]
pub fn intra_line(old: &str, new: &str) -> (Vec<Range<usize>>, Vec<Range<usize>>) {
    if old.len() > MAX_INTRA_BYTES || new.len() > MAX_INTRA_BYTES {
        let whole = |line: &str| {
            let chars = line.chars().count();
            (chars > 0 && old != new).then_some(0..chars)
        };
        return (
            whole(old).into_iter().collect(),
            whole(new).into_iter().collect(),
        );
    }
    let oc: Vec<char> = old.chars().collect();
    let nc: Vec<char> = new.chars().collect();
    let ot = tokens(old);
    let nt = tokens(new);
    let os: Vec<&[char]> = ot.iter().map(|r| &oc[r.clone()]).collect();
    let ns: Vec<&[char]> = nt.iter().map(|r| &nc[r.clone()]).collect();
    let changes = diff_slices(&os, &ns);
    let span = |tokens: &[Range<usize>], r: Range<usize>| -> Option<Range<usize>> {
        (!r.is_empty()).then(|| tokens[r.start].start..tokens[r.end - 1].end)
    };
    let mut left: Vec<Range<usize>> = Vec::new();
    let mut right: Vec<Range<usize>> = Vec::new();
    let add = |v: &mut Vec<Range<usize>>, r: Range<usize>| {
        if let Some(last) = v.last_mut() {
            if r.start <= last.end {
                last.end = last.end.max(r.end);
                return;
            }
        }
        v.push(r);
    };
    for c in changes {
        if let Some(r) = span(&ot, c.old) {
            add(&mut left, r);
        }
        if let Some(r) = span(&nt, c.new) {
            add(&mut right, r);
        }
    }
    (left, right)
}
