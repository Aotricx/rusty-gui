//! Guesses a square of pixels, from those around it or from an earlier picture.
use super::Plane;
use super::modes::{ACROSS, DC, DOWN, Move};

const SIX: [[i32; 6]; 8] = [
    [0, 0, 128, 0, 0, 0],
    [0, -6, 123, 12, -1, 0],
    [2, -11, 108, 36, -8, 1],
    [0, -9, 93, 50, -6, 0],
    [3, -16, 77, 77, -16, 3],
    [0, -6, 50, 93, -9, 0],
    [1, -8, 36, 108, -11, 2],
    [0, -1, 12, 123, -6, 0],
];
const TWO: [[i32; 6]; 8] = [
    [0, 0, 128, 0, 0, 0],
    [0, 0, 112, 16, 0, 0],
    [0, 0, 96, 32, 0, 0],
    [0, 0, 80, 48, 0, 0],
    [0, 0, 64, 64, 0, 0],
    [0, 0, 48, 80, 0, 0],
    [0, 0, 32, 96, 0, 0],
    [0, 0, 16, 112, 0, 0],
];

fn byte(v: i32) -> u8 {
    v.clamp(0, 255) as u8
}

/// The pixels above, with the one before them, and those to the left. Outside of the picture they
/// are 127 above and 129 to the left.
fn around<const N: usize>(plane: &Plane, x: usize, y: usize) -> ([u8; N], [u8; N], u8) {
    let at = y * plane.stride + x;
    let mut above = [127; N];
    let mut left = [129; N];
    if y > 0 {
        above.copy_from_slice(&plane.data[at - plane.stride..][..N]);
    }
    if x > 0 {
        for (i, v) in left.iter_mut().enumerate() {
            *v = plane.data[at + i * plane.stride - 1];
        }
    }
    let corner = match (x, y) {
        (_, 0) => 127,
        (0, _) => 129,
        _ => plane.data[at - plane.stride - 1],
    };
    (above, left, corner)
}

/// Guesses `N` by `N` pixels in one way.
pub(super) fn whole<const N: usize>(plane: &mut Plane, x: usize, y: usize, way: u8) {
    let (above, left, corner) = around::<N>(plane, x, y);
    let sum = |v: &[u8; N]| v.iter().map(|v| usize::from(*v)).sum::<usize>();
    let flat = match (y > 0, x > 0) {
        (true, true) => (sum(&above) + sum(&left) + N) / (2 * N),
        (true, false) => (sum(&above) + N / 2) / N,
        (false, true) => (sum(&left) + N / 2) / N,
        (false, false) => 128,
    } as u8;
    let stride = plane.stride;
    for (row, left) in left.into_iter().enumerate() {
        let to = &mut plane.data[(y + row) * stride + x..][..N];
        match way {
            DC => to.fill(flat),
            DOWN => to.copy_from_slice(&above),
            ACROSS => to.fill(left),
            _ => {
                let more = i32::from(left) - i32::from(corner);
                for (to, above) in to.iter_mut().zip(above) {
                    *to = byte(i32::from(above) + more);
                }
            }
        }
    }
}

