//! Sharp windows beside a monitor with a larger scale. Plasma and GNOME have X11 programs draw for
//! the largest scale of all monitors and shrink their windows on the others, so text got soft there.
//! KWin shrinks in a way that can be told beforehand: it puts the edges of the window on whole
//! pixels and mixes the two pixels beside each point it needs (the bilinear filter). So such a
//! window is drawn with the scale of its own monitor and enlarged to the pixels that KWin shrinks
//! back to that drawing. At twice the scale the result is exact. At steps between, the hardest
//! edges lose a little, because no pixel is darker than black.
//!
//! Mutter (GNOME) has X11 programs draw with the next whole scale and shrinks in steps of a half
//! first, so only half the size is told beforehand there. That is what a plain monitor gets beside
//! one with any scale up to two. Other steps are left as they are.
//!
//! X11 knows how large the monitors are for its programs and nothing of the real pixels. The
//! desktop tells those to every program over Wayland.

use super::{Conn, Handle, Xid};
use crate::platform::synth::dl::Library;
use std::ffi::{CStr, CString, c_char, c_int, c_ulong};
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::Duration;

/// A monitor whose windows get shrunk by less than this shows them as they are.
const LEAST: f32 = 1.05;
/// Weights are kept in parts of this.
const ONE: i32 = 1 << 12;
/// How many fraction bits a value has between the two directions.
const BITS: u32 = 4;
/// The neighbours that count for one pixel, to each side.
const NEAR: usize = 8;
/// Keeps weights small where two neighbours share nearly everything.
const EASE: f32 = 0.01;

/// A monitor as X11 programs see it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Screen {
    /// Left, top, right and bottom in pixels of X11.
    pub(super) edges: [i32; 4],
    /// How many of them become one of the monitor.
    pub(super) shrink: f32,
    /// Whether a window with half a pixel of the monitor at its end stays as it is.
    pub(super) whole: bool,
}

/// How a window is drawn on its monitor: the real pixels it gets, and by how much X11 has more.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Fit {
    pub(super) size: (u32, u32),
    pub(super) shrink: f32,
}

/// How to draw a window that has `size` pixels of X11 and its corner at `at`. `None` draws those
/// pixels as ever: also while it lies on two monitors, since only one could be right.
pub(super) fn fit(screens: &[Screen], at: (i32, i32), size: (u32, u32)) -> Option<Fit> {
    let far = (at.0 + size.0 as i32, at.1 + size.1 as i32);
    let mut on = screens.iter().filter(|s| {
        let [left, top, right, bottom] = s.edges;
        at.0 < right && far.0 > left && at.1 < bottom && far.1 > top
    });
    let screen = on.next()?;
    let shrink = screen.shrink;
    if shrink < LEAST || on.any(|other| (other.shrink - shrink).abs() > 0.001) {
        return None;
    }
    let uneven = |n: u32| n as f32 % shrink > 0.001;
    if screen.whole && (uneven(size.0) || uneven(size.1)) {
        return None;
    }
    // KWin puts both edges on whole pixels.
    let edge = |n: i32, start: i32| ((n - start) as f32 / shrink + 0.5).floor() as i32;
    let [left, top, ..] = screen.edges;
    let long = |from, to, start| (edge(to, start) - edge(from, start)).max(1) as u32;
    let size = (long(at.0, far.0, left), long(at.1, far.1, top));
    Some(Fit { size, shrink })
}

/// How the pixels of one direction are made from fewer.
struct Axis {
    /// For each pixel: where its weights start, how many there are, and the first pixel they mean.
    of: Vec<(u32, u32, u32)>,
    weights: Vec<i16>,
    /// The pixels that each of the fewer ones is part of, from and to.
    reach: Vec<(u32, u32)>,
    /// Every pixel is a copy of one.
    copies: bool,
}

