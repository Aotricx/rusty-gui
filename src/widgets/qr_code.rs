//! Pure-Rust QR code matrix encoder and accessible widget.
use crate::{
    Canvas, Color, Constraints, Event, EventResponse, LayoutNode, Rect, Size, Theme, UiContext,
    Widget, WidgetId, WidgetRole,
};

/// QR Reed-Solomon redundancy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorCorrection {
    /// Low.
    L,
    /// Medium (default for text).
    M,
    /// Quartile.
    Q,
    /// High.
    H,
}
/// The payload exceeds version 10 at the selected level.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DataTooLong;
impl std::fmt::Display for DataTooLong {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("payload exceeds QR version 10 capacity")
    }
}
impl std::error::Error for DataTooLong {}

// QR Model 2, versions 1..=10: (data codewords, blocks, parity words per block)
// in L, M, Q, H order. Long blocks follow short blocks.
const BLOCKS: [[(usize, usize, usize); 4]; 10] = [
    [(19, 1, 7), (16, 1, 10), (13, 1, 13), (9, 1, 17)],
    [(34, 1, 10), (28, 1, 16), (22, 1, 22), (16, 1, 28)],
    [(55, 1, 15), (44, 1, 26), (34, 2, 18), (26, 2, 22)],
    [(80, 1, 20), (64, 2, 18), (48, 2, 26), (36, 4, 16)],
    [(108, 1, 26), (86, 2, 24), (62, 4, 18), (46, 4, 22)],
    [(136, 2, 18), (108, 4, 16), (76, 4, 24), (60, 4, 28)],
    [(156, 2, 20), (124, 4, 18), (88, 6, 18), (66, 5, 26)],
    [(194, 2, 24), (154, 4, 22), (110, 6, 22), (86, 6, 26)],
    [(232, 2, 30), (182, 5, 22), (132, 8, 20), (100, 8, 24)],
    [(274, 4, 18), (216, 5, 26), (154, 8, 24), (122, 8, 28)],
];

fn mul(mut a: u8, mut b: u8) -> u8 {
    let mut product = 0;
    while b != 0 {
        if b & 1 != 0 {
            product ^= a;
        }
        a = (a << 1) ^ if a & 128 != 0 { 0x1d } else { 0 };
        b >>= 1;
    }
    product
}
fn parity(data: &[u8], degree: usize) -> Vec<u8> {
    // Build the monic polynomial with roots alpha^0 through alpha^(degree-1).
    let mut poly = vec![1];
    let mut root = 1;
    for _ in 0..degree {
        poly.push(0);
        for i in (1..poly.len()).rev() {
            poly[i] ^= mul(poly[i - 1], root);
        }
        root = mul(root, 2);
    }
    let mut rem = vec![0; degree];
    for &byte in data {
        let coeff = byte ^ rem[0];
        rem.rotate_left(1);
        rem[degree - 1] = 0;
        for (r, &factor) in rem.iter_mut().zip(&poly[1..]) {
            *r ^= mul(coeff, factor);
        }
    }
    rem
}
fn codewords(bytes: &[u8], version: usize, level: ErrorCorrection) -> Vec<u8> {
    let (capacity, count, ecc) = BLOCKS[version - 1][level as usize];
    let mut data = Vec::with_capacity(capacity);
    // Byte mode and count leave four bits, so the terminator always fits.
    let n = bytes.len();
    if version == 10 {
        data.extend_from_slice(&[0x40, (n >> 4) as u8]);
    } else {
        data.push(0x40 | (n >> 4) as u8);
    }
    let mut carry = (n as u8) << 4;
    for &b in bytes {
        data.push(carry | (b >> 4));
        carry = b << 4;
    }
    data.push(carry);
    data.extend([0xec, 0x11].into_iter().cycle().take(capacity - data.len()));
    let mut blocks = Vec::new();
    let mut checks = Vec::new();
    let mut start = 0;
    for i in 0..count {
        let end = start + capacity / count + usize::from(i >= count - capacity % count);
        let block = &data[start..end];
        blocks.push(block);
        checks.push(parity(block, ecc));
        start = end;
    }
    let mut result = Vec::new();
    for i in 0..capacity.div_ceil(count) {
        result.extend(blocks.iter().filter_map(|b| b.get(i)).copied());
    }
    for i in 0..ecc {
        result.extend(checks.iter().map(|b| b[i]));
    }
    result
}

