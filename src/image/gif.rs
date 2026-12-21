//! Streaming GIF87a and GIF89a decoding.
use super::{ImageData, ImageError::*, MAX_IMAGE_BYTES, Result, buffer, check_size, length};
use std::{io::Read, sync::Arc};

const MAX_PASS_BYTES: usize = 1024 * 1024 * 1024;
const MAX_FRAMES: usize = 4096;
const MAX_SCREEN_BYTES: usize = 64 * 1024 * 1024;

/// One complete composited GIF frame, before its disposal takes effect.
#[derive(Debug)]
pub struct GifFrame {
    /// Logical screen in straight-alpha RGBA8.
    pub image: Arc<ImageData>,
    /// Original delay in milliseconds, without a browser playback floor.
    pub delay_ms: u32,
}

#[derive(Default)]
struct Control {
    disposal: u8,
    delay_ms: u32,
    transparent: Option<u8>,
}

struct Clear {
    x: usize,
    y: usize,
    w: usize,
    h: usize,
    bg: [u8; 4],
}

/// A forward-only GIF reader. No seeking or compressed frame cache is required.
///
/// Each pass accepts at most 256 MiB of input, 64 MiB per logical RGBA screen,
/// 4096 frames and 1 GiB of cumulative full-screen RGBA, including partial
/// frames. Excess returns [`ImageError::TooLarge`](super::ImageError::TooLarge).
/// The decoder keeps at most one screen between calls. The caller owns returned
/// frames. I/O errors (including premature EOF) are treated as invalid input.
pub struct GifDecoder<R> {
    input: Input<R>,
    width: usize,
    height: usize,
    global: Vec<u8>,
    background: u8,
    control: Control,
    loops: Option<u16>,
    canvas: Option<Arc<ImageData>>,
    clear: Option<Clear>,
    count: usize,
    pending: bool,
    ended: bool,
}

/// Starts lazy decoding from a borrowed GIF. Read through `Ok(None)` to
/// validate the entire stream. [`super::decode`] returns only its first image.
pub fn decode_gif(bytes: &[u8]) -> Result<GifDecoder<&[u8]>> {
    check_size(bytes)?;
    GifDecoder::new(bytes)
}

struct Input<R> {
    reader: R,
    remaining: usize,
}

impl<R: Read> Input<R> {
    fn read(&mut self, dest: &mut [u8]) -> Result<()> {
        self.remaining = self.remaining.checked_sub(dest.len()).ok_or(TooLarge)?;
        self.reader.read_exact(dest).map_err(|_| Invalid)
    }

    fn bytes<const N: usize>(&mut self) -> Result<[u8; N]> {
        let mut bytes = [0; N];
        self.read(&mut bytes)?;
        Ok(bytes)
    }

    fn byte(&mut self) -> Result<u8> {
        Ok(self.bytes::<1>()?[0])
    }

    fn word(&mut self) -> Result<usize> {
        Ok(u16::from_le_bytes(self.bytes()?) as usize)
    }

    fn palette(&mut self, flags: u8) -> Result<Vec<u8>> {
        if flags & 128 == 0 {
            return Ok(Vec::new());
        }
        let mut colors = vec![0; 6 << (flags & 7)];
        self.read(&mut colors)?;
        Ok(colors)
    }

    fn skip_blocks(&mut self) -> Result<()> {
        let mut scratch = [0; 255];
        loop {
            let n = self.byte()? as usize;
            if n == 0 {
                return Ok(());
            }
            self.read(&mut scratch[..n])?;
        }
    }
}

fn color(table: &[u8], index: u8) -> Result<[u8; 4]> {
    let start = 3 * index as usize;
    let rgb = table.get(start..start + 3).ok_or(Invalid)?;
    Ok([rgb[0], rgb[1], rgb[2], 255])
}

