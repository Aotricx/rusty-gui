//! Variable TrueType fonts: the shapes and widths of one design inside a font file.
//!
//! Reads `fvar` and `avar` to find where a design stands, then `gvar` for its outlines and
//! `HVAR` for its widths. Everything a file claims is checked, and a table that makes no sense
//! leaves the default design.
use std::ops::Range;

/// Points of one glyph and tuples of one table that are read at most.
const MAX_POINTS: usize = 1 << 15;
const MAX_AXES: usize = 16;

fn u8_at(data: &[u8], at: usize) -> Option<u8> {
    data.get(at).copied()
}
pub(crate) fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    let bytes = data.get(at..at.checked_add(2)?)?;
    Some(u16::from_be_bytes([bytes[0], bytes[1]]))
}
pub(crate) fn i16_at(data: &[u8], at: usize) -> Option<i16> {
    u16_at(data, at).map(|v| v as i16)
}
pub(crate) fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    let bytes = data.get(at..at.checked_add(4)?)?;
    Some(u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}
/// A signed fraction with 14 bits after the point.
fn part_at(data: &[u8], at: usize) -> Option<f32> {
    i16_at(data, at).map(|v| f32::from(v) / 16384.)
}
/// A signed number with 16 bits after the point.
fn fixed_at(data: &[u8], at: usize) -> Option<f32> {
    u32_at(data, at).map(|v| v as i32 as f32 / 65536.)
}

/// One design of a variable font.
#[derive(Clone)]
pub(crate) struct Variation {
    /// Where the design stands on each axis, from -1 to 1. Zero is the default.
    at: Vec<f32>,
    gvar: Option<usize>,
    hvar: Option<usize>,
}
impl Variation {
    /// Finds the design with the given axis values. `table` gives the start of a table.
    pub fn new(
        data: &[u8],
        table: impl Fn(&[u8; 4]) -> Option<usize>,
        axes: &[([u8; 4], f32)],
    ) -> Option<Self> {
        let fvar = table(b"fvar")?;
        let first = fvar + usize::from(u16_at(data, fvar + 4)?);
        let count = usize::from(u16_at(data, fvar + 8)?);
        let size = usize::from(u16_at(data, fvar + 10)?);
        if count == 0 || count > MAX_AXES || size < 20 {
            return None;
        }
        let mut at = Vec::with_capacity(count);
        for n in 0..count {
            let axis = first + n * size;
            let tag = data.get(axis..axis + 4)?;
            let (low, usual, high) = (
                fixed_at(data, axis + 4)?,
                fixed_at(data, axis + 8)?,
                fixed_at(data, axis + 12)?,
            );
            let asked = axes.iter().find(|(name, _)| name == tag);
            let value = asked.map_or(usual, |(_, v)| v.max(low).min(high));
            at.push(if value < usual && usual > low {
                (value - usual) / (usual - low)
            } else if value > usual && high > usual {
                (value - usual) / (high - usual)
            } else {
                0.
            });
        }
        if let Some(avar) = table(b"avar") {
            bend(data, avar, &mut at);
        }
        Some(Self {
            at,
            gvar: table(b"gvar"),
            hvar: table(b"HVAR"),
        })
    }

    /// What this design adds to the default width of a glyph, in font units.
    pub fn advance(&self, data: &[u8], glyph: u16) -> f32 {
        self.advance_of(data, glyph).unwrap_or(0.)
    }
    fn advance_of(&self, data: &[u8], glyph: u16) -> Option<f32> {
        let hvar = self.hvar?;
        let store = hvar + u32_at(data, hvar + 4)? as usize;
        let map = u32_at(data, hvar + 8)? as usize;
        let (outer, inner) = if map == 0 {
            (0, usize::from(glyph))
        } else {
            let map = hvar + map;
            let format = u8_at(data, map + 1)?;
            let (count, first) = if u8_at(data, map)? == 0 {
                (usize::from(u16_at(data, map + 2)?), map + 4)
            } else {
                (u32_at(data, map + 2)? as usize, map + 6)
            };
            let size = usize::from(format >> 4 & 3) + 1;
            let entry = first + usize::from(glyph).min(count.checked_sub(1)?) * size;
            let value = data
                .get(entry..entry + size)?
                .iter()
                .fold(0usize, |v, b| v << 8 | usize::from(*b));
            let bits = u32::from(format & 15) + 1;
            (value >> bits, value & ((1 << bits) - 1))
        };
        self.delta(data, store, outer, inner)
    }

