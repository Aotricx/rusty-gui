//! Pictures as fax machines send them, which scanners still write.
use std::sync::OnceLock;

/// The codes for how long a run of white is: 0 to 63, then 64 to 1728 in steps of 64.
const WHITE: &str = "00110101 000111 0111 1000 1011 1100 1110 1111 10011 10100 00111 01000 \
001000 000011 110100 110101 101010 101011 0100111 0001100 0001000 0010111 0000011 0000100 \
0101000 0101011 0010011 0100100 0011000 00000010 00000011 00011010 00011011 00010010 00010011 \
00010100 00010101 00010110 00010111 00101000 00101001 00101010 00101011 00101100 00101101 \
00000100 00000101 00001010 00001011 01010010 01010011 01010100 01010101 00100100 00100101 \
01011000 01011001 01011010 01011011 01001010 01001011 00110010 00110011 00110100 \
11011 10010 010111 0110111 00110110 00110111 01100100 01100101 01101000 01100111 011001100 \
011001101 011010010 011010011 011010100 011010101 011010110 011010111 011011000 011011001 \
011011010 011011011 010011000 010011001 010011010 011000 010011011";
const BLACK: &str = "0000110111 010 11 10 011 0011 0010 00011 000101 000100 0000100 0000101 \
0000111 00000100 00000111 000011000 0000010111 0000011000 0000001000 00001100111 00001101000 \
00001101100 00000110111 00000101000 00000010111 00000011000 000011001010 000011001011 \
000011001100 000011001101 000001101000 000001101001 000001101010 000001101011 000011010010 \
000011010011 000011010100 000011010101 000011010110 000011010111 000001101100 000001101101 \
000011011010 000011011011 000001010100 000001010101 000001010110 000001010111 000001100100 \
000001100101 000001010010 000001010011 000000100100 000000110111 000000111000 000000100111 \
000000101000 000001011000 000001011001 000000101011 000000101100 000001011010 000001100110 \
000001100111 \
0000001111 000011001000 000011001001 000001011011 000000110011 000000110100 000000110101 \
0000001101100 0000001101101 0000001001010 0000001001011 0000001001100 0000001001101 \
0000001110010 0000001110011 0000001110100 0000001110101 0000001110110 0000001110111 \
0000001010010 0000001010011 0000001010100 0000001010101 0000001011010 0000001011011 \
0000001100100 0000001100101";
/// 1792 to 2560, for both.
const LONG: &str = "00000001000 00000001100 00000001101 000000010010 000000010011 000000010100 \
000000010101 000000010110 000000010111 000000011100 000000011101 000000011110 000000011111";

const WIDEST: usize = 13;

/// For the next bits: how many of them are a code, and the run it means.
type Table = Vec<(u8, u16)>;

fn table(codes: &str) -> Table {
    let mut out = vec![(0, 0); 1 << WIDEST];
    let own = codes.split(' ').enumerate().map(|(n, c)| {
        let run = if n < 64 { n } else { (n - 63) * 64 };
        (c, run)
    });
    let long = LONG.split(' ').enumerate();
    for (code, run) in own.chain(long.map(|(n, c)| (c, 1792 + n * 64))) {
        let first = usize::from_str_radix(code, 2).unwrap_or(0) << (WIDEST - code.len());
        for entry in &mut out[first..first + (1 << (WIDEST - code.len()))] {
            *entry = (code.len() as u8, run as u16);
        }
    }
    out
}
fn tables() -> &'static [Table; 2] {
    static TABLES: OnceLock<[Table; 2]> = OnceLock::new();
    TABLES.get_or_init(|| [table(WHITE), table(BLACK)])
}

struct Bits<'a> {
    data: &'a [u8],
    at: usize,
}
impl Bits<'_> {
    fn peek(&self, count: usize) -> usize {
        let byte = |n: usize| u32::from(self.data.get(self.at / 8 + n).copied().unwrap_or(0));
        let word = byte(0) << 24 | byte(1) << 16 | byte(2) << 8 | byte(3);
        (word << (self.at % 8) >> (32 - count)) as usize
    }
    fn is_done(&self) -> bool {
        self.at >= self.data.len() * 8
    }
    /// How long the next run of a color is.
    fn run(&mut self, black: bool) -> Option<usize> {
        let mut total = 0;
        loop {
            let (len, run) = tables()[usize::from(black)][self.peek(WIDEST)];
            if len == 0 || self.is_done() {
                return None;
            }
            self.at += usize::from(len);
            total += usize::from(run);
            if run < 64 {
                return Some(total);
            }
        }
    }
}

pub(super) struct Options {
    /// Below 0 each line builds on the one before, at 0 none does, above 0 a bit says it.
    pub kind: i64,
    pub columns: usize,
    /// 0 when nobody knows.
    pub rows: usize,
    pub aligned: bool,
}

