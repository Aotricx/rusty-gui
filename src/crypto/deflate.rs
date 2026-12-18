//! DEFLATE (RFC 1951), gzip (RFC 1952) and zlib (RFC 1950) containers.
//!
//! * [`inflate`] decodes stored, fixed-Huffman and dynamic-Huffman blocks, rejects
//!   over-subscribed or invalid codes, distances reaching before the start of the output,
//!   and enforces a caller-chosen output cap *while decoding* so a decompression bomb
//!   is refused before memory is spent.
//! * [`deflate`] is a small greedy LZ77 + fixed-Huffman encoder (hash chains, 32 KiB
//!   window). It is not tuned for ratio; it falls back to stored blocks when
//!   compression would expand the data. Its output is valid input for any inflater.
//!
//! Everything here handles public data and is variable time.

use super::CryptoError;

type Result<T> = std::result::Result<T, CryptoError>;

fn bad(why: &'static str) -> CryptoError {
    CryptoError::InvalidCompressedData(why)
}

const LEN_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LEN_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DIST_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DIST_EXTRA: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];

struct Bits<'a> {
    data: &'a [u8],
    pos: usize,
    buf: u32,
    cnt: u32,
}

impl Bits<'_> {
    fn take(&mut self, n: u32) -> Result<u32> {
        while self.cnt < n {
            let byte = *self
                .data
                .get(self.pos)
                .ok_or_else(|| bad("unexpected end of input"))?;
            self.pos += 1;
            self.buf |= u32::from(byte) << self.cnt;
            self.cnt += 8;
        }
        let v = self.buf & ((1u32 << n) - 1);
        self.buf >>= n;
        self.cnt -= n;
        Ok(v)
    }
}

struct Huffman {
    count: [u16; 16],
    symbol: Vec<u16>,
}

impl Huffman {
    /// Builds a canonical decoder. Returns the decoder and whether the code is incomplete.
    fn new(lengths: &[u8]) -> Result<(Self, bool)> {
        let mut count = [0u16; 16];
        for &l in lengths {
            count[usize::from(l)] += 1;
        }
        let mut left = 1i32;
        for &c in &count[1..] {
            left = (left << 1) - i32::from(c);
            if left < 0 {
                return Err(bad("over-subscribed Huffman code"));
            }
        }
        let mut offs = [0u16; 16];
        for l in 1..15 {
            offs[l + 1] = offs[l] + count[l];
        }
        let mut symbol = vec![0u16; lengths.len()];
        for (sym, &l) in lengths.iter().enumerate() {
            if l != 0 {
                symbol[usize::from(offs[usize::from(l)])] = sym as u16;
                offs[usize::from(l)] += 1;
            }
        }
        Ok((Self { count, symbol }, left > 0))
    }