    /// What this design adds to the number `inner` of set `outer` in a store of differences.
    pub fn delta(&self, data: &[u8], store: usize, outer: usize, inner: usize) -> Option<f32> {
        let regions = store + u32_at(data, store + 2)? as usize;
        if outer >= usize::from(u16_at(data, store + 6)?) {
            return None;
        }
        let set = store + u32_at(data, store + 8 + outer * 4)? as usize;
        let (items, words) = (u16_at(data, set)?, u16_at(data, set + 2)?);
        let used = usize::from(u16_at(data, set + 4)?);
        if inner >= usize::from(items) {
            return None;
        }
        // Rows begin with the wide numbers. Bit 15 makes both kinds twice as wide.
        let (wide, narrow) = if words & 0x8000 == 0 { (2, 1) } else { (4, 2) };
        let words = usize::from(words & 0x7fff).min(used);
        let row = words * wide + (used - words) * narrow;
        let mut pos = set + 6 + used * 2 + inner * row;
        let mut sum = 0.;
        for n in 0..used {
            let size = if n < words { wide } else { narrow };
            let delta = match size {
                1 => f32::from(u8_at(data, pos)? as i8),
                2 => f32::from(i16_at(data, pos)?),
                _ => u32_at(data, pos)? as i32 as f32,
            };
            pos += size;
            if delta == 0. {
                continue;
            }
            let region = usize::from(u16_at(data, set + 6 + n * 2)?);
            sum += self.share(data, regions, region)? * delta;
        }
        Some(sum)
    }

    /// How much one region of the list at `regions` counts in this design.
    fn share(&self, data: &[u8], regions: usize, region: usize) -> Option<f32> {
        let axes = usize::from(u16_at(data, regions)?);
        let mut region = regions + 4 + region * axes * 6;
        let mut much = 1f32;
        for a in 0..axes {
            let of = |n: usize| part_at(data, region + n * 2);
            let at = self.at.get(a).copied().unwrap_or(0.);
            much *= reach(at, of(0)?, of(1)?, of(2)?);
            region += 6;
        }
        Some(much)
    }

    /// How much each region of set `outer` counts in this design.
    pub fn shares(&self, data: &[u8], store: usize, outer: usize) -> Option<Vec<f32>> {
        let regions = store + u32_at(data, store + 2)? as usize;
        let (set, used) = Self::set(data, store, outer)?;
        (0..used)
            .map(|n| self.share(data, regions, usize::from(u16_at(data, set + 6 + n * 2)?)))
            .collect()
    }

    /// How many regions set `outer` of a store has.
    pub fn regions(data: &[u8], store: usize, outer: usize) -> Option<usize> {
        Self::set(data, store, outer).map(|(_, used)| used)
    }

    /// Where set `outer` of a store is, and how many regions it has.
    fn set(data: &[u8], store: usize, outer: usize) -> Option<(usize, usize)> {
        if outer >= usize::from(u16_at(data, store + 6)?) {
            return None;
        }
        let set = store + u32_at(data, store + 8 + outer * 4)? as usize;
        Some((set, usize::from(u16_at(data, set + 4)?)))
    }

    /// Whether this is the design the file has without any differences.
    pub fn is_default(&self) -> bool {
        self.at.iter().all(|v| *v == 0.)
    }

