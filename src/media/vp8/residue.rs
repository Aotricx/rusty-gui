//! What is added to a guess: numbers for the waves in a square of 4 pixels.
use super::coder::Bools;

const BAND: [u8; 16] = [0, 1, 2, 3, 6, 4, 5, 6, 6, 6, 6, 6, 6, 6, 6, 7];
const ORDER: [u8; 16] = [0, 1, 4, 8, 5, 2, 3, 6, 9, 12, 13, 10, 7, 11, 14, 15];
/// The bits of a large number, behind what it is at least.
const LARGE: [(i32, &[u8]); 4] = [
    (11, &[173, 148, 140]),
    (19, &[176, 155, 140, 135]),
    (35, &[180, 157, 141, 134, 130]),
    (67, &[254, 254, 243, 230, 196, 177, 153, 140, 133, 130, 129]),
];

/// Reads a square from its number `first` on, and says where it ends. `around` is how many of the
/// squares above and to the left have anything.
pub(super) fn read(
    bits: &mut Bools<'_>,
    odds: &[[[u8; 11]; 3]; 8],
    around: usize,
    first: usize,
    steps: [i32; 2],
    out: &mut [i16; 16],
) -> usize {
    let mut at = first;
    let mut before = around;
    while at < 16 {
        let mut p = &odds[usize::from(BAND[at])][before];
        if !bits.get(p[0]) {
            return at;
        }
        while !bits.get(p[1]) {
            at += 1;
            if at == 16 {
                return 16;
            }
            p = &odds[usize::from(BAND[at])][0];
        }
        let mut bit = |odds| i32::from(bits.get(odds));
        let v = if bit(p[2]) == 0 {
            1
        } else if bit(p[3]) == 0 {
            if bit(p[4]) == 0 { 2 } else { 3 + bit(p[5]) }
        } else if bit(p[6]) == 0 {
            if bit(p[7]) == 0 {
                5 + bit(159)
            } else {
                7 + 2 * bit(165) + bit(145)
            }
        } else {
            let high = bit(p[8]) as usize;
            let (least, more) = LARGE[2 * high + bit(p[9 + high]) as usize];
            least + more.iter().fold(0, |v, odds| v << 1 | bit(*odds))
        };
        before = if v == 1 { 1 } else { 2 };
        let v = if bit(128) == 1 { -v } else { v };
        // As in other decoders, numbers no honest file has are cut to 16 bits.
        out[usize::from(ORDER[at])] = (v * steps[usize::from(at > 0)]) as i16;
        at += 1;
    }
    16
}

/// The first numbers of sixteen squares, which are coded as one more square.
pub(super) fn firsts(from: &[i16; 16]) -> [i16; 16] {
    let turn = |v: [i32; 4]| {
        let (a, b, c, d) = (v[0] + v[3], v[1] + v[2], v[1] - v[2], v[0] - v[3]);
        [a + b, c + d, a - b, d - c]
    };
    let mut half = [0_i32; 16];
    for i in 0..4 {
        let column = turn(std::array::from_fn(|j| i32::from(from[i + 4 * j])));
        for (j, v) in column.into_iter().enumerate() {
            half[i + 4 * j] = v;
        }
    }
    let mut out = [0; 16];
    for (from, to) in half.chunks_exact(4).zip(out.chunks_exact_mut(4)) {
        let row = turn([from[0], from[1], from[2], from[3]]);
        for (to, v) in to.iter_mut().zip(row) {
            *to = ((v + 3) >> 3) as i16;
        }
    }
    out
}

/// Adds the waves to the 4 by 4 pixels at `at`.
pub(super) fn add(waves: &[i16; 16], plane: &mut [u8], at: usize, stride: usize) {
    if waves[1..].iter().all(|v| *v == 0) {
        let v = (i32::from(waves[0]) + 4) >> 3;
        for row in 0..4 {
            for p in &mut plane[at + row * stride..][..4] {
                *p = (i32::from(*p) + v).clamp(0, 255) as u8;
            }
        }
        return;
    }
    let turn = |v: [i32; 4]| {
        let sine = |v: i32| (v * 35468) >> 16;
        let cosine = |v: i32| v + ((v * 20091) >> 16);
        let (a, b) = (v[0] + v[2], v[0] - v[2]);
        let (c, d) = (sine(v[1]) - cosine(v[3]), cosine(v[1]) + sine(v[3]));
        [a + d, b + c, b - c, a - d]
    };
    let mut half = [0_i16; 16];
    for i in 0..4 {
        let column = turn(std::array::from_fn(|j| i32::from(waves[i + 4 * j])));
        for (j, v) in column.into_iter().enumerate() {
            half[i + 4 * j] = v as i16;
        }
    }
    for (row, v) in half.chunks_exact(4).enumerate() {
        let v = turn(std::array::from_fn(|i| i32::from(v[i])));
        for (p, v) in plane[at + row * stride..][..4].iter_mut().zip(v) {
            *p = (i32::from(*p) + ((v + 4) >> 3)).clamp(0, 255) as u8;
        }
    }
}
