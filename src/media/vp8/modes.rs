//! How each square of 16 pixels is guessed: from its neighbors, or from an earlier picture and a
//! movement.
use super::coder::Bools;
use super::tables;

/// The guess for 16 pixels, or for 4 when it is [`SMALL`].
pub(super) const DC: u8 = 0;
pub(super) const DOWN: u8 = 1;
pub(super) const ACROSS: u8 = 2;
/// Each square of 4 pixels has a guess of its own.
pub(super) const SMALL: u8 = 4;
/// One movement, which may be none.
pub(super) const MOVED: u8 = 5;
pub(super) const STILL: u8 = 6;
/// Up to sixteen movements.
pub(super) const SPLIT: u8 = 7;

const KEY_LUMA: [i8; 8] = [-4, 2, 4, 6, 0, -1, -2, -3];
const LUMA: [i8; 8] = [0, 2, 4, 6, -1, -2, -3, -4];
const CHROMA: [i8; 6] = [0, 2, -1, 4, -2, -3];
const BLOCK: [i8; 18] = [
    0, 2, -1, 4, -2, 6, 8, 12, -3, 10, -5, -6, -4, 14, -7, 16, -8, -9,
];
const SHORT: [i8; 14] = [2, 8, 4, 6, 0, -1, -2, -3, 10, 12, -4, -5, -6, -7];
/// None, that of the likeliest neighbor, of the next, a new one, several.
const MOVE: [i8; 8] = [0, 2, -1, 4, -2, 6, -3, -4];
/// As to the left, as above, none, a new one.
const PART: [i8; 6] = [0, 2, -1, 4, -2, -3];
const PARTS: [i8; 6] = [-3, 2, -2, 4, 0, -1];
const LAYOUT: [[u8; 16]; 4] = [
    [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 1, 1, 1, 1],
    [0, 0, 1, 1, 0, 0, 1, 1, 0, 0, 1, 1, 0, 0, 1, 1],
    [0, 0, 1, 1, 0, 0, 1, 1, 2, 2, 3, 3, 2, 2, 3, 3],
    [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15],
];
const COUNTS: [[u8; 4]; 6] = [
    [7, 1, 1, 143],
    [14, 18, 14, 107],
    [135, 64, 57, 68],
    [60, 56, 128, 65],
    [159, 134, 128, 34],
    [234, 188, 128, 28],
];
const NEIGHBORS: [[u8; 3]; 5] = [
    [147, 136, 18],
    [106, 145, 1],
    [179, 121, 1],
    [223, 1, 34],
    [208, 1, 1],
];

/// A movement in eighths of a pixel.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Move {
    pub x: i32,
    pub y: i32,
}

/// What is known about a square of 16 pixels.
#[derive(Clone, Copy, Default)]
pub(super) struct Square {
    pub luma: u8,
    pub chroma: u8,
    /// 0 for this picture, or which of the three earlier ones.
    pub from: u8,
    pub segment: u8,
    /// Nothing is added to the guess.
    pub bare: bool,
    pub small: [u8; 16],
    pub moves: [Move; 16],
}

/// The odds that change from picture to picture.
#[derive(Clone)]
pub(super) struct Odds {
    pub coefficients: tables::Coefficients,
    pub moves: [[u8; 19]; 2],
    pub luma: [u8; 4],
    pub chroma: [u8; 3],
}
impl Odds {
    pub const START: Self = Self {
        coefficients: tables::COEFFICIENTS,
        moves: tables::MOVES,
        luma: [112, 86, 140, 37],
        chroma: [162, 101, 204],
    };
}

/// What the head of a picture says about its squares.
#[derive(Default)]
pub(super) struct Rules {
    pub key: bool,
    /// The odds of a new part, when the parts are written anew.
    pub segments: Option<[u8; 3]>,
    pub bare: Option<u8>,
    pub inter: u8,
    pub last: u8,
    pub golden: u8,
    /// Which of the earlier pictures have their movements the other way around.
    pub mirrored: [bool; 4],
    pub size: (usize, usize),
}

fn distance(bits: &mut Bools<'_>, odds: &[u8; 19]) -> i32 {
    let mut v = 0;
    if bits.get(odds[0]) {
        for i in (0..3).chain((4..10).rev()) {
            v += i32::from(bits.get(odds[9 + i])) << i;
        }
        // A far one is at least 8, so this bit is only there when another says so already.
        if v & 0xfff0 == 0 || bits.get(odds[12]) {
            v += 8;
        }
    } else {
        v = i32::from(bits.tree(&SHORT, &odds[2..9]));
    }
    if v != 0 && bits.get(odds[1]) {
        v = -v;
    }
    v * 2
}
fn movement(bits: &mut Bools<'_>, odds: &Odds, near: Move) -> Move {
    let y = distance(bits, &odds.moves[0]);
    let x = distance(bits, &odds.moves[1]);
    Move {
        x: near.x + x,
        y: near.y + y,
    }
}

/// The squares above, to the left, and above to the left.
pub(super) struct Around<'a>(pub &'a Square, pub &'a Square, pub &'a Square);