    fn decode(&self, bits: &mut Bits<'_>) -> Result<u16> {
        let (mut code, mut first, mut index) = (0i32, 0i32, 0i32);
        for len in 1..16 {
            code |= bits.take(1)? as i32;
            let count = i32::from(self.count[len]);
            if code - count < first {
                return self
                    .symbol
                    .get((index + (code - first)) as usize)
                    .copied()
                    .ok_or_else(|| bad("bad Huffman symbol"));
            }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        Err(bad("invalid Huffman code"))
    }
}

fn inflate_codes(
    bits: &mut Bits<'_>,
    out: &mut Vec<u8>,
    max: usize,
    lit: &Huffman,
    dist: &Huffman,
) -> Result<()> {
    loop {
        let sym = usize::from(lit.decode(bits)?);
        match sym {
            0..=255 => {
                if out.len() >= max {
                    return Err(CryptoError::OutputLimit);
                }
                out.push(sym as u8);
            }
            256 => return Ok(()),
            257..=285 => {
                let i = sym - 257;
                let len = usize::from(LEN_BASE[i]) + bits.take(u32::from(LEN_EXTRA[i]))? as usize;
                let ds = usize::from(dist.decode(bits)?);
                if ds >= 30 {
                    return Err(bad("invalid distance symbol"));
                }
                let d = usize::from(DIST_BASE[ds]) + bits.take(u32::from(DIST_EXTRA[ds]))? as usize;
                if d > out.len() {
                    return Err(bad("distance too far back"));
                }
                if out.len() + len > max {
                    return Err(CryptoError::OutputLimit);
                }
                let start = out.len() - d;
                for k in 0..len {
                    let b = out[start + k];
                    out.push(b);
                }
            }
            _ => return Err(bad("invalid length symbol")),
        }
    }
}

fn fixed_tables() -> Result<(Huffman, Huffman)> {
    let mut l = [8u8; 288];
    l[144..256].fill(9);
    l[256..280].fill(7);
    Ok((Huffman::new(&l)?.0, Huffman::new(&[5u8; 32])?.0))
}

fn dynamic_tables(bits: &mut Bits<'_>) -> Result<(Huffman, Huffman)> {
    const ORDER: [usize; 19] = [
        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
    ];
    let nlen = bits.take(5)? as usize + 257;
    let ndist = bits.take(5)? as usize + 1;
    let ncode = bits.take(4)? as usize + 4;
    if nlen > 286 || ndist > 30 {
        return Err(bad("too many length or distance codes"));
    }
    let mut cl = [0u8; 19];
    for &o in ORDER.iter().take(ncode) {
        cl[o] = bits.take(3)? as u8;
    }
    let (clcode, incomplete) = Huffman::new(&cl)?;
    if incomplete {
        return Err(bad("incomplete code-length code"));
    }
    let mut lengths = [0u8; 316];
    let mut i = 0;
    while i < nlen + ndist {
        let sym = clcode.decode(bits)?;
        if sym < 16 {
            lengths[i] = sym as u8;
            i += 1;
            continue;
        }
        let (value, rep) = match sym {
            16 => {
                if i == 0 {
                    return Err(bad("repeat with no previous length"));
                }
                (lengths[i - 1], 3 + bits.take(2)? as usize)
            }
            17 => (0, 3 + bits.take(3)? as usize),
            _ => (0, 11 + bits.take(7)? as usize),
        };
        if i + rep > nlen + ndist {
            return Err(bad("too many code lengths"));
        }
        lengths[i..i + rep].fill(value);
        i += rep;
    }
    if lengths[256] == 0 {
        return Err(bad("missing end-of-block code"));
    }
    let (lit, lit_incomplete) = Huffman::new(&lengths[..nlen])?;
    if lit_incomplete && nlen != usize::from(lit.count[0]) + usize::from(lit.count[1]) {
        return Err(bad("incomplete literal/length code"));
    }
    let (dist, dist_incomplete) = Huffman::new(&lengths[nlen..nlen + ndist])?;
    if dist_incomplete && ndist != usize::from(dist.count[0]) + usize::from(dist.count[1]) {
        return Err(bad("incomplete distance code"));
    }
    Ok((lit, dist))
}

/// Decodes the stream and returns the output and the number of input bytes consumed.
fn inflate_prefix(input: &[u8], max_output: usize) -> Result<(Vec<u8>, usize)> {
    let mut bits = Bits {
        data: input,
        pos: 0,
        buf: 0,
        cnt: 0,
    };
    let mut out = Vec::new();
    loop {
        let last = bits.take(1)?;
        match bits.take(2)? {
            0 => {
                bits.buf = 0;
                bits.cnt = 0;
                let p = bits.pos;
                let head = input
                    .get(p..p + 4)
                    .ok_or_else(|| bad("truncated stored block"))?;
                let len = usize::from(u16::from_le_bytes([head[0], head[1]]));
                let nlen = u16::from_le_bytes([head[2], head[3]]);
                if nlen != !(len as u16) {
                    return Err(bad("stored block length mismatch"));
                }
                let body = input
                    .get(p + 4..p + 4 + len)
                    .ok_or_else(|| bad("truncated stored block"))?;
                if out.len() + len > max_output {
                    return Err(CryptoError::OutputLimit);
                }
                out.extend_from_slice(body);
                bits.pos = p + 4 + len;
            }
            1 => {
                let (lit, dist) = fixed_tables()?;
                inflate_codes(&mut bits, &mut out, max_output, &lit, &dist)?;
            }
            2 => {
                let (lit, dist) = dynamic_tables(&mut bits)?;
                inflate_codes(&mut bits, &mut out, max_output, &lit, &dist)?;
            }
            _ => return Err(bad("reserved block type")),
        }
        if last == 1 {
            return Ok((out, bits.pos));
        }
    }
}

/// Decodes a raw DEFLATE stream (no zlib or gzip wrapper). Bytes after the final block
/// are ignored.
///
/// # Errors
/// [`CryptoError::InvalidCompressedData`] for malformed input and
/// [`CryptoError::OutputLimit`] when the output would exceed `max_output` bytes.
pub fn inflate(input: &[u8], max_output: usize) -> Result<Vec<u8>> {
    inflate_prefix(input, max_output).map(|(out, _)| out)
}

/// CRC-32 (IEEE 802.3), as used by gzip.
pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb8_8320 & 0u32.wrapping_sub(crc & 1));
        }
    }
    !crc
}