fn bch(value: usize, degree: usize, polynomial: usize) -> usize {
    let mut rem = value << degree;
    for i in (0..6).rev() {
        if rem & (1 << (degree + i)) != 0 {
            rem ^= polynomial << i;
        }
    }
    (value << degree) | rem
}
fn mask_bit(mask: usize, x: usize, y: usize) -> bool {
    match mask {
        0 => (x + y) % 2 == 0,
        1 => y % 2 == 0,
        2 => x % 3 == 0,
        3 => (x + y) % 3 == 0,
        4 => (y / 2 + x / 3) % 2 == 0,
        5 => (x * y) % 2 + (x * y) % 3 == 0,
        6 => ((x * y) % 2 + (x * y) % 3) % 2 == 0,
        _ => ((x + y) % 2 + (x * y) % 3) % 2 == 0,
    }
}

// Reserve all function modules before walking the data columns.
fn matrix(version: usize, level: ErrorCorrection, mask: usize, words: &[u8]) -> Vec<bool> {
    let n = 17 + 4 * version;
    let mut cells = vec![None; n * n];
    let mut set = |x: usize, y: usize, v| cells[y * n + x] = Some(v);
    for i in 0..n {
        set(i, 6, i % 2 == 0);
        set(6, i, i % 2 == 0);
    }
    for (cx, cy) in [(3usize, 3usize), (n - 4, 3), (3, n - 4)] {
        for y in cy.saturating_sub(4)..=(cy + 4).min(n - 1) {
            for x in cx.saturating_sub(4)..=(cx + 4).min(n - 1) {
                let radius = x.abs_diff(cx).max(y.abs_diff(cy));
                set(x, y, radius != 2 && radius != 4);
            }
        }
    }
    let centers: &[usize] = match version {
        1 => &[],
        2..=6 => &[6, n - 7],
        _ => &[6, n / 2, n - 7],
    };
    for &cx in centers {
        for &cy in centers {
            if (cx == 6 && (cy == 6 || cy == n - 7)) || (cx == n - 7 && cy == 6) {
                continue;
            }
            for y in cy - 2..=cy + 2 {
                for x in cx - 2..=cx + 2 {
                    set(x, y, x.abs_diff(cx).max(y.abs_diff(cy)) != 1);
                }
            }
        }
    }
    if version >= 7 {
        let code = bch(version, 12, 0x1f25);
        for i in 0..18 {
            let (x, y) = (n - 11 + i % 3, i / 3);
            let bit = code & (1 << i) != 0;
            set(x, y, bit);
            set(y, x, bit);
        }
    }
    let level_bits = [1, 0, 3, 2][level as usize];
    let format = bch(level_bits * 8 + mask, 10, 0x537) ^ 0x5412;
    for i in 0..15 {
        let bit = format & (1 << i) != 0;
        match i {
            0..=5 => set(8, i, bit),
            6 => set(8, 7, bit),
            7 => set(8, 8, bit),
            8 => set(7, 8, bit),
            _ => set(14 - i, 8, bit),
        }
        if i < 8 {
            set(n - 1 - i, 8, bit);
        } else {
            set(8, n - 15 + i, bit);
        }
    }
    set(8, n - 8, true);
    let mut index = 0;
    let mut right = n - 1;
    let mut upward = true;
    while right > 0 {
        if right == 6 {
            right -= 1;
        }
        for row in 0..n {
            let y = if upward { n - 1 - row } else { row };
            for x in [right, right - 1] {
                let cell = &mut cells[y * n + x];
                if cell.is_none() {
                    let bit = words
                        .get(index / 8)
                        .is_some_and(|b| b & (128 >> (index % 8)) != 0);
                    *cell = Some(bit ^ mask_bit(mask, x, y));
                    index += 1;
                }
            }
        }
        upward = !upward;
        right = right.saturating_sub(2);
    }
    debug_assert_eq!(index / 8, words.len());
    cells
        .into_iter()
        .map(|cell| cell.unwrap_or(false))
        .collect()
}

fn penalty(cells: &[bool], n: usize) -> usize {
    let dark = cells.iter().filter(|&&v| v).count();
    let mut score = (dark * 20).abs_diff(n * n * 10) / (n * n) * 10;
    for y in 0..n - 1 {
        for x in 0..n - 1 {
            let i = y * n + x;
            if [i + 1, i + n, i + n + 1]
                .iter()
                .all(|&k| cells[k] == cells[i])
            {
                score += 3;
            }
        }
    }
    for i in 0..n {
        for vertical in [false, true] {
            let mut last = false;
            let mut run = 0;
            let mut history = 0;
            for j in 0..n {
                let v = if vertical {
                    cells[j * n + i]
                } else {
                    cells[i * n + j]
                };
                run = if v == last { run + 1 } else { 1 };
                last = v;
                score += match run {
                    5 => 3,
                    6.. => 1,
                    _ => 0,
                };
                history = ((history << 1) | usize::from(v)) & 0x7ff;
                if j >= 10 && matches!(history, 0b10111010000 | 0b00001011101) {
                    score += 40;
                }
            }
        }
    }
    score
}

