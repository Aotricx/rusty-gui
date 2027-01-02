//! RFC 1950/1951 decoding with a limit derived from the PNG scanline sizes.
use super::{
    ImageError::{Invalid, TooLarge},
    Result,
};

struct Bits<'a> {
    bytes: &'a [u8],
    pos: usize,
}
impl Bits<'_> {
    /// The next bits without consuming them, at least 25; zeros past the end.
    fn peek(&self) -> u32 {
        let at = self.pos / 8;
        let mut word = [0; 4];
        if let Some(tail) = self.bytes.get(at..) {
            let n = tail.len().min(4);
            word[..n].copy_from_slice(&tail[..n]);
        }
        u32::from_le_bytes(word) >> (self.pos % 8)
    }
    fn skip(&mut self, count: usize) -> Result<()> {
        if count > (self.bytes.len() * 8).saturating_sub(self.pos) {
            return Err(Invalid);
        }
        self.pos += count;
        Ok(())
    }
    /// Reads at most 16 bits.
    fn take(&mut self, count: usize) -> Result<usize> {
        let n = self.peek() & ((1u32 << count) - 1);
        self.skip(count)?;
        Ok(n as usize)
    }
}

/// Codes this short are decoded by one table lookup.
const TABLE_BITS: usize = 9;

// Canonical codes of each length form a consecutive range, ordered by symbol.
struct Tree {
    counts: [usize; 16],
    symbols: Vec<usize>,
    /// Indexed by the next `TABLE_BITS` input bits: `symbol << 4 | length`, or zero.
    table: [u16; 1 << TABLE_BITS],
}
impl Tree {
    fn new(lengths: &[usize], allow_single: bool) -> Result<Self> {
        let mut counts = [0; 16];
        for &len in lengths {
            if len != 0 {
                *counts.get_mut(len).ok_or(Invalid)? += 1;
            }
        }
        let mut free = 1usize;
        let mut offset = [0; 16];
        for len in 1..=15 {
            free = (free * 2).checked_sub(counts[len]).ok_or(Invalid)?;
            offset[len] = offset[len - 1] + counts[len - 1];
        }
        let total = offset[15] + counts[15];
        if free != 0 && !(allow_single && total == 1 && counts[1] == 1) {
            return Err(Invalid);
        }
        let mut symbols = vec![0; total];
        for (symbol, &len) in lengths.iter().enumerate() {
            if len > 0 {
                symbols[offset[len]] = symbol;
                offset[len] += 1;
            }
        }
        let mut table = [0; 1 << TABLE_BITS];
        let (mut code, mut index) = (0usize, 0usize);
        for (len, &count) in counts.iter().enumerate().take(TABLE_BITS + 1).skip(1) {
            for &symbol in symbols.iter().skip(index).take(count) {
                // Codes arrive most significant bit first, the input least significant first.
                let mut at = code.reverse_bits() >> (usize::BITS as usize - len);
                while at < table.len() {
                    table[at] = (symbol << 4 | len) as u16;
                    at += 1 << len;
                }
                code += 1;
            }
            index += count;
            code <<= 1;
        }
        Ok(Self {
            counts,
            symbols,
            table,
        })
    }
    fn read(&self, bits: &mut Bits<'_>) -> Result<usize> {
        let entry = usize::from(self.table[bits.peek() as usize & ((1 << TABLE_BITS) - 1)]);
        if entry != 0 {
            bits.skip(entry & 15)?;
            return Ok(entry >> 4);
        }
        let (mut index, mut code) = (0, 0);
        for &count in &self.counts[1..] {
            code = code * 2 + bits.take(1)?;
            if code < count {
                return Ok(self.symbols[index + code]);
            }
            code -= count;
            index += count;
        }
        Err(Invalid)
    }
}

fn fixed() -> Result<(Tree, Option<Tree>)> {
    let mut widths = [8; 288];
    widths[144..256].fill(9);
    widths[256..280].fill(7);
    Ok((
        Tree::new(&widths, false)?,
        Some(Tree::new(&[5; 32], false)?),
    ))
}
fn dynamic(bits: &mut Bits<'_>) -> Result<(Tree, Option<Tree>)> {
    let nl = 257 + bits.take(5)?;
    let nd = 1 + bits.take(5)?;
    let nc = 4 + bits.take(4)?;
    if nl > 286 || nd > 30 {
        return Err(Invalid);
    }
    let order = [
        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
    ];
    let mut widths = [0; 19];
    for &i in &order[..nc] {
        widths[i] = bits.take(3)?;
    }
    let codes = Tree::new(&widths, false)?;
    let mut lengths = Vec::with_capacity(nl + nd);
    while lengths.len() < nl + nd {
        let (width, repeat) = match codes.read(bits)? {
            16 => (*lengths.last().ok_or(Invalid)?, 3 + bits.take(2)?),
            17 => (0, 3 + bits.take(3)?),
            18 => (0, 11 + bits.take(7)?),
            w => (w, 1),
        };
        if lengths.len() + repeat > nl + nd {
            return Err(Invalid);
        }
        lengths.resize(lengths.len() + repeat, width);
    }
    if lengths[256] == 0 {
        return Err(Invalid);
    }
    let dist = if lengths[nl..] == [0] {
        None
    } else {
        Some(Tree::new(&lengths[nl..], true)?)
    };
    Ok((Tree::new(&lengths[..nl], true)?, dist))
}