    /// Moves the points of a glyph to this design. `ends` names the last point of each contour,
    /// or is empty for the parts of a compound glyph.
    pub fn outline(&self, data: &[u8], glyph: u16, ends: &[usize], xs: &mut [f32], ys: &mut [f32]) {
        if let Some((dx, dy)) = self.outline_of(data, glyph, ends, xs, ys) {
            // The first extra point is the glyph's origin.
            let origin = dx.get(xs.len()).copied().unwrap_or(0.);
            xs.iter_mut().zip(&dx).for_each(|(x, d)| *x += d - origin);
            ys.iter_mut().zip(&dy).for_each(|(y, d)| *y += d);
        }
    }
    fn outline_of(
        &self,
        data: &[u8],
        glyph: u16,
        ends: &[usize],
        xs: &[f32],
        ys: &[f32],
    ) -> Option<(Vec<f32>, Vec<f32>)> {
        let gvar = self.gvar?;
        let axes = usize::from(u16_at(data, gvar + 4)?);
        let count = xs.len() + 4;
        if axes != self.at.len() || glyph >= u16_at(data, gvar + 12)? || count > MAX_POINTS {
            return None;
        }
        let long = u16_at(data, gvar + 14)? & 1 != 0;
        let of = |n: usize| {
            if long {
                u32_at(data, gvar + 20 + n * 4).map(|v| v as usize)
            } else {
                u16_at(data, gvar + 20 + n * 2).map(|v| usize::from(v) * 2)
            }
        };
        let first = gvar + u32_at(data, gvar + 16)? as usize;
        let (from, to) = (of(usize::from(glyph))?, of(usize::from(glyph) + 1)?);
        if to <= from {
            return None;
        }
        let glyph = data.get(first.checked_add(from)?..first.checked_add(to)?)?;
        let tuples = u16_at(glyph, 0)?;
        let mut pos = usize::from(u16_at(glyph, 2)?);
        let shared = if tuples & 0x8000 != 0 {
            points(glyph, &mut pos)?
        } else {
            None
        };
        let (mut dx, mut dy) = (vec![0f32; count], vec![0f32; count]);
        let mut head = 4;
        for _ in 0..tuples & 0x0fff {
            let (size, index) = (usize::from(u16_at(glyph, head)?), u16_at(glyph, head + 2)?);
            head += 4;
            let mut tuple = |own: bool| -> (usize, bool) {
                let at = head;
                if own {
                    head += axes * 2;
                }
                (at, own)
            };
            let (peak, own) = tuple(index & 0x8000 != 0);
            let (low, between) = tuple(index & 0x4000 != 0);
            let (high, _) = tuple(between);
            let shared_peak = gvar + u32_at(data, gvar + 8)? as usize;
            let shared_peak = shared_peak + usize::from(index & 0x0fff) * axes * 2;
            let mut much = 1f32;
            for (a, at) in self.at.iter().enumerate() {
                let peak = if own {
                    part_at(glyph, peak + a * 2)?
                } else {
                    part_at(data, shared_peak + a * 2)?
                };
                let (low, high) = if between {
                    (part_at(glyph, low + a * 2)?, part_at(glyph, high + a * 2)?)
                } else {
                    (peak.min(0.), peak.max(0.))
                };
                much *= reach(*at, low, peak, high);
            }
            let body = pos..pos.checked_add(size)?;
            pos = body.end;
            if much == 0. {
                continue;
            }
            let body = glyph.get(body)?;
            let mut read = 0;
            let own = if index & 0x2000 != 0 {
                Some(points(body, &mut read)?)
            } else {
                None
            };
            let some = own.as_ref().unwrap_or(&shared).as_deref();
            let moved = some.map_or(count, <[u16]>::len);
            let ax = deltas(body, &mut read, moved)?;
            let ay = deltas(body, &mut read, moved)?;
            let Some(some) = some else {
                for (sum, d) in dx.iter_mut().zip(ax) {
                    *sum += d * much;
                }
                for (sum, d) in dy.iter_mut().zip(ay) {
                    *sum += d * much;
                }
                continue;
            };
            let (mut mx, mut my) = (vec![None; count], vec![None; count]);
            for ((&n, x), y) in some.iter().zip(ax).zip(ay) {
                if let Some(slot) = mx.get_mut(usize::from(n)) {
                    *slot = Some(x);
                    my[usize::from(n)] = Some(y);
                }
            }
            // Points that are not named follow their neighbours on the same contour.
            let mut from = 0;
            for &end in ends {
                if end < from || end >= xs.len() {
                    break;
                }
                follow(xs, &mut mx, from..end + 1);
                follow(ys, &mut my, from..end + 1);
                from = end + 1;
            }
            for (sum, d) in dx.iter_mut().zip(mx) {
                *sum += d.unwrap_or(0.) * much;
            }
            for (sum, d) in dy.iter_mut().zip(my) {
                *sum += d.unwrap_or(0.) * much;
            }
        }
        Some((dx, dy))
    }
}

