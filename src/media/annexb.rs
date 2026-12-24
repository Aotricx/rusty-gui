//! H.264 between start codes, as AVI has it. QuickTime wants the parameters in front and a
//! length before each part, and AVI does not say when a picture is shown, only the pictures do.
use super::bits::Bits;
use super::mov::atom;

#[derive(Default)]
pub(super) struct Reader {
    /// An `avcC` the file had. The parts have lengths already.
    ready: Option<Vec<u8>>,
    order: Option<Order>,
    before: (i64, i64),
}
/// How the pictures say when they are shown.
#[derive(Clone, Copy)]
struct Order {
    /// Bits of the picture number.
    number: u32,
    /// Bits of the position, unless pictures are shown as they come.
    position: Option<u32>,
    planes: bool,
    fields: bool,
}

/// The parts between start codes.
fn parts(packet: &[u8]) -> impl Iterator<Item = &[u8]> {
    let mut at = start(packet, 0).map(|v| v + 3);
    std::iter::from_fn(move || {
        loop {
            let from = at?;
            let next = start(packet, from);
            at = next.map(|v| v + 3);
            let mut part = &packet[from..next.unwrap_or(packet.len())];
            while let Some((0, rest)) = part.split_last() {
                part = rest;
            }
            if !part.is_empty() {
                return Some(part);
            }
        }
    })
}
fn start(bytes: &[u8], from: usize) -> Option<usize> {
    bytes[from..]
        .windows(3)
        .position(|w| w == [0, 0, 1])
        .map(|i| i + from)
}
/// Without the bytes that keep start codes out of the content.
fn plain(part: &[u8], most: usize) -> Vec<u8> {
    let mut out = Vec::new();
    for &b in part.iter().take(most) {
        if !(b == 3 && out.ends_with(&[0, 0])) {
            out.push(b);
        }
    }
    out
}

impl Reader {
    /// `extra` is what the header of the file holds for the decoder.
    pub fn new(extra: &[u8]) -> Self {
        Self {
            ready: (extra.first() == Some(&1) && extra.len() > 6).then(|| extra.to_vec()),
            ..Self::default()
        }
    }
    /// The `avcC` box, from the first picture that has the parameters.
    pub fn config(&mut self, packet: &[u8]) -> Option<Vec<u8>> {
        if let Some(ready) = &self.ready {
            return Some(atom(b"avcC", &[ready]));
        }
        let find = |kind: u8| parts(packet).find(|p| p[0] & 31 == kind);
        let (sps, pps) = (find(7)?, find(8)?);
        let mut b = Bits::new(&[]);
        let content = plain(sps, sps.len());
        let more = Order::read(&content, &mut b)?;
        self.order = Some(more.0);
        let size = |p: &[u8]| u16::try_from(p.len()).ok().map(u16::to_be_bytes);
        let mut own = vec![1, *sps.get(1)?, *sps.get(2)?, *sps.get(3)?, 0xff, 0xe1];
        own.extend(size(sps)?);
        own.extend(sps);
        own.push(1);
        own.extend(size(pps)?);
        own.extend(pps);
        if let Some([chroma, luma_depth, chroma_depth]) = more.1 {
            own.extend([0xfc | chroma, 0xf8 | luma_depth, 0xf8 | chroma_depth, 0]);
        }
        Some(atom(b"avcC", &[&own]))
    }
    /// The packet with lengths instead of start codes.
    pub fn convert(&self, packet: &[u8], out: &mut Vec<u8>) {
        out.clear();
        if self.ready.is_some() {
            return out.extend(packet);
        }
        for part in parts(packet) {
            out.extend((part.len() as u32).to_be_bytes());
            out.extend(part);
        }
    }
    /// Whether the picture stands alone, and its place among those since the last such picture.
    /// Places count in any steps.
    pub fn place(&mut self, packet: &[u8]) -> (bool, Option<i64>) {
        let slice = if self.ready.is_some() {
            let mut rest = packet;
            loop {
                let Some((size, more)) = rest.split_first_chunk::<4>() else {
                    break None;
                };
                let Some(part) = more.get(..u32::from_be_bytes(*size) as usize) else {
                    break None;
                };
                match part.first() {
                    Some(kind) if matches!(kind & 31, 1 | 5) => break Some(part),
                    _ => rest = &more[part.len()..],
                }
            }
        } else {
            parts(packet).find(|p| matches!(p[0] & 31, 1 | 5))
        };
        let Some(slice) = slice else {
            return (false, None);
        };
        let alone = slice[0] & 31 == 5;
        let Some((order, bits)) = self.order.and_then(|o| Some((o, o.position?))) else {
            return (alone, None);
        };
        let content = plain(&slice[1..], 40);
        let mut b = Bits::new(&content);
        for _ in 0..3 {
            b.golomb();
        }
        if order.planes {
            b.skip(2);
        }
        b.take(order.number);
        if order.fields && b.bit() {
            b.skip(1);
        }
        if alone {
            b.golomb();
            self.before = (0, 0);
        }
        let low = i64::from(b.take(bits));
        // The upper part follows from the picture before.
        let (high, last) = self.before;
        let span = 1 << bits;
        let high = if low < last && last - low >= span / 2 {
            high + span
        } else if low > last && low - last > span / 2 {
            high - span
        } else {
            high
        };
        if slice[0] & 0x60 != 0 {
            self.before = (high, low);
        }
        (alone, Some(high + low))
    }
}
impl Order {
    /// Also the kind of color and the depths, which stand in the header of better profiles.
    fn read<'a>(sps: &'a [u8], b: &mut Bits<'a>) -> Option<(Self, Option<[u8; 3]>)> {
        *b = Bits::new(sps);
        b.skip(8);
        let profile = b.take(8);
        b.skip(16);
        b.golomb();
        let (mut planes, mut more) = (false, None);
        if matches!(
            profile,
            100 | 110 | 122 | 244 | 44 | 83 | 86 | 118 | 128 | 138 | 139 | 134 | 135
        ) {
            let chroma = b.golomb();
            if chroma == 3 {
                planes = b.bit();
            }
            let depths = [b.golomb(), b.golomb()];
            more = Some([chroma as u8 & 3, depths[0] as u8 & 7, depths[1] as u8 & 7]);
            b.skip(1);
            if b.bit() {
                for i in 0..if chroma == 3 { 12 } else { 8 } {
                    if b.bit() {
                        let (mut last, mut next) = (8i32, 8i32);
                        for _ in 0..if i < 6 { 16 } else { 64 } {
                            if next != 0 {
                                next = (last.wrapping_add(b.signed())) & 255;
                            }
                            last = if next == 0 { last } else { next };
                        }
                    }
                }
            }
        }
        let number = b.golomb() + 4;
        let kind = b.golomb();
        let position = (kind == 0).then(|| b.golomb() + 4);
        if kind == 1 {
            b.skip(1);
            b.signed();
            b.signed();
            for _ in 0..b.golomb().min(255) {
                b.signed();
            }
        }
        b.golomb();
        b.skip(1);
        b.golomb();
        b.golomb();
        let fields = !b.bit();
        if b.over() || number > 16 || position.is_some_and(|v| v > 16) {
            return None;
        }
        Some((
            Self {
                number,
                position,
                planes,
                fields,
            },
            more,
        ))
    }
}
