//! Undoing what makes the streams of a file small.
use super::file::File;
use super::object::{Dict, Object, Stream, is_space};
use crate::image::inflate_open;

/// The most bytes one stream may become. A small file can claim to hold gigabytes.
pub(super) const MAX_OUTPUT: usize = 1 << 28;

/// What a stream still is once the simple filters are undone.
#[derive(Clone, Debug)]
pub(super) enum Coded {
    Plain,
    Jpeg,
    Jpeg2000,
    Fax(Dict),
    /// Scanned pages, with symbols that several streams share.
    Jbig2(Dict),
}

pub(super) fn undo(file: &File, stream: &Stream) -> (Vec<u8>, Coded) {
    if file.budget.exhausted() {
        return (Vec::new(), Coded::Plain);
    }
    let mut data = file.raw(stream);
    let get = |long: &str, short: &str| {
        let v = file.entry(&stream.dict, long);
        if v.is_null() {
            file.entry(&stream.dict, short)
        } else {
            v
        }
    };
    let many = |v: Object| match v {
        Object::List(list) => list.iter().map(|v| file.get(v)).collect(),
        Object::Null => Vec::new(),
        one => vec![one],
    };
    let filters = many(get("Filter", "F"));
    let options = many(get("DecodeParms", "DP"));
    for (n, filter) in filters.iter().enumerate() {
        if file.budget.exhausted() {
            return (Vec::new(), Coded::Plain);
        }
        let options = options.get(n).and_then(Object::dict);
        let whole = |key: &str, otherwise: i64| {
            options
                .and_then(|d| file.entry(d, key).int())
                .unwrap_or(otherwise)
        };
        data = match filter.name().unwrap_or_default() {
            "FlateDecode" | "Fl" | "LZWDecode" | "LZW" => {
                let early = whole("EarlyChange", 1) != 0;
                let expanded = file.budget.expand(|limit| match filter.name() {
                    Some("FlateDecode" | "Fl") => inflate_open(&data, limit),
                    _ => lzw(&data, early, limit),
                });
                if file.budget.exhausted() {
                    return (Vec::new(), Coded::Plain);
                }
                predicted(expanded, whole, |n| file.budget.spend(n))
            }
            "ASCIIHexDecode" | "AHx" => {
                if !file.budget.spend(data.len() + data.len().div_ceil(2)) {
                    return (Vec::new(), Coded::Plain);
                }
                ascii_hex(&data)
            }
            "ASCII85Decode" | "A85" => {
                if !file.budget.spend(data.len().saturating_mul(4)) {
                    return (Vec::new(), Coded::Plain);
                }
                ascii85(&data)
            }
            "RunLengthDecode" | "RL" => file.budget.expand(|limit| run_length(&data, limit)),
            "DCTDecode" | "DCT" => return (data, Coded::Jpeg),
            "JPXDecode" => return (data, Coded::Jpeg2000),
            "CCITTFaxDecode" | "CCF" => {
                return (data, Coded::Fax(options.cloned().unwrap_or_default()));
            }
            "JBIG2Decode" => return (data, Coded::Jbig2(options.cloned().unwrap_or_default())),
            _ => data,
        };
        if data.len() > file.budget.limits.stream_bytes {
            file.budget.fail();
            return (Vec::new(), Coded::Plain);
        }
    }
    (data, Coded::Plain)
}

fn ascii_hex(data: &[u8]) -> Vec<u8> {
    let digits = data.iter().take_while(|b| **b != b'>');
    let digits: Vec<u8> = digits
        .filter_map(|b| (*b as char).to_digit(16).map(|v| v as u8))
        .collect();
    digits
        .chunks(2)
        .map(|c| c[0] << 4 | c.get(1).copied().unwrap_or(0))
        .collect()
}

fn ascii85(data: &[u8]) -> Vec<u8> {
    let data = data.strip_prefix(b"<~").unwrap_or(data);
    let mut out = Vec::with_capacity(data.len() / 5 * 4);
    let mut group = Vec::with_capacity(5);
    let mut write = |group: &mut Vec<u32>| {
        let len = group.len();
        if len > 1 {
            group.resize(5, 84);
            let v = group
                .iter()
                .fold(0u32, |v, d| v.wrapping_mul(85).wrapping_add(*d));
            out.extend_from_slice(&v.to_be_bytes()[..len - 1]);
        }
        group.clear();
    };
    for b in data {
        match b {
            b'~' => break,
            b'z' if group.is_empty() => {
                group.resize(5, 0);
                write(&mut group);
            }
            b'!'..=b'u' => {
                group.push(u32::from(b - b'!'));
                if group.len() == 5 {
                    write(&mut group);
                }
            }
            b if is_space(*b) => {}
            _ => {}
        }
    }
    write(&mut group);
    out
}

fn run_length(data: &[u8], limit: usize) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(&n) = data.get(at) {
        at += 1;
        match n {
            128 => break,
            0..=127 => {
                let end = (at + usize::from(n) + 1).min(data.len());
                if end - at > limit - out.len() {
                    return None;
                }
                out.extend_from_slice(&data[at..end]);
                at = end;
            }
            _ => {
                let Some(&b) = data.get(at) else { break };
                at += 1;
                let count = 257 - usize::from(n);
                if count > limit - out.len() {
                    return None;
                }
                out.resize(out.len() + count, b);
            }
        }
    }
    Some(out)
}