/// Byte-mode QR Model 2 symbol (versions 1–10) with a four-module quiet zone.
///
/// Payloads are often secrets, such as pairing links, so neither the accessible name nor
/// `Debug` output includes them.
pub struct QrCode {
    id: WidgetId,
    bounds: Rect,
    version: usize,
    cells: Vec<bool>,
    alt: String,
}
impl std::fmt::Debug for QrCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The modules decode back to the payload, so they stay out too.
        f.debug_struct("QrCode")
            .field("id", &self.id)
            .field("bounds", &self.bounds)
            .field("version", &self.version)
            .finish_non_exhaustive()
    }
}
impl QrCode {
    /// Encodes UTF-8 bytes with medium error correction. The accessible name is "QR code";
    /// describe the symbol with [`Self::with_alt`].
    pub fn new(text: &str) -> Result<Self, DataTooLong> {
        Self::encode(text.as_bytes(), ErrorCorrection::M)
    }
    /// Encodes binary data, choosing the smallest fitting version and lowest-penalty mask.
    pub fn encode(bytes: &[u8], level: ErrorCorrection) -> Result<Self, DataTooLong> {
        let version = (1..=10)
            .find(|&v| bytes.len() <= BLOCKS[v - 1][level as usize].0 - if v == 10 { 3 } else { 2 })
            .ok_or(DataTooLong)?;
        let words = codewords(bytes, version, level);
        let cells = (0..8)
            .map(|mask| matrix(version, level, mask, &words))
            .min_by_key(|cells| penalty(cells, 17 + 4 * version))
            .ok_or(DataTooLong)?;
        Ok(Self {
            id: WidgetId::next(),
            bounds: Rect::ZERO,
            version,
            cells,
            alt: "QR code".into(),
        })
    }
    /// Replaces the accessible description.
    #[must_use]
    pub fn with_alt(mut self, alt: impl Into<String>) -> Self {
        self.alt = alt.into();
        self
    }
    /// QR symbol version.
    pub fn version(&self) -> usize {
        self.version
    }
    /// Grid side length excluding the quiet zone.
    pub fn size(&self) -> usize {
        17 + self.version * 4
    }
    /// Reads a dark module. Coordinates outside the grid are light.
    pub fn module(&self, x: usize, y: usize) -> bool {
        let n = self.size();
        x < n && y < n && self.cells[y * n + x]
    }
    /// Dark ink and light paper, preserving scanner polarity in both theme modes.
    pub fn colors(&self, t: &Theme) -> (Color, Color) {
        let (a, b) = (t.palette.text, t.palette.surface);
        if a.relative_luminance() < b.relative_luminance() {
            (a, b)
        } else {
            (b, a)
        }
    }
}
impl Widget for QrCode {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let side = (self.size() + 8) as f32 * ctx.theme.spacing.s1;
        c.constrain(Size::new(side, side))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let (ink, paper) = self.colors(ctx.theme);
        let scale = ctx.scale_factor;
        let count = (self.size() + 8) as f32;
        let side = (r.width.min(r.height) * scale / count).floor() * count;
        let center = r.center();
        self.bounds = Rect::new(
            (center.x * scale - side * 0.5).round() / scale,
            (center.y * scale - side * 0.5).round() / scale,
            side / scale,
            side / scale,
        );
        LayoutNode::new(self.id, &self.alt, WidgetRole::Surface, self.bounds)
            .with_contrast(ink, paper, false)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let (ink, paper) = self.colors(ctx.theme);
        let r = self.bounds;
        if r.is_empty() {
            return;
        }
        let n = self.size();
        let unit = r.width / (n + 8) as f32;
        c.fill_rect(r, paper);
        for y in 0..n {
            for x in 0..n {
                if self.module(x, y) {
                    c.fill_rect(
                        Rect::new(
                            r.x + (x + 4) as f32 * unit,
                            r.y + (y + 4) as f32 * unit,
                            unit,
                            unit,
                        ),
                        ink,
                    );
                }
            }
        }
    }
    fn handle_event(&mut self, _: &Event, _: &UiContext<'_>) -> EventResponse {
        EventResponse::IGNORED
    }
}