impl Axis {
    /// `few` pixels become `many`, so that shrinking them again gives the few.
    fn new(few: usize, many: usize) -> Self {
        let ratio = many as f32 / few as f32;
        // The two pixels KWin mixes for each of the few, and how much of the second.
        let mixes: Vec<(usize, f32)> = (0..few)
            .map(|k| {
                let at = ((k as f32 + 0.5) * ratio - 0.5).max(0.);
                let first = (at as usize).min(many - 1);
                (
                    first,
                    if first + 1 < many {
                        at - first as f32
                    } else {
                        0.
                    },
                )
            })
            .collect();
        let nearest = |j: usize| (((j as f32 + 0.5) / ratio) as usize).min(few - 1);
        let mixed = |k: usize, of: &dyn Fn(usize) -> f32| {
            let (first, part) = mixes[k];
            let second = if part > 0. { of(first + 1) } else { 0. };
            of(first) * (1. - part) + second * part
        };
        // Column by column: a copy to the nearest pixels, and what is missing then is spread over
        // the pixels that are mixed. Neighbours may share one, so they are solved together.
        let mut rows: Vec<Vec<(usize, f32)>> = vec![Vec::with_capacity(4); many];
        let mut reach = Vec::with_capacity(few);
        for k in 0..few {
            let (low, high) = (k.saturating_sub(NEAR), (k + NEAR + 1).min(few));
            let copy = |j: usize| if nearest(j) == k { 1. } else { 0. };
            let mut rest: Vec<f32> = (low..high)
                .map(|n| if n == k { 1. } else { 0. } - mixed(n, &copy))
                .collect();
            let whole = |n: usize| {
                let part = mixes[n].1;
                (1. - part).powi(2) + part.powi(2) + EASE
            };
            let shared = |n: usize| {
                let ((a, part), (b, next)) = (mixes[n], mixes[n + 1]);
                if a + 1 == b { part * (1. - next) } else { 0. }
            };
            // The usual way for a matrix with three diagonals.
            let mut ahead = vec![0.; rest.len()];
            for i in 0..rest.len() {
                let before = if i > 0 { shared(low + i - 1) } else { 0. };
                let carried = if i > 0 { ahead[i - 1] } else { 0. };
                let by = whole(low + i) - before * carried;
                if i + 1 < rest.len() {
                    ahead[i] = shared(low + i) / by;
                }
                let last = if i > 0 { rest[i - 1] } else { 0. };
                rest[i] = (rest[i] - before * last) / by;
            }
            for i in (0..rest.len().saturating_sub(1)).rev() {
                rest[i] -= ahead[i] * rest[i + 1];
            }
            let from = mixes[low].0;
            let to = (mixes[high - 1].0 + 2).min(many);
            let mut column = vec![0.; to - from];
            for (i, more) in rest.iter().enumerate() {
                let (first, part) = mixes[low + i];
                column[first - from] += more * (1. - part);
                if part > 0. {
                    column[first + 1 - from] += more * part;
                }
            }
            let mut span = (many as u32, 0);
            for j in (0..column.len()).map(|i| i + from) {
                let weight = column[j - from] + copy(j);
                if (weight * ONE as f32).abs() >= ONE as f32 / 256. {
                    rows[j].push((k, weight));
                    span = (span.0.min(j as u32), span.1.max(j as u32 + 1));
                }
            }
            reach.push(span);
        }
        let mut out = Self {
            of: Vec::with_capacity(many),
            weights: Vec::new(),
            reach,
            copies: true,
        };
        for (j, row) in rows.iter_mut().enumerate() {
            if row.is_empty() {
                row.push((nearest(j), 1.));
                let span = &mut out.reach[nearest(j)];
                *span = (span.0.min(j as u32), span.1.max(j as u32 + 1));
            }
            let start = out.weights.len();
            let (first, last) = (row[0].0, row[row.len() - 1].0);
            out.weights.resize(start + last - first + 1, 0);
            let all: f32 = row.iter().map(|r| r.1).sum();
            for (k, weight) in &*row {
                let part = (weight / all * ONE as f32).round() as i16;
                out.weights[start + k - first] = part;
            }
            // Plain areas keep their color to the last bit.
            let row = &mut out.weights[start..];
            let off = ONE - row.iter().map(|w| i32::from(*w)).sum::<i32>();
            if let Some(most) = row.iter_mut().max() {
                *most += off as i16;
            }
            out.copies &= row.len() == 1;
            out.of.push((start as u32, row.len() as u32, first as u32));
        }
        out
    }