/// Applies the font's own scale to each axis.
fn bend(data: &[u8], avar: usize, at: &mut [f32]) -> Option<()> {
    let count = usize::from(u16_at(data, avar + 6)?);
    let mut pos = avar + 8;
    for v in at.iter_mut().take(count) {
        let pairs = usize::from(u16_at(data, pos)?);
        pos += 2;
        let mut before: Option<(f32, f32)> = None;
        let mut bent = *v;
        for n in 0..pairs {
            let (from, to) = (part_at(data, pos + n * 4)?, part_at(data, pos + n * 4 + 2)?);
            if *v <= from {
                bent = match before {
                    Some((a, b)) if from > a => b + (to - b) * (*v - a) / (from - a),
                    _ => to,
                };
                break;
            }
            before = Some((from, to));
        }
        pos += pairs * 4;
        *v = bent;
    }
    Some(())
}
/// How much a change that is strongest at `peak` counts at `at`.
fn reach(at: f32, low: f32, peak: f32, high: f32) -> f32 {
    if peak == 0.
        || at == peak
        || low > peak
        || peak > high
        || (low < 0. && high > 0. && peak == 0.)
    {
        1.
    } else if at <= low || at >= high {
        0.
    } else if at < peak {
        (at - low) / (peak - low)
    } else {
        (high - at) / (high - peak)
    }
}
/// Reads a packed list of point numbers. The inner nothing stands for every point.
#[allow(clippy::option_option)]
fn points(data: &[u8], pos: &mut usize) -> Option<Option<Vec<u16>>> {
    let mut count = usize::from(u8_at(data, *pos)?);
    *pos += 1;
    if count & 0x80 != 0 {
        count = (count & 0x7f) << 8 | usize::from(u8_at(data, *pos)?);
        *pos += 1;
    }
    if count == 0 {
        return Some(None);
    }
    let mut out = Vec::with_capacity(count);
    let mut last = 0u16;
    while out.len() < count {
        let control = u8_at(data, *pos)?;
        *pos += 1;
        for _ in 0..=control & 0x7f {
            let step = if control & 0x80 != 0 {
                let v = u16_at(data, *pos)?;
                *pos += 2;
                v
            } else {
                let v = u8_at(data, *pos)?;
                *pos += 1;
                u16::from(v)
            };
            last = last.wrapping_add(step);
            out.push(last);
        }
    }
    out.truncate(count);
    Some(Some(out))
}
/// Reads `count` packed differences.
fn deltas(data: &[u8], pos: &mut usize, count: usize) -> Option<Vec<f32>> {
    let mut out = Vec::with_capacity(count.min(MAX_POINTS));
    while out.len() < count {
        let control = u8_at(data, *pos)?;
        *pos += 1;
        for _ in 0..=control & 0x3f {
            out.push(if control & 0x80 != 0 {
                0.
            } else if control & 0x40 != 0 {
                *pos += 2;
                f32::from(i16_at(data, *pos - 2)?)
            } else {
                *pos += 1;
                f32::from(u8_at(data, *pos - 1)? as i8)
            });
        }
    }
    out.truncate(count);
    Some(out)
}
/// Fills in the points of one contour that have no difference of their own.
fn follow(place: &[f32], moved: &mut [Option<f32>], contour: Range<usize>) {
    let known: Vec<usize> = contour.clone().filter(|&n| moved[n].is_some()).collect();
    let (Some(&first), Some(&last)) = (known.first(), known.last()) else {
        return;
    };
    let value = |moved: &[Option<f32>], n: usize| moved[n].unwrap_or(0.);
    if known.len() == 1 {
        let d = moved[first];
        moved[contour].iter_mut().for_each(|m| *m = d);
        return;
    }
    let pairs = known
        .windows(2)
        .map(|w| (w[0], w[1]))
        .chain([(last, first)]);
    for (a, b) in pairs {
        let (da, db) = (value(moved, a), value(moved, b));
        let (pa, pb) = (place[a], place[b]);
        let ((low, dl), (high, dh)) = if pa <= pb {
            ((pa, da), (pb, db))
        } else {
            ((pb, db), (pa, da))
        };
        let mut n = a;
        loop {
            n = if n + 1 >= contour.end {
                contour.start
            } else {
                n + 1
            };
            if n == b {
                break;
            }
            let p = place[n];
            moved[n] = Some(if low == high {
                if dl == dh { dl } else { 0. }
            } else if p <= low {
                dl
            } else if p >= high {
                dh
            } else {
                dl + (dh - dl) * (p - low) / (high - low)
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_counts_most_at_its_peak() {
        assert_eq!(reach(0.5, 0., 1., 1.), 0.5);
        assert_eq!(reach(-0.5, 0., 1., 1.), 0.);
        assert_eq!(reach(0.75, 0., 0.5, 1.), 0.5);
        assert_eq!(reach(0.3, 0., 0., 0.), 1.);
        assert_eq!(reach(1., 0., 1., 1.), 1.);
    }

    #[test]
    fn packed_numbers_are_read_and_short_data_is_refused() {
        // Three points in one run of bytes: 2, then 3 more, then 5 more.
        let mut pos = 0;
        assert_eq!(
            points(&[3, 2, 2, 3, 5], &mut pos),
            Some(Some(vec![2, 5, 10]))
        );
        assert_eq!(pos, 5);
        assert_eq!(points(&[0], &mut 0), Some(None));
        assert_eq!(points(&[3, 2, 2], &mut 0), None);
        // Two zeros, a word and two bytes.
        let packed = [0x81, 0x40, 0xff, 0x00, 0x01, 5, 0xfb];
        assert_eq!(
            deltas(&packed, &mut 0, 5),
            Some(vec![0., 0., -256., 5., -5.])
        );
        assert_eq!(deltas(&packed, &mut 0, 9), None);
    }

    #[test]
    fn points_between_named_ones_follow_them() {
        let place = [0., 5., 10., 20.];
        let mut moved = [Some(0.), None, Some(10.), None];
        follow(&place, &mut moved, 0..4);
        assert_eq!(moved, [Some(0.), Some(5.), Some(10.), Some(10.)]);
        let mut lone = [None, Some(3.), None, None];
        follow(&place, &mut lone, 0..4);
        assert_eq!(lone, [Some(3.); 4]);
    }
}