fn compressed(
    bits: &mut Bits<'_>,
    trees: &(Tree, Option<Tree>),
    out: &mut Vec<u8>,
    limit: usize,
    window: usize,
) -> Result<()> {
    const BASE: [usize; 29] = [
        3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115,
        131, 163, 195, 227, 258,
    ];
    loop {
        match trees.0.read(bits)? {
            v @ 0..=255 => {
                if out.len() == limit {
                    return Err(TooLarge);
                }
                out.push(v as u8);
            }
            256 => return Ok(()),
            v @ 257..=285 => {
                let i = v - 257;
                let extra = if i == 28 {
                    0
                } else {
                    (i / 4).saturating_sub(1)
                };
                let len = BASE[i] + bits.take(extra)?;
                if len > limit - out.len() {
                    return Err(TooLarge);
                }
                let d = trees.1.as_ref().ok_or(Invalid)?.read(bits)?;
                if d > 29 {
                    return Err(Invalid);
                }
                let distance = if d < 4 {
                    d + 1
                } else {
                    let extra = d / 2 - 1;
                    1 + ((2 + d % 2) << extra) + bits.take(extra)?
                };
                if distance > window || distance > out.len() {
                    return Err(Invalid);
                }
                let start = out.len() - distance;
                if distance >= len {
                    out.extend_from_within(start..start + len);
                } else {
                    // Short distances intentionally overlap the newly appended bytes.
                    for at in start..start + len {
                        out.push(out[at]);
                    }
                }
            }
            _ => return Err(Invalid),
        }
    }
}
/// The blocks from here to the last one.
fn blocks(bits: &mut Bits<'_>, out: &mut Vec<u8>, limit: usize, window: usize) -> Result<()> {
    let fixed = fixed()?;
    // Bound tiny empty blocks independently of output size.
    let mut remaining = 65536 + limit / 16;
    loop {
        if remaining == 0 {
            return Err(TooLarge);
        }
        remaining -= 1;
        let last = bits.take(1)?;
        match bits.take(2)? {
            0 => {
                bits.pos = bits.pos.next_multiple_of(8);
                let n = bits.take(16)?;
                if n ^ bits.take(16)? != 65535 {
                    return Err(Invalid);
                }
                if n > limit - out.len() {
                    return Err(TooLarge);
                }
                let start = bits.pos / 8;
                out.extend_from_slice(bits.bytes.get(start..start + n).ok_or(Invalid)?);
                bits.pos += 8 * n;
            }
            1 => compressed(bits, &fixed, out, limit, window)?,
            2 => {
                let trees = dynamic(bits)?;
                compressed(bits, &trees, out, limit, window)?;
            }
            _ => return Err(Invalid),
        }
        if last == 1 {
            return Ok(());
        }
    }
}

/// As much as can be read of a stream that may be cut off, have a wrong checksum or have no
/// header, and whose size nobody knows.
pub(crate) fn inflate_open(input: &[u8], limit: usize) -> Option<Vec<u8>> {
    let header = input.len() >= 2
        && input[0] & 15 == 8
        && u16::from_be_bytes([input[0], input[1]]) % 31 == 0;
    let mut bits = Bits {
        bytes: if header { &input[2..] } else { input },
        pos: 0,
    };
    let mut out = Vec::new();
    // What was read before a fault is worth having.
    match blocks(&mut bits, &mut out, limit, 1 << 15) {
        Err(TooLarge) => None,
        _ => Some(out),
    }
}

pub(super) fn inflate(input: &[u8], limit: usize) -> Result<Vec<u8>> {
    if input.len() < 6
        || input[0] & 15 != 8
        || input[0] >> 4 > 7
        || input[1] & 32 != 0
        || u16::from_be_bytes([input[0], input[1]]) % 31 != 0
    {
        return Err(Invalid);
    }
    let window = 1usize << ((input[0] >> 4) + 8);
    let (data, check) = input.split_at(input.len() - 4);
    let mut bits = Bits {
        bytes: &data[2..],
        pos: 0,
    };
    let mut out = super::buffer(limit)?;
    blocks(&mut bits, &mut out, limit, window)?;
    if bits.pos.div_ceil(8) != bits.bytes.len()
        || out.len() != limit
        || crate::png::adler32(&out).to_be_bytes() != check
    {
        return Err(Invalid);
    }
    Ok(out)
}