    /// The pixels made from those between `from` and `to`.
    fn reached(&self, from: u32, to: u32) -> (u32, u32) {
        let part = &self.reach[from as usize..(to as usize).min(self.reach.len())];
        let low = part.iter().map(|r| r.0).min().unwrap_or(0);
        (low, part.iter().map(|r| r.1).max().unwrap_or(0).max(low))
    }

    fn weights(&self, j: u32) -> (usize, &[i16]) {
        let (start, count, first) = self.of[j as usize];
        let start = start as usize;
        (first as usize, &self.weights[start..start + count as usize])
    }
}

/// The enlarged picture of a window. Pixels have four bytes, the last one says how opaque.
pub(super) struct Enlarged {
    few: (u32, u32),
    pub(super) many: (u32, u32),
    x: Axis,
    y: Axis,
    pub(super) pixels: Vec<u8>,
}

impl Enlarged {
    pub(super) fn new(few: (u32, u32), many: (u32, u32)) -> Self {
        Self {
            few,
            many,
            x: Axis::new(few.0 as usize, many.0 as usize),
            y: Axis::new(few.1 as usize, many.1 as usize),
            pixels: vec![0; many.0 as usize * many.1 as usize * 4],
        }
    }

    pub(super) fn fits(&self, few: (u32, u32), many: (u32, u32)) -> bool {
        (self.few, self.many) == (few, many)
    }

    /// Takes over what changed in the drawing: left, top, width and height. Returns the same for
    /// the enlarged picture.
    pub(super) fn take(
        &mut self,
        drawing: &[u8],
        changed: &[(u32, u32, u32, u32)],
    ) -> Vec<(u32, u32, u32, u32)> {
        let mut out = Vec::with_capacity(changed.len());
        for &(x, y, w, h) in changed {
            let (right, bottom) = ((x + w).min(self.few.0), (y + h).min(self.few.1));
            if x >= right || y >= bottom {
                continue;
            }
            let (left, right) = self.x.reached(x, right);
            let (top, bottom) = self.y.reached(y, bottom);
            if left < right && top < bottom {
                self.fill(drawing, (left, right), (top, bottom));
                out.push((left, top, right - left, bottom - top));
            }
        }
        out
    }

    fn fill(&mut self, drawing: &[u8], across: (u32, u32), down: (u32, u32)) {
        let stride = self.many.0 as usize * 4;
        let rows = (down.1 - down.0) as usize;
        let place = down.0 as usize * stride..down.1 as usize * stride;
        let (x, y, few) = (&self.x, &self.y, self.few);
        let target = &mut self.pixels[place];
        let large = rows * (across.1 - across.0) as usize > 1 << 18;
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
        let bands = if large { cores.clamp(1, 6) } else { 1 };
        let each = rows.div_ceil(bands);
        if bands == 1 {
            return band(drawing, few, (x, y), across, down.0, target);
        }
        std::thread::scope(|scope| {
            for (i, part) in target.chunks_mut(each * stride).enumerate() {
                let top = down.0 + (i * each) as u32;
                scope.spawn(move || band(drawing, few, (x, y), across, top, part));
            }
        });
    }
}