/// Reads the square at `(col, row)` into `to`.
pub(super) fn read(
    bits: &mut Bools<'_>,
    rules: &Rules,
    odds: &Odds,
    around: &Around<'_>,
    (col, row): (usize, usize),
    to: &mut Square,
) {
    if let Some([a, b, c]) = rules.segments {
        to.segment = if bits.get(a) {
            2 + u8::from(bits.get(c))
        } else {
            u8::from(bits.get(b))
        };
    } else if rules.key {
        to.segment = 0;
    }
    to.bare = rules.bare.is_some_and(|odds| bits.get(odds));
    if !rules.key && bits.get(rules.inter) {
        return moved(bits, rules, odds, around, (col, row), to);
    }
    to.from = 0;
    to.moves = [Move::default(); 16];
    to.luma = if rules.key {
        bits.tree(&KEY_LUMA, &[145, 156, 163, 128])
    } else {
        bits.tree(&LUMA, &odds.luma)
    };
    match to.luma {
        SMALL => {
            for i in 0..16 {
                let above = if i < 4 {
                    around.0.small[i + 12]
                } else {
                    to.small[i - 4]
                };
                let left = if i % 4 == 0 {
                    around.1.small[i + 3]
                } else {
                    to.small[i - 1]
                };
                let odds = if rules.key {
                    &tables::BLOCKS[usize::from(above)][usize::from(left)]
                } else {
                    &[120, 90, 79, 133, 87, 85, 80, 111, 151]
                };
                to.small[i] = bits.tree(&BLOCK, odds);
            }
        }
        // What its small squares would be called.
        whole => to.small = [[0, 2, 3, 1][usize::from(whole)]; 16],
    }
    to.chroma = if rules.key {
        bits.tree(&CHROMA, &[142, 114, 183])
    } else {
        bits.tree(&CHROMA, &odds.chroma)
    };
}

fn moved(
    bits: &mut Bools<'_>,
    rules: &Rules,
    odds: &Odds,
    around: &Around<'_>,
    (col, row): (usize, usize),
    to: &mut Square,
) {
    to.from = if bits.get(rules.last) {
        2 + u8::from(bits.get(rules.golden))
    } else {
        1
    };
    to.small = [0; 16];
    // The movements around, and how often each is met. The first entry is no movement.
    let mut near = [Move::default(); 4];
    let mut count = [0_usize; 4];
    let mut at = 0;
    for (square, weight) in [(around.0, 2), (around.1, 2), (around.2, 1)] {
        if square.from == 0 {
            continue;
        }
        let mut own = square.moves[15];
        if own == Move::default() {
            count[0] += weight;
            continue;
        }
        if rules.mirrored[usize::from(square.from)] != rules.mirrored[usize::from(to.from)] {
            (own.x, own.y) = (-own.x, -own.y);
        }
        if at == 0 || own != near[at] {
            at += 1;
            near[at] = own;
        }
        count[at] += weight;
    }
    if count[3] > 0 && near[3] == near[1] {
        count[1] += 1;
    }
    let split = |s: &Square| usize::from(s.luma == SPLIT);
    count[3] = 2 * (split(around.0) + split(around.1)) + split(around.2);
    if count[2] > count[1] {
        count.swap(1, 2);
        near.swap(1, 2);
    }
    if count[1] >= count[0] {
        near[0] = near[1];
    }
    // At most one square outside of the picture.
    let within = |m: Move| {
        let edge = |at: usize, all: usize, v: i32| {
            v.clamp(-((at as i32 + 1) << 7), ((all - at) as i32) << 7)
        };
        Move {
            x: edge(col, rules.size.0, m.x),
            y: edge(row, rules.size.1, m.y),
        }
    };
    let best = within(near[0]);
    let odds_of: [u8; 4] = std::array::from_fn(|i| COUNTS[count[i]][i]);
    let one = match bits.tree(&MOVE, &odds_of) {
        0 => {
            to.luma = STILL;
            to.moves = [Move::default(); 16];
            return;
        }
        1 => within(near[1]),
        2 => within(near[2]),
        3 => movement(bits, odds, best),
        _ => {
            to.luma = SPLIT;
            return parts(bits, odds, around, best, to);
        }
    };
    to.luma = MOVED;
    to.moves = [one; 16];
}

fn parts(bits: &mut Bools<'_>, odds: &Odds, around: &Around<'_>, best: Move, to: &mut Square) {
    let layout = &LAYOUT[usize::from(bits.tree(&PARTS, &[110, 111, 150]))];
    let mut next = 0;
    for i in 0..16 {
        if layout[i] != next {
            continue;
        }
        next += 1;
        let left = if i % 4 == 0 {
            around.1.moves[i + 3]
        } else {
            to.moves[i - 1]
        };
        let above = if i < 4 {
            around.0.moves[i + 12]
        } else {
            to.moves[i - 4]
        };
        let none = Move::default();
        let kind = match (left == above, above == none, left == none) {
            (true, true, _) => 4,
            (true, ..) => 3,
            (_, true, _) => 2,
            (_, _, true) => 1,
            _ => 0,
        };
        let own = match bits.tree(&PART, &NEIGHBORS[kind]) {
            0 => left,
            1 => above,
            2 => none,
            _ => movement(bits, odds, best),
        };
        for (to, part) in to.moves.iter_mut().zip(layout) {
            if *part == layout[i] {
                *to = own;
            }
        }
    }
}