/// The lines as the columns where the color changes, beginning with white. Also how many bytes
/// were read.
pub(super) fn lines(data: &[u8], options: &Options) -> (Vec<Vec<u32>>, usize) {
    limited_lines(data, options, |_| true)
}
pub(super) fn limited_lines(
    data: &[u8],
    options: &Options,
    spend: impl Fn(usize) -> bool,
) -> (Vec<Vec<u32>>, usize) {
    let width = options.columns;
    let mut bits = Bits { data, at: 0 };
    let mut out: Vec<Vec<u32>> = Vec::new();
    let mut before: Vec<u32> = Vec::new();
    let most = if options.rows > 0 {
        options.rows
    } else {
        1 << 17
    };
    while out.len() < most && !bits.is_done() {
        if !spend(24 + before.len() * 4) {
            break;
        }
        if options.aligned {
            bits.at = bits.at.next_multiple_of(8);
        }
        // Line ends are twelve bits with only the last one set, after any number of zeros.
        let mut ends = 0;
        let mut flat = options.kind == 0;
        loop {
            let start = bits.at;
            while bits.peek(12) == 0 && !bits.is_done() {
                bits.at += 1;
            }
            if bits.peek(12) != 1 {
                if !bits.is_done() {
                    bits.at = start;
                }
                break;
            }
            bits.at += 12;
            ends += 1;
            if options.kind > 0 {
                flat = bits.peek(1) == 1;
                bits.at += 1;
            }
        }
        if bits.is_done() || ends >= 2 {
            // Two in a row, or six, are the end of the page.
            break;
        }
        let Some(line) = line(&mut bits, width, flat, &before) else {
            // Look for the next line, and show the one before again.
            if options.kind < 0 {
                break;
            }
            while bits.peek(12) != 1 && !bits.is_done() {
                bits.at += 1;
            }
            out.push(before.clone());
            continue;
        };
        if !spend(line.len() * 4) {
            break;
        }
        out.push(line.clone());
        before = line;
    }
    if options.kind < 0 && bits.peek(24) == 0x00_1001 {
        bits.at += 24;
    }
    (out, bits.at.div_ceil(8).min(data.len()))
}

fn line(bits: &mut Bits<'_>, width: usize, flat: bool, before: &[u32]) -> Option<Vec<u32>> {
    let mut now: Vec<u32> = Vec::new();
    // The color changes with every entry, so runs of nothing count too.
    let mut at = 0usize;
    if flat {
        while at < width {
            at += bits.run(now.len() % 2 == 1)?;
            now.push(at.min(width) as u32);
        }
        return Some(now);
    }
    let mut black = false;
    let mut start = true;
    while at < width {
        // The first change above to the right that leads to the other color.
        let above = |from: usize| {
            let mut n =
                before.partition_point(|x| (*x as usize) < from || (*x as usize == from && !start));
            if (n % 2 == 1) != black {
                n += 1;
            }
            let of = |n: usize| before.get(n).map_or(width, |x| *x as usize);
            (of(n), of(n + 1))
        };
        let (one, two) = above(at);
        let mut to = |bits: &mut Bits<'_>, len: usize, by: isize| {
            bits.at += len;
            at = one.saturating_add_signed(by).clamp(at, width);
            now.push(at as u32);
            black = !black;
            start = false;
        };
        let next = bits.peek(7);
        if bits.is_done() {
            return None;
        }
        match next {
            64.. => to(bits, 1, 0),
            48..=63 => to(bits, 3, 1),
            32..=47 => to(bits, 3, -1),
            16..=31 => {
                bits.at += 3;
                for n in [black, !black] {
                    at = (at + bits.run(n)?).min(width);
                    now.push(at as u32);
                }
                start = false;
            }
            8..=15 => {
                bits.at += 4;
                at = two;
                start = false;
            }
            6..=7 => to(bits, 6, 2),
            4..=5 => to(bits, 6, -2),
            3 => to(bits, 7, 3),
            2 => to(bits, 7, -3),
            _ => return None,
        }
    }
    Some(now)
}

/// A byte for each pixel, 1 for black.
pub(super) fn pixels(lines: &[Vec<u32>], width: usize, height: usize) -> Vec<u8> {
    let mut out = vec![0; width * height];
    for (row, line) in out.chunks_exact_mut(width.max(1)).zip(lines) {
        for pair in line.chunks(2) {
            if let Some(&from) = pair.first() {
                let to = pair.get(1).map_or(width, |x| *x as usize);
                let from = (from as usize).min(to);
                row[from..to].fill(1);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(bits: &str) -> Vec<u8> {
        let bits: Vec<u8> = bits
            .bytes()
            .filter(|b| *b != b' ')
            .map(|b| b - b'0')
            .collect();
        let byte = |c: &[u8]| c.iter().enumerate().fold(0, |v, (n, b)| v | b << (7 - n));
        bits.chunks(8).map(byte).collect()
    }

    #[test]
    fn no_code_begins_with_another() {
        for codes in [WHITE, BLACK] {
            let all: Vec<&str> = codes.split(' ').chain(LONG.split(' ')).collect();
            assert_eq!(all.len(), 64 + 27 + 13);
            for (n, a) in all.iter().enumerate() {
                assert!(
                    all.iter()
                        .enumerate()
                        .all(|(m, b)| m == n || !b.starts_with(a)),
                    "{a}"
                );
            }
        }
    }

    #[test]
    fn lines_are_read_flat_and_from_the_one_above() {
        let options = |kind| Options {
            kind,
            columns: 8,
            rows: 0,
            aligned: false,
        };
        // Two white, three black, three white.
        let (flat, _) = lines(&bytes("0111 10 1000"), &options(0));
        assert_eq!(flat, [[2, 5, 8]]);
        // The same as a first line, then one a pixel to the right, then an empty one.
        let data = bytes("001 0111 10 1  011 011 1  0001 1  000000000001 000000000001");
        let (deep, _) = lines(&data, &options(-1));
        assert_eq!(deep[..2], [vec![2, 5, 8], vec![3, 6, 8]]);
        assert_eq!(
            pixels(&deep, 8, 3),
            [
                0, 0, 1, 1, 1, 0, 0, 0, 0, 0, 0, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
            ]
        );
    }
}