/// Fills whole rows of the enlarged picture from `top` on, between the two columns of `across`.
fn band(
    drawing: &[u8],
    few: (u32, u32),
    (x, y): (&Axis, &Axis),
    across: (u32, u32),
    top: u32,
    target: &mut [u8],
) {
    let count = target.len() / (x.of.len() * 4);
    let stride = x.of.len() * 4;
    let (left, right) = (across.0 as usize * 4, across.1 as usize * 4);
    let row = |k: usize| &drawing[k * few.0 as usize * 4..][..few.0 as usize * 4];
    if x.copies && y.copies {
        let mut last = None;
        for i in 0..count {
            let from = y.weights(top + i as u32).0;
            if last == Some(from) {
                target.copy_within(
                    (i - 1) * stride + left..(i - 1) * stride + right,
                    i * stride + left,
                );
                continue;
            }
            last = Some(from);
            let from = row(from);
            let out = &mut target[i * stride + left..i * stride + right];
            for (j, pixel) in (across.0..).zip(out.chunks_exact_mut(4)) {
                let at = x.weights(j).0 * 4;
                pixel.copy_from_slice(&from[at..at + 4]);
            }
        }
        return;
    }
    // The rows of the drawing, already as wide as the enlarged picture. Few are needed at a time.
    let mut wide: Vec<(usize, Vec<i16>)> = Vec::new();
    let mut sum = vec![0i32; right - left];
    for i in 0..count {
        let (first, weights) = y.weights(top + i as u32);
        wide.retain(|(k, _)| *k >= first);
        for k in first..first + weights.len() {
            if wide.iter().any(|(have, _)| *have == k) {
                continue;
            }
            let from = row(k);
            let mut out = Vec::with_capacity(right - left);
            for j in across.0..across.1 {
                let (start, weights) = x.weights(j);
                let mut mixed = [0i32; 4];
                for (pixel, weight) in from[start * 4..].chunks_exact(4).zip(weights) {
                    for (m, c) in mixed.iter_mut().zip(pixel) {
                        *m += i32::from(*c) * i32::from(*weight);
                    }
                }
                out.extend(mixed.map(|m| (m >> (12 - BITS)) as i16));
            }
            wide.push((k, out));
        }
        sum.fill(0);
        for (k, weight) in (first..).zip(weights) {
            let Some((_, from)) = wide.iter().find(|(have, _)| *have == k) else {
                continue;
            };
            let weight = i32::from(*weight);
            for (s, value) in sum.iter_mut().zip(from) {
                *s += i32::from(*value) * weight;
            }
        }
        let out = &mut target[i * stride + left..i * stride + right];
        let round = 1 << (11 + BITS);
        for (pixel, s) in out.chunks_exact_mut(4).zip(sum.chunks_exact(4)) {
            let value = |i: usize| (s[i] + round) >> (12 + BITS);
            // A color with less than full cover holds no more than that.
            let cover = value(3).clamp(0, 255);
            for (c, p) in pixel.iter_mut().enumerate() {
                *p = value(c).clamp(0, cover) as u8;
            }
        }
    }
}

/// What the desktop says about a monitor: its name and its real pixels.
#[derive(Clone, Debug, Default, PartialEq)]
struct Output {
    name: String,
    size: (i32, i32),
    turned: bool,
}

/// Asks the desktop for its monitors.
fn outputs() -> Option<Vec<Output>> {
    let name = PathBuf::from(std::env::var_os("WAYLAND_DISPLAY").filter(|n| !n.is_empty())?);
    let path = if name.is_absolute() {
        name
    } else {
        PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?).join(name)
    };
    let mut socket = UnixStream::connect(path).ok()?;
    // A desktop that hangs keeps the window as it is.
    socket
        .set_read_timeout(Some(Duration::from_millis(300)))
        .ok()?;
    socket
        .set_write_timeout(Some(Duration::from_millis(300)))
        .ok()?;
    ask(&mut socket)
}