/// Adler-32, as used by zlib.
pub fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for chunk in data.chunks(5552) {
        for &x in chunk {
            a += u32::from(x);
            b += a;
        }
        a %= 65521;
        b %= 65521;
    }
    (b << 16) | a
}

/// Decodes a single-member gzip file, verifying the CRC-32 and size trailer.
///
/// # Errors
/// As [`inflate`], plus [`CryptoError::InvalidCompressedData`] for a bad header, trailer
/// mismatch or trailing bytes.
pub fn gzip_decode(input: &[u8], max_output: usize) -> Result<Vec<u8>> {
    if input.len() < 18 || input[0] != 0x1f || input[1] != 0x8b || input[2] != 8 {
        return Err(bad("not a gzip stream"));
    }
    let flags = input[3];
    if flags & 0xe0 != 0 {
        return Err(bad("reserved gzip flags"));
    }
    let mut p = 10;
    if flags & 4 != 0 {
        let x = input
            .get(p..p + 2)
            .ok_or_else(|| bad("truncated gzip header"))?;
        p += 2 + usize::from(u16::from_le_bytes([x[0], x[1]]));
    }
    for flag in [8u8, 16] {
        if flags & flag != 0 {
            let rest = input.get(p..).ok_or_else(|| bad("truncated gzip header"))?;
            let end = rest
                .iter()
                .position(|&b| b == 0)
                .ok_or_else(|| bad("truncated header"))?;
            p += end + 1;
        }
    }
    if flags & 2 != 0 {
        p += 2;
    }
    let body = input.get(p..).ok_or_else(|| bad("truncated gzip header"))?;
    let (out, used) = inflate_prefix(body, max_output)?;
    let trailer = body
        .get(used..)
        .ok_or_else(|| bad("truncated gzip trailer"))?;
    if trailer.len() != 8 {
        return Err(bad("bad gzip trailer length"));
    }
    let crc = u32::from_le_bytes([trailer[0], trailer[1], trailer[2], trailer[3]]);
    let size = u32::from_le_bytes([trailer[4], trailer[5], trailer[6], trailer[7]]);
    if crc != crc32(&out) || size != out.len() as u32 {
        return Err(bad("gzip checksum mismatch"));
    }
    Ok(out)
}

/// Decodes a zlib stream (RFC 1950, no preset dictionary), verifying Adler-32.
///
/// # Errors
/// As [`gzip_decode`].
pub fn zlib_decode(input: &[u8], max_output: usize) -> Result<Vec<u8>> {
    if input.len() < 6 {
        return Err(bad("not a zlib stream"));
    }
    let (cmf, flg) = (input[0], input[1]);
    if cmf & 15 != 8 || cmf >> 4 > 7 || (u16::from(cmf) * 256 + u16::from(flg)) % 31 != 0 {
        return Err(bad("bad zlib header"));
    }
    if flg & 0x20 != 0 {
        return Err(bad("zlib preset dictionary unsupported"));
    }
    let body = &input[2..];
    let (out, used) = inflate_prefix(body, max_output)?;
    let trailer = body
        .get(used..)
        .ok_or_else(|| bad("truncated zlib trailer"))?;
    if trailer.len() != 4
        || u32::from_be_bytes([trailer[0], trailer[1], trailer[2], trailer[3]]) != adler32(&out)
    {
        return Err(bad("zlib checksum mismatch"));
    }
    Ok(out)
}

struct BitWriter {
    out: Vec<u8>,
    buf: u64,
    cnt: u32,
}

impl BitWriter {
    fn put(&mut self, value: u32, n: u32) {
        self.buf |= u64::from(value) << self.cnt;
        self.cnt += n;
        while self.cnt >= 8 {
            self.out.push(self.buf as u8);
            self.buf >>= 8;
            self.cnt -= 8;
        }
    }

    /// Writes a Huffman code, most significant bit first.
    fn code(&mut self, code: u32, len: u32) {
        self.put(code.reverse_bits() >> (32 - len), len);
    }

    fn finish(mut self) -> Vec<u8> {
        if self.cnt > 0 {
            self.out.push(self.buf as u8);
        }
        self.out
    }