fn lzw(data: &[u8], early: bool, limit: usize) -> Option<Vec<u8>> {
    let mut out: Vec<u8> = Vec::new();
    // Where each longer entry stands in what was written, and its length.
    let mut table: Vec<(usize, usize)> = Vec::new();
    let (mut bits, mut held, mut at) = (0u32, 0, 0);
    let mut width = 9;
    let mut last: Option<(usize, usize)> = None;
    loop {
        while held < width {
            let Some(&b) = data.get(at) else {
                return Some(out);
            };
            at += 1;
            bits = bits << 8 | u32::from(b);
            held += 8;
        }
        held -= width;
        let code = (bits >> held) as usize & ((1 << width) - 1);
        match code {
            256 => {
                table.clear();
                width = 9;
                last = None;
                continue;
            }
            257 => return Some(out),
            _ => {}
        }
        let start = out.len();
        if let Some((from, len)) = last {
            // The entry before, longer by the first byte of this one.
            if table.len() < 4096 - 258 {
                table.push((from, len + 1));
            }
        }
        if code < 256 {
            if out.len() == limit {
                return None;
            }
            out.push(code as u8);
        } else {
            let Some(&(from, len)) = table.get(code - 258) else {
                return Some(out);
            };
            if len > limit - out.len() {
                return None;
            }
            for i in from..from + len {
                let Some(&b) = out.get(i) else {
                    return Some(out);
                };
                out.push(b);
            }
        }
        last = Some((start, out.len() - start));
        let next = table.len() + 258 + usize::from(last.is_some()) + usize::from(early);
        width = match next {
            0..=512 => 9,
            513..=1024 => 10,
            1025..=2048 => 11,
            _ => 12,
        };
    }
}

/// Undoes rows that were written as differences to their neighbours.
fn predicted(
    data: Vec<u8>,
    whole: impl Fn(&str, i64) -> i64,
    spend: impl Fn(usize) -> bool,
) -> Vec<u8> {
    let kind = whole("Predictor", 1);
    if kind < 2 {
        return data;
    }
    let small = |key: &str, otherwise: i64| whole(key, otherwise).clamp(1, 1 << 20) as usize;
    let (colors, bits) = (
        small("Colors", 1).min(64),
        small("BitsPerComponent", 8).min(16),
    );
    let row = (small("Columns", 1) * colors * bits).div_ceil(8);
    let pixel = (colors * bits).div_ceil(8);
    if kind == 2 {
        return differences(data, row, colors, bits);
    }
    if !spend(data.len() + row * 2) {
        return Vec::new();
    }
    let mut out: Vec<u8> = Vec::with_capacity(data.len());
    let mut above = vec![0; row];
    for line in data.chunks(row + 1) {
        let mut now = line[1..].to_vec();
        now.resize(row, 0);
        for i in 0..row {
            let left = if i >= pixel { now[i - pixel] } else { 0 };
            let corner = if i >= pixel { above[i - pixel] } else { 0 };
            let guess = match line[0] {
                1 => left,
                2 => above[i],
                3 => ((u16::from(left) + u16::from(above[i])) / 2) as u8,
                4 => {
                    let (a, b, c) = (i16::from(left), i16::from(above[i]), i16::from(corner));
                    let p = a + b - c;
                    let (pa, pb, pc) = ((p - a).abs(), (p - b).abs(), (p - c).abs());
                    if pa <= pb && pa <= pc {
                        left
                    } else if pb <= pc {
                        above[i]
                    } else {
                        corner
                    }
                }
                _ => 0,
            };
            now[i] = now[i].wrapping_add(guess);
        }
        out.extend_from_slice(&now[..line.len() - 1]);
        above = now;
    }
    out
}

fn differences(mut data: Vec<u8>, row: usize, colors: usize, bits: usize) -> Vec<u8> {
    for line in data.chunks_mut(row) {
        match bits {
            8 => {
                for i in colors..line.len() {
                    line[i] = line[i].wrapping_add(line[i - colors]);
                }
            }
            16 => {
                for i in (colors * 2..line.len().saturating_sub(1)).step_by(2) {
                    let get = |i: usize| u16::from_be_bytes([line[i], line[i + 1]]);
                    let v = get(i).wrapping_add(get(i - colors * 2)).to_be_bytes();
                    line[i..i + 2].copy_from_slice(&v);
                }
            }
            _ => {
                let mask = (1u8 << bits) - 1;
                let mut before = vec![0u8; colors];
                for n in 0..line.len() * 8 / bits {
                    let (at, turn) = (n * bits / 8, 8 - bits - n * bits % 8);
                    let v = (line[at] >> turn & mask).wrapping_add(before[n % colors]) & mask;
                    before[n % colors] = v;
                    line[at] = line[at] & !(mask << turn) | v << turn;
                }
            }
        }
    }
    data
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_filter_gives_back_what_was_packed() {
        assert_eq!(ascii_hex(b"48 65 6C6c 6F>rest"), b"Hello");
        assert_eq!(ascii85(b"<~87cURD]i,\"Ebo80~>"), b"Hello World!");
        assert_eq!(
            run_length(&[2, 1, 2, 3, 254, 9, 128, 7], 6),
            Some(vec![1, 2, 3, 9, 9, 9])
        );
        // The example of the format's own description.
        let packed = [0x80, 0x0b, 0x60, 0x50, 0x22, 0x0c, 0x0c, 0x85, 0x01];
        assert_eq!(
            lzw(&packed, true, 10),
            Some(vec![45, 45, 45, 45, 45, 65, 45, 45, 45, 66])
        );
        let up = predicted(
            vec![2, 1, 2, 3, 2, 1, 1, 1],
            |key, or| match key {
                "Predictor" => 12,
                "Columns" => 3,
                _ => or,
            },
            |_| true,
        );
        assert_eq!(up, [1, 2, 3, 2, 3, 4]);
    }
}