/// Guesses 4 by 4 pixels. `beyond` are the four above and to the right.
pub(super) fn small(plane: &mut Plane, x: usize, y: usize, way: u8, beyond: [u8; 4]) {
    let (above, left, corner) = around::<4>(plane, x, y);
    // From the lowest to the left, around the corner, to the last above.
    let mut e = [0_u32; 13];
    for i in 0..4 {
        e[3 - i] = left[i].into();
        e[5 + i] = above[i].into();
        e[9 + i] = beyond[i].into();
    }
    e[4] = corner.into();
    let three = |i: usize| ((e[i - 1] + 2 * e[i] + e[i + 1] + 2) >> 2) as u8;
    let two = |i: usize| ((e[i] + e[i + 1] + 1) >> 1) as u8;
    let last = ((e[11] + 3 * e[12] + 2) >> 2) as u8;
    let first = ((e[1] + 3 * e[0] + 2) >> 2) as u8;
    let flat = ((e[..4].iter().sum::<u32>() + e[5..9].iter().sum::<u32>() + 4) >> 3) as u8;
    let pixel = |r: usize, c: usize| match way {
        0 => flat,
        1 => byte(e[3 - r] as i32 + e[5 + c] as i32 - e[4] as i32),
        2 => three(5 + c),
        3 => match r {
            3 => first,
            _ => three(3 - r),
        },
        4 => match r + c {
            6 => last,
            i => three(6 + i),
        },
        5 => three(4 + c - r),
        6 => match (r, c) {
            (3, 0) => three(2),
            (2, 0) => three(3),
            (0 | 2, _) => two(4 + c - r / 2),
            _ => three(4 + c - r / 2),
        },
        7 => match (r, c) {
            (3, 3) => three(11),
            (2, 3) => three(10),
            (0 | 2, _) => two(5 + c + r / 2),
            _ => three(6 + c + r / 2),
        },
        8 => match (r, c) {
            (0, 3) => three(6),
            (0, 2) => three(5),
            (_, 0 | 2) => two(3 + c / 2 - r),
            _ => three(4 + c / 2 - r),
        },
        _ => match c + 2 * r {
            i @ (0 | 2 | 4) => two(2 - i / 2),
            i @ (1 | 3) => three(2 - i / 2),
            5 => first,
            _ => e[0] as u8,
        },
    };
    let made: [[u8; 4]; 4] = std::array::from_fn(|r| std::array::from_fn(|c| pixel(r, c)));
    for (row, v) in made.iter().enumerate() {
        plane.data[(y + row) * plane.stride + x..][..4].copy_from_slice(v);
    }
}

/// Takes `N` by `N` pixels from where they were in an earlier picture. Around that picture its last
/// pixels go on without an end.
pub(super) fn moved<const N: usize>(
    plane: &mut Plane,
    old: &Plane,
    (x, y): (usize, usize),
    by: Move,
    soft: bool,
) {
    const MORE: usize = 5;
    let (across, down) = ((by.x & 7) as usize, (by.y & 7) as usize);
    let (from_x, from_y) = (x as i32 + (by.x >> 3), y as i32 + (by.y >> 3));
    // Two rows and columns before, three behind.
    let mut held = [0_u8; 21 * 21];
    let size = N + MORE;
    let inside = |at: i32, all: usize| at >= 2 && at as usize + N + 3 <= all;
    let height = old.data.len() / old.stride;
    let (from, wide) = if inside(from_x, old.stride) && inside(from_y, height) {
        let at = (from_y as usize - 2) * old.stride + from_x as usize - 2;
        (&old.data[at..], old.stride)
    } else {
        let edge =
            |at: i32, i: usize, all: usize| (at + i as i32 - 2).clamp(0, all as i32 - 1) as usize;
        for (r, row) in held.chunks_exact_mut(size).take(size).enumerate() {
            let line = &old.data[edge(from_y, r, height) * old.stride..][..old.stride];
            for (c, v) in row.iter_mut().enumerate() {
                *v = line[edge(from_x, c, old.stride)];
            }
        }
        (&held[..], size)
    };
    let stride = plane.stride;
    let to = plane.data[y * stride + x..].chunks_mut(stride).take(N);
    if across | down == 0 {
        for (r, to) in to.enumerate() {
            to[..N].copy_from_slice(&from[(r + 2) * wide + 2..][..N]);
        }
        return;
    }
    let taps = if soft { &TWO } else { &SIX };
    let mut half = [[0_u8; N]; 21];
    let f = &taps[across];
    for (r, row) in half.iter_mut().take(size).enumerate() {
        let line = &from[r * wide..][..size];
        if across == 0 {
            row.copy_from_slice(&line[2..2 + N]);
            continue;
        }
        for (v, near) in row.iter_mut().zip(line.windows(6)) {
            let sum: i32 = near.iter().zip(f).map(|(p, f)| i32::from(*p) * f).sum();
            *v = byte((sum + 64) >> 7);
        }
    }
    let f = &taps[down];
    for (r, to) in to.enumerate() {
        let rows = &half[r..r + 6];
        for (c, to) in to[..N].iter_mut().enumerate() {
            let sum: i32 = rows
                .iter()
                .zip(f)
                .map(|(row, f)| i32::from(row[c]) * f)
                .sum();
            *to = byte((sum + 64) >> 7);
        }
    }
}