    fn literal(&mut self, sym: u32) {
        match sym {
            0..=143 => self.code(0x30 + sym, 8),
            144..=255 => self.code(0x190 + sym - 144, 9),
            256..=279 => self.code(sym - 256, 7),
            _ => self.code(0xc0 + sym - 280, 8),
        }
    }
}

fn find_slot(table: &[u16], value: usize) -> usize {
    let mut slot = 0;
    for (i, &b) in table.iter().enumerate() {
        if usize::from(b) <= value {
            slot = i;
        }
    }
    slot
}

fn hash3(d: &[u8], i: usize) -> usize {
    let v = (u32::from(d[i]) << 16) | (u32::from(d[i + 1]) << 8) | u32::from(d[i + 2]);
    (v.wrapping_mul(0x9e37_79b1) >> 17) as usize
}

fn compress_fixed(input: &[u8]) -> Vec<u8> {
    const WINDOW: usize = 32768;
    const NIL: usize = usize::MAX;
    let mut w = BitWriter {
        out: Vec::new(),
        buf: 0,
        cnt: 0,
    };
    w.put(1, 1);
    w.put(1, 2);
    let mut head = vec![NIL; 1 << 15];
    let mut prev = vec![NIL; WINDOW];
    let n = input.len();
    let mut i = 0;
    while i < n {
        let mut best_len = 0;
        let mut best_dist = 0;
        if i + 3 <= n {
            let h = hash3(input, i);
            let mut cand = head[h];
            let mut tries = 32;
            while cand != NIL && i - cand <= WINDOW && tries > 0 {
                let max = (n - i).min(258);
                let mut l = 0;
                while l < max && input[cand + l] == input[i + l] {
                    l += 1;
                }
                if l > best_len {
                    best_len = l;
                    best_dist = i - cand;
                    if l == max {
                        break;
                    }
                }
                let next = prev[cand % WINDOW];
                if next != NIL && next >= cand {
                    break;
                }
                cand = next;
                tries -= 1;
            }
        }
        let step = if best_len >= 3 {
            let ls = find_slot(&LEN_BASE, best_len);
            w.literal(257 + ls as u32);
            w.put(
                (best_len - usize::from(LEN_BASE[ls])) as u32,
                u32::from(LEN_EXTRA[ls]),
            );
            let ds = find_slot(&DIST_BASE, best_dist);
            w.code(ds as u32, 5);
            w.put(
                (best_dist - usize::from(DIST_BASE[ds])) as u32,
                u32::from(DIST_EXTRA[ds]),
            );
            best_len
        } else {
            w.literal(u32::from(input[i]));
            1
        };
        for j in i..i + step {
            if j + 3 <= n {
                let h = hash3(input, j);
                prev[j % WINDOW] = head[h];
                head[h] = j;
            }
        }
        i += step;
    }
    w.literal(256);
    w.finish()
}

fn stored_blocks(input: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(input.len() + 5 * (input.len() / 65535 + 1));
    let mut chunks = input.chunks(65535).peekable();
    if chunks.peek().is_none() {
        out.extend_from_slice(&[1, 0, 0, 0xff, 0xff]);
    }
    while let Some(chunk) = chunks.next() {
        out.push(u8::from(chunks.peek().is_none()));
        let len = chunk.len() as u16;
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&(!len).to_le_bytes());
        out.extend_from_slice(chunk);
    }
    out
}

/// Compresses `input` to a raw DEFLATE stream (greedy LZ77, fixed Huffman, stored
/// fallback).
pub fn deflate(input: &[u8]) -> Vec<u8> {
    let packed = compress_fixed(input);
    let stored_len = input.len() + 5 * (input.len() / 65535 + 1);
    if packed.len() <= stored_len {
        packed
    } else {
        stored_blocks(input)
    }
}

/// Wraps [`deflate`] output in a gzip container (no name, no mtime, OS unknown).
pub fn gzip_encode(input: &[u8]) -> Vec<u8> {
    let mut out = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 0xff];
    out.extend_from_slice(&deflate(input));
    out.extend_from_slice(&crc32(input).to_le_bytes());
    out.extend_from_slice(&(input.len() as u32).to_le_bytes());
    out
}

/// Wraps [`deflate`] output in a zlib container.
pub fn zlib_encode(input: &[u8]) -> Vec<u8> {
    let mut out = vec![0x78, 0x01];
    out.extend_from_slice(&deflate(input));
    out.extend_from_slice(&adler32(input).to_be_bytes());
    out
}