/// The display is object 1. Its registry becomes 2 and the answer that ends the first round 3. The
/// monitors follow from 4 on, and then the answer that ends the second. Numbers leave no gap.
fn ask(socket: &mut (impl Read + Write)) -> Option<Vec<Output>> {
    let request = |object: u32, code: u32, body: &[u8]| {
        let size = (8 + body.len() as u32) << 16 | code;
        [&object.to_ne_bytes()[..], &size.to_ne_bytes(), body].concat()
    };
    let word = |n: u32| n.to_ne_bytes();
    let first = [request(1, 1, &word(2)), request(1, 0, &word(3))].concat();
    socket.write_all(&first).ok()?;
    let mut found: Vec<Output> = Vec::new();
    let mut done = 0;
    // As many as a desk holds, and more news than they need.
    for _ in 0..4096 {
        let mut head = [0; 8];
        socket.read_exact(&mut head).ok()?;
        let number = |bytes: &[u8], i: usize| {
            let part = bytes.get(i * 4..i * 4 + 4)?;
            Some(u32::from_ne_bytes(part.try_into().ok()?))
        };
        let (object, size) = (number(&head, 0)?, number(&head, 1)?);
        let mut body = vec![0; ((size >> 16) as usize).checked_sub(8)?];
        socket.read_exact(&mut body).ok()?;
        let text = |i: usize| {
            let long = number(&body, i)? as usize;
            let bytes = body.get(i * 4 + 4..)?.get(..long.checked_sub(1)?)?;
            Some(String::from_utf8_lossy(bytes).into_owned())
        };
        match (object, size & 0xffff) {
            // The display refuses something.
            (1, 0) => return None,
            // The registry names what the desktop has.
            (2, 0) if done == 0 && text(1)? == "wl_output" && found.len() < 32 => {
                let version = number(&body, body.len() / 4 - 1)?;
                if version < 4 {
                    return None;
                }
                found.push(Output::default());
                let name = b"wl_output\0\0\0";
                let mut bind = [word(number(&body, 0)?), word(10)].concat();
                bind.extend_from_slice(name);
                bind.extend(word(4));
                bind.extend(word(found.len() as u32 + 3));
                socket.write_all(&request(2, 0, &bind)).ok()?;
            }
            (3, 0) => {
                done = found.len() as u32 + 4;
                socket.write_all(&request(1, 0, &word(done))).ok()?;
            }
            (4.., 0) if object == done => return Some(found),
            (4.., code) => {
                let Some(output) = found.get_mut(object as usize - 4) else {
                    continue;
                };
                match code {
                    // Its place, then two names, and how it is turned.
                    0 => output.turned = number(&body, body.len() / 4 - 1)? & 1 == 1,
                    // The mode in use.
                    1 if number(&body, 0)? & 1 == 1 => {
                        output.size = (number(&body, 1)? as i32, number(&body, 2)? as i32);
                    }
                    4 => output.name = text(0)?,
                    _ => {}
                }
            }
            _ => {}
        }
    }
    None
}

/// `XRRMonitorInfo`.
#[repr(C)]
struct Monitor {
    name: Xid,
    primary: c_int,
    automatic: c_int,
    outputs: c_int,
    x: c_int,
    y: c_int,
    width: c_int,
    height: c_int,
    millimeters: [c_int; 2],
    list: *mut c_ulong,
}

/// The monitors of a Plasma or GNOME desktop where some show X11 programs smaller than they draw.
/// Empty anywhere else.
pub(super) fn screens(conn: &Conn) -> Vec<Screen> {
    let mutter = conn.is_mutter();
    if !mutter && !conn.is_kwin() {
        return Vec::new();
    }
    let seen = monitors(conn).unwrap_or_default();
    if seen.len() < 2 {
        return Vec::new();
    }
    let all = outputs().map_or_else(Vec::new, |all| join(&seen, &all));
    if mutter { halves(all) } else { all }
}

/// The monitors as Mutter fills them: what is not half the size keeps the pixels of X11.
fn halves(mut all: Vec<Screen>) -> Vec<Screen> {
    for screen in &mut all {
        screen.whole = true;
        if (screen.shrink - 2.).abs() > 0.001 {
            screen.shrink = 1.;
        }
    }
    if all.iter().all(|s| s.shrink < LEAST) {
        all.clear();
    }
    all
}

fn join(seen: &[(String, [i32; 4])], outputs: &[Output]) -> Vec<Screen> {
    let mut all = Vec::with_capacity(seen.len());
    for (name, edges) in seen {
        let Some(output) = outputs.iter().find(|o| o.name == *name) else {
            return Vec::new();
        };
        let real = if output.turned {
            output.size.1
        } else {
            output.size.0
        };
        if real <= 0 {
            return Vec::new();
        }
        let shrink = (edges[2] - edges[0]) as f32 / real as f32;
        all.push(Screen {
            edges: *edges,
            shrink,
            whole: false,
        });
    }
    if all.iter().all(|s| s.shrink < LEAST) {
        all.clear();
    }
    all
}