impl<R: Read> GifDecoder<R> {
    /// Reads the header, global palette and extensions up to the first image marker.
    pub fn new(reader: R) -> Result<Self> {
        let mut input = Input {
            reader,
            remaining: MAX_IMAGE_BYTES,
        };
        if !matches!(&input.bytes()?, b"GIF87a" | b"GIF89a") {
            return Err(Unsupported);
        }
        let width = input.word()?;
        let height = input.word()?;
        if length(width as u32, height as u32)? > MAX_SCREEN_BYTES {
            return Err(TooLarge);
        }
        let [flags, background, _aspect] = input.bytes()?;
        let global = input.palette(flags)?;
        let mut decoder = Self {
            input,
            width,
            height,
            global,
            background,
            control: Control::default(),
            loops: None,
            canvas: None,
            clear: None,
            count: 0,
            pending: false,
            ended: false,
        };
        if !decoder.has_next_frame()? {
            return Err(Invalid);
        }
        Ok(decoder)
    }

    /// NETSCAPE repeat count seen so far. Absent means one play, zero repeats
    /// indefinitely, positive values count repeats after the initial play.
    pub fn loop_count(&self) -> Option<u16> {
        self.loops
    }

    fn extension(&mut self) -> Result<()> {
        let input = &mut self.input;
        match input.byte()? {
            0xf9 => {
                let [4, flags, lo, hi, key, 0] = input.bytes()? else {
                    return Err(Invalid);
                };
                self.control = Control {
                    disposal: (flags >> 2) & 7,
                    delay_ms: u32::from(u16::from_le_bytes([lo, hi])) * 10,
                    transparent: (flags & 1 != 0).then_some(key),
                };
                return Ok(());
            }
            0xff => {
                if input.byte()? != 11 {
                    return Err(Invalid);
                }
                if matches!(&input.bytes()?, b"NETSCAPE2.0" | b"ANIMEXTS1.0") {
                    let [3, 1, lo, hi] = input.bytes()? else {
                        return Err(Invalid);
                    };
                    self.loops = Some(u16::from_le_bytes([lo, hi]));
                }
            }
            // Plain text consumes a graphic control but isn't a raster image.
            0x01 => self.control = Control::default(),
            _ => {}
        }
        input.skip_blocks()
    }

    /// Reads intervening extensions and checks for another image without decoding
    /// its descriptor or pixels. Returns false at the trailer or after an error.
    pub fn has_next_frame(&mut self) -> Result<bool> {
        if self.pending || self.ended {
            return Ok(self.pending);
        }
        self.ended = true;
        loop {
            match self.input.byte()? {
                0x21 => self.extension()?,
                0x3b => return Ok(false),
                0x2c => {
                    let size = self.width * self.height * 4;
                    if self.count >= MAX_FRAMES || self.count >= MAX_PASS_BYTES / size {
                        return Err(TooLarge);
                    }
                    self.pending = true;
                    self.ended = false;
                    return Ok(true);
                }
                _ => return Err(Invalid),
            }
        }
    }

    /// Decodes exactly one image through its data terminator, without waiting
    /// for the next frame. Returns `Ok(None)` at the trailer or after an error.
    pub fn next_frame(&mut self) -> Result<Option<GifFrame>> {
        if !self.has_next_frame()? {
            return Ok(None);
        }
        self.pending = false;
        self.ended = true;
        let input = &mut self.input;
        let (x, y, w, h) = (input.word()?, input.word()?, input.word()?, input.word()?);
        if w == 0 || h == 0 || x + w > self.width || y + h > self.height {
            return Err(Invalid);
        }
        let flags = input.byte()?;
        let local = input.palette(flags)?;
        let table = if local.is_empty() {
            &self.global
        } else {
            &local
        };
        if table.is_empty() {
            return Err(Invalid);
        }
        let control = std::mem::take(&mut self.control);
        // Transparent graphics clear to transparent rather than painting an
        // opaque logical-screen background over the embedding surface.
        let bg = if control.transparent.is_some() || self.global.is_empty() {
            [0; 4]
        } else {
            color(&self.global, self.background)?
        };
        let size = self.width * self.height * 4;
        // Defer background disposal until the next frame so we can share the
        // immutable result with the renderer instead of keeping a second copy.
        let mut pixels = buffer(size)?;
        if let Some(base) = &self.canvas {
            pixels.extend_from_slice(base.rgba());
        } else {
            pixels.resize(size, 0);
            if self.count == 0 {
                self.clear = Some(Clear {
                    x: 0,
                    y: 0,
                    w: self.width,
                    h: self.height,
                    bg,
                });
            }
        }
        if let Some(clear) = &self.clear {
            for row in clear.y..clear.y + clear.h {
                let start = (row * self.width + clear.x) * 4;
                for pixel in pixels[start..start + clear.w * 4].chunks_exact_mut(4) {
                    pixel.copy_from_slice(&clear.bg);
                }
            }
        }
        let passes: &[(usize, usize)] = if flags & 64 != 0 {
            &[(0, 8), (4, 8), (2, 4), (1, 2)]
        } else {
            &[(0, 1)]
        };
        let rows = passes
            .iter()
            .flat_map(|&(start, step)| (start..h).step_by(step));
        let mut offsets = rows.flat_map(|row| {
            let first = (y + row) * self.width + x;
            first..first + w
        });
        lzw(input, |index| {
            let offset = offsets.next().ok_or(Invalid)? * 4;
            if Some(index) != control.transparent {
                pixels[offset..offset + 4].copy_from_slice(&color(table, index)?);
            }
            Ok(())
        })?;
        if offsets.next().is_some() {
            return Err(Invalid);
        }
        let image =
            Arc::new(ImageData::new(self.width as u32, self.height as u32, pixels).ok_or(Invalid)?);
        // Restore-previous leaves both the old base and any pending clear intact.
        if control.disposal != 3 {
            self.canvas = Some(image.clone());
            self.clear = (control.disposal == 2).then_some(Clear { x, y, w, h, bg });
        }
        self.count += 1;
        self.ended = false;
        Ok(Some(GifFrame {
            image,
            delay_ms: control.delay_ms,
        }))
    }
}

// LSB-first codes span arbitrary sub-block boundaries. Only one sub-block and
// the fixed 12-bit dictionary are resident, even for very long clear runs.
fn lzw(input: &mut Input<impl Read>, mut emit: impl FnMut(u8) -> Result<()>) -> Result<()> {
    let min = input.byte()?;
    if !(2..=8).contains(&min) {
        return Err(Invalid);
    }
    let clear = 1usize << min;
    let end = clear + 1;
    let mut width = min + 1;
    let mut next = end + 1;
    let mut prev = None;
    let mut prefix = [0u16; 4096];
    let mut suffix = [0u8; 4096];
    let mut stack = [0u8; 4096];
    let mut block = [0; 255];
    let (mut pos, mut len) = (0, 0);
    let (mut bits, mut count) = (0usize, 0);
    loop {
        while count < width {
            if pos == len {
                len = input.byte()? as usize;
                if len == 0 {
                    return Err(Invalid);
                }
                input.read(&mut block[..len])?;
                pos = 0;
            }
            bits |= (block[pos] as usize) << count;
            count += 8;
            pos += 1;
        }
        let code = bits & ((1 << width) - 1);
        bits >>= width;
        count -= width;
        if code == end {
            return input.skip_blocks();
        }
        if code == clear {
            next = end + 1;
            width = min + 1;
            prev = None;
            continue;
        }
        if code > next {
            return Err(Invalid);
        }
        // The not-yet-inserted code denotes previous + first(previous).
        let mut entry = if code == next {
            prev.ok_or(Invalid)?
        } else {
            code
        };
        let mut depth = 0;
        // Each prefix points strictly backwards, so depth is below 4096.
        while entry >= clear {
            stack[depth] = suffix[entry];
            depth += 1;
            entry = prefix[entry] as usize;
        }
        let first = entry as u8;
        emit(first)?;
        for &index in stack[..depth].iter().rev() {
            emit(index)?;
        }
        if code == next {
            emit(first)?;
        }
        if let Some(previous) = prev {
            if next < 4096 {
                prefix[next] = previous as u16;
                suffix[next] = first;
                next += 1;
                if next == 1 << width && width < 12 {
                    width += 1;
                }
            }
        }
        prev = Some(code);
    }
}