fn monitors(conn: &Conn) -> Option<Vec<(String, [i32; 4])>> {
    type Get = unsafe extern "C" fn(Handle, Xid, c_int, *mut c_int) -> *mut Monitor;
    type Free = unsafe extern "C" fn(*mut Monitor);
    type Name = unsafe extern "C" fn(Handle, c_ulong) -> *mut c_char;
    let library = Library::open(&[c"libXrandr.so.2", c"libXrandr.so"])?;
    let get: Get = library.symbol(c"XRRGetMonitors")?;
    let free: Free = library.symbol(c"XRRFreeMonitors")?;
    let x11 = Library::open(&[c"libX11.so.6", c"libX11.so"])?;
    let name: Name = x11.symbol(c"XGetAtomName")?;
    let mut count = 0;
    // SAFETY: the signatures of the two libraries, on a live connection. What they return is
    // copied before it is given back.
    unsafe {
        let list = get(conn.display, conn.root, 1, &mut count);
        if list.is_null() {
            return None;
        }
        let all = std::slice::from_raw_parts(list, count.max(0) as usize);
        let all = all.iter().map(|m| {
            let text = name(conn.display, m.name);
            let words = if text.is_null() {
                CString::default()
            } else {
                let words = CStr::from_ptr(text).to_owned();
                (conn.x.XFree)(text.cast());
                words
            };
            let edges = [m.x, m.y, m.x + m.width, m.y + m.height];
            (words.to_string_lossy().into_owned(), edges)
        });
        let all = all.collect();
        free(list);
        Some(all)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What KWin shows of the enlarged picture.
    fn shrunk(from: &[u8], many: (u32, u32), few: (u32, u32)) -> Vec<f32> {
        let mix = |n: u32, few: u32, many: u32| {
            let at = ((n as f32 + 0.5) * many as f32 / few as f32 - 0.5).max(0.);
            let first = at as u32;
            (first, (first + 1).min(many - 1), at.fract())
        };
        let mut out = Vec::new();
        for y in 0..few.1 {
            let (top, low, down) = mix(y, few.1, many.1);
            for x in 0..few.0 {
                let (left, right, over) = mix(x, few.0, many.0);
                for c in 0..4 {
                    let at = |x: u32, y: u32| f32::from(from[((y * many.0 + x) * 4 + c) as usize]);
                    let row = |y| at(left, y) * (1. - over) + at(right, y) * over;
                    out.push(row(top) * (1. - down) + row(low) * down);
                }
            }
        }
        out
    }

    /// Dark strokes with soft sides on a light page, as text has them, or light ones on dark.
    fn strokes((w, h): (u32, u32), dark: bool) -> Vec<u8> {
        let mut out = Vec::new();
        for y in 0..h {
            for x in 0..w {
                let ink = match ((x * 7 + y / 9 * 5) % 23, y % 9) {
                    (0..=4, 1..=7) => 1.,
                    (5..=8, 1..=7) => 0.4,
                    _ => 0.,
                };
                let (page, text) = if dark { (28., 235.) } else { (255., 25.) };
                let value = (page + (text - page) * ink) as u8;
                out.extend([value, value, value / 2, 255]);
            }
        }
        out
    }

    fn off(a: &[f32], b: &[u8]) -> f32 {
        let sum: f32 = a
            .iter()
            .zip(b)
            .map(|(a, b)| (a - f32::from(*b)).abs())
            .sum();
        sum / b.len() as f32
    }

    #[test]
    fn what_a_monitor_shows_smaller_looks_as_drawn_for_it() {
        let few = (120, 90);
        // The larger size, and how far off a pixel may be on average, of 255.
        for (many, most) in [
            ((240, 180), 0.01),
            ((300, 225), 0.01),
            ((210, 158), 1.),
            ((180, 135), 6.),
            ((160, 120), 6.),
            ((150, 113), 9.),
            ((137, 103), 12.),
        ] {
            for is_dark in [false, true] {
                let drawing = strokes(few, is_dark);
                let mut all = Enlarged::new(few, many);
                let whole = all.take(&drawing, &[(0, 0, few.0, few.1)]);
                assert_eq!(whole, [(0, 0, many.0, many.1)]);
                let far = off(&shrunk(&all.pixels, many, few), &drawing);
                assert!(far <= most, "{many:?} dark {is_dark}: {far}");
            }
        }
    }

    #[test]
    fn a_change_leads_to_the_same_picture_as_all_of_it_anew() {
        let few = (90, 70);
        for many in [(180, 140), (135, 105), (113, 88)] {
            let before = strokes(few, true);
            let mut after = before.clone();
            for (y, x) in (20..33).flat_map(|y| (40..58).map(move |x| (y, x))) {
                let at = (y * few.0 as usize + x) * 4;
                after[at..at + 3].copy_from_slice(&[200, 30, (x * 4) as u8]);
            }
            let all = [(0, 0, few.0, few.1)];
            let (mut part, mut whole) = (Enlarged::new(few, many), Enlarged::new(few, many));
            part.take(&before, &all);
            let told = part.take(&after, &[(40, 20, 18, 13)]);
            whole.take(&after, &all);
            assert!(part.pixels == whole.pixels, "{many:?}");
            let (.., w, h) = told[0];
            assert!(w < 45 && h < 40, "{many:?}: {told:?}");
        }
    }

    #[test]
    fn plain_and_see_through_areas_keep_their_color() {
        let (few, many) = ((40, 30), (50, 38));
        let mut all = Enlarged::new(few, many);
        let drawing = [90, 60, 30, 128].repeat(1200);
        all.take(&drawing, &[(0, 0, 40, 30)]);
        assert!(all.pixels.chunks_exact(4).all(|p| p == [90, 60, 30, 128]));
        // No color is stronger than its cover, or it would shine.
        let edge: Vec<u8> = (0..1200)
            .flat_map(|i| {
                if i % 5 < 2 {
                    [200, 200, 200, 200]
                } else {
                    [0; 4]
                }
            })
            .collect();
        all.take(&edge, &[(0, 0, 40, 30)]);
        assert!(all.pixels.chunks_exact(4).all(|p| p[0] <= p[3]));
    }

    #[test]
    fn a_window_is_drawn_for_the_monitor_it_lies_on() {
        // A plain monitor beside one with twice the pixels, as Plasma tells X11.
        let output = |name: &str, size, turned| Output {
            name: name.into(),
            size,
            turned,
        };
        let seen = [
            ("DP-1".to_owned(), [0, 0, 3840, 2160]),
            ("eDP-1".to_owned(), [3840, 0, 6720, 1800]),
        ];
        let known = [
            output("eDP-1", (2880, 1800), false),
            output("DP-1", (1920, 1080), false),
        ];
        let screens = join(&seen, &known);
        let on = |at, size| fit(&screens, at, size);
        let half = |w, h| {
            let size = (w, h);
            Some(Fit { size, shrink: 2. })
        };
        assert_eq!(on((100, 100), (1000, 800)), half(500, 400));
        assert_eq!(on((-40, 100), (1000, 800)), half(500, 400));
        assert_eq!(on((100, 100), (301, 200)), half(151, 100));
        assert_eq!(on((4000, 100), (1000, 800)), None, "the larger one");
        assert_eq!(on((3500, 100), (1000, 800)), None, "both");
        assert_eq!(on((9000, 100), (1000, 800)), None, "none");
        // One that stands upright.
        let upright = join(
            &[("DP-1".to_owned(), [0, 0, 1620, 2880]), seen[1].clone()],
            &[output("DP-1", (1920, 1080), true), known[0].clone()],
        );
        assert_eq!(upright[0].shrink, 1.5);
        // The same everywhere, or one that nobody knows.
        assert_eq!(join(&seen[1..], &known), []);
        assert_eq!(join(&seen, &known[..1]), []);
    }

    #[test]
    fn gnome_gets_two_pixels_for_one_and_nothing_between() {
        let output = |name: &str, size| Output {
            name: name.into(),
            size,
            turned: false,
        };
        // As GNOME 51 tells X11 of a plain monitor beside a laptop at 125 %.
        let seen = [
            ("DP-1".to_owned(), [0, 0, 3840, 2160]),
            ("eDP-1".to_owned(), [3840, 0, 8448, 2880]),
        ];
        let known = [
            output("DP-1", (1920, 1080)),
            output("eDP-1", (2880, 1800)),
        ];
        let screens = halves(join(&seen, &known));
        let half = Some(Fit {
            size: (500, 400),
            shrink: 2.,
        });
        assert_eq!(fit(&screens, (101, 100), (1000, 800)), half);
        assert_eq!(fit(&screens, (100, 100), (1001, 800)), None);
        assert_eq!(fit(&screens, (4000, 100), (1000, 800)), None);
        assert_eq!(halves(join(&seen[1..], &known)), []);
        // The picture has every pixel twice, whatever filter shrinks it.
        let few = (120, 90);
        let drawing = strokes(few, true);
        let mut all = Enlarged::new(few, (240, 180));
        all.take(&drawing, &[(0, 0, few.0, few.1)]);
        for (i, pixel) in all.pixels.chunks_exact(4).enumerate() {
            let at = (i / 240 / 2 * 120 + i % 240 / 2) * 4;
            assert_eq!(pixel, &drawing[at..at + 4], "{i}");
        }
    }

    /// A desktop that says what it has once it is asked.
    struct Desktop {
        says: std::collections::VecDeque<u8>,
        asked: Vec<u32>,
    }
    impl Desktop {
        fn event(&mut self, object: u32, code: u32, body: &[&[u8]]) {
            let body = body.concat();
            self.says.extend(object.to_ne_bytes());
            let size = (8 + body.len() as u32) << 16 | code;
            self.says.extend(size.to_ne_bytes());
            self.says.extend(body);
        }
    }
    impl Read for Desktop {
        fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
            self.says.read(out)
        }
    }
    impl Write for Desktop {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            let words = bytes.chunks_exact(4);
            let words: Vec<_> = words
                .map(|w| u32::from_ne_bytes([w[0], w[1], w[2], w[3]]))
                .collect();
            let word = u32::to_ne_bytes;
            let text = |t: &str| {
                let mut out = word(t.len() as u32 + 1).to_vec();
                out.extend(t.as_bytes());
                out.resize((out.len() + 1).next_multiple_of(4), 0);
                out
            };
            let mut at = 0;
            while at < words.len() {
                let (object, size) = (words[at], words[at + 1]);
                let last = words[at + (size >> 18) as usize - 1];
                match (object, size & 0xffff) {
                    (1, 1) => {
                        for (name, kind) in [(7, "wl_shm"), (8, "wl_output"), (9, "wl_output")] {
                            self.event(last, 0, &[&word(name), &text(kind), &word(4)]);
                        }
                    }
                    (1, 0) if last == 3 => self.event(3, 0, &[&word(0)]),
                    // Numbers without a gap, or a real desktop ends the connection.
                    (1, 0) => {
                        assert_eq!(self.asked, [4, 5]);
                        for (object, name, turned) in [(4, "eDP-1", 0), (5, "DP-1", 3)] {
                            let place = [word(0), word(0), word(300), word(200), word(0)];
                            let maker = [text("Maker"), text("Model"), word(turned).to_vec()];
                            self.event(object, 0, &[&place.concat(), &maker.concat()]);
                            let mode = |on: u32, w: u32, h: u32| {
                                [word(on), word(w), word(h), word(60_000)].concat()
                            };
                            self.event(object, 1, &[&mode(3, 2560, 1440)]);
                            self.event(object, 1, &[&mode(0, 640, 480)]);
                            self.event(object, 4, &[&text(name)]);
                            self.event(object, 2, &[]);
                        }
                        self.event(last, 0, &[&word(0)]);
                    }
                    _ => self.asked.push(last),
                }
                at += (size >> 18) as usize;
            }
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn the_desktop_tells_the_real_pixels_of_its_monitors() {
        let mut desktop = Desktop {
            says: Default::default(),
            asked: Vec::new(),
        };
        let all = ask(&mut desktop).expect("an answer");
        let size = (2560, 1440);
        let one = |name: &str, turned| Output {
            name: name.into(),
            size,
            turned,
        };
        assert_eq!(all, [one("eDP-1", false), one("DP-1", true)]);
        // One that says nothing.
        assert_eq!(ask(&mut std::io::Cursor::new(vec![0; 4])), None);
    }
}
