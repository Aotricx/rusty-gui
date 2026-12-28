//! The part of a frame that is new, for a host that keeps its last one.
//!
//! Most frames change little: a card that moves, a caret, a finger on one button. Painting is what
//! costs a page the most, so a host that asks for it gets the areas that changed and only the
//! commands that touch them. It cuts its canvas to those areas, clears them and paints.
use crate::{
    Rect,
    paint::{FrameDamage, Hash64, Tracker},
};

/// Bytes in front of the payload of a command.
const HEAD: usize = 96;

#[derive(Default)]
pub(super) struct Changes {
    /// Whether the host keeps its last frame.
    pub asked: bool,
    cells: Vec<u64>,
    /// The commands for the areas, behind the background.
    stream: Vec<u8>,
    /// Four numbers for each area. `None` stands for everything.
    areas: Option<Vec<f32>>,
    frames: u64,
}
impl Changes {
    /// The next frame is painted whole, as the host has nothing to paint over.
    pub fn forget(&mut self) {
        self.cells.clear();
        self.areas = None;
    }
    pub fn areas(&self) -> Option<&[f32]> {
        self.areas.as_deref()
    }
    /// What the host paints of `whole`.
    pub fn stream<'a>(&'a self, whole: &'a [u8]) -> &'a [u8] {
        if self.areas.is_some() {
            &self.stream
        } else {
            whole
        }
    }
    /// Compares a frame with the one before.
    pub fn follow(&mut self, whole: &[u8], view: Rect) {
        self.areas = None;
        if !self.asked {
            return;
        }
        self.frames = self.frames.wrapping_add(1);
        let mut tracker = Tracker::new(view.width, view.height);
        let back = number(whole, 0);
        let mut paper = Hash64::new(1);
        tracker.record(view, view, paper.u64(u64::from(back)).finish());
        for (command, reach) in commands(whole) {
            let mut hash = Hash64::new(2);
            // The stream is word-aligned. Only the last word can be short.
            let mut chunks = command.chunks_exact(8);
            for eight in &mut chunks {
                if let Ok(bytes) = eight.try_into() {
                    hash.u64(u64::from_le_bytes(bytes));
                }
            }
            if let Ok(last) = chunks.remainder().try_into() {
                hash.u64(u64::from(u32::from_le_bytes(last)));
            }
            if number(command, 0) == 8 {
                // A film or a painting of the host. Its pixels change behind the same number.
                hash.u64(self.frames);
            }
            tracker.record(reach, view, hash.finish());
        }
        let areas = match tracker.changed(&mut self.cells, (view.width, view.height)) {
            FrameDamage::Full => return,
            FrameDamage::None => Vec::new(),
            FrameDamage::Regions(areas) => areas,
        };
        self.stream.clear();
        self.stream.extend_from_slice(&whole[..4]);
        for (command, reach) in commands(whole) {
            // The host rounds an area to its own pixels, so its neighbors count too.
            let near = |area: &Rect| area.inflate(2.).intersection(&reach).is_some();
            if areas.iter().any(near) {
                self.stream.extend_from_slice(command);
            }
        }
        let numbers = areas.iter().flat_map(|r| [r.x, r.y, r.width, r.height]);
        self.areas = Some(numbers.collect());
    }
}

fn number(bytes: &[u8], word: usize) -> u32 {
    let at = word * 4;
    let four = bytes.get(at..at + 4).and_then(|b| b.try_into().ok());
    four.map_or(0, u32::from_le_bytes)
}

/// The commands of a stream, and what each may paint.
fn commands(stream: &[u8]) -> impl Iterator<Item = (&[u8], Rect)> {
    let mut rest = stream.get(4..).unwrap_or_default();
    std::iter::from_fn(move || {
        let long = number(rest, 1) as usize;
        if rest.len() < HEAD || long < HEAD || long > rest.len() {
            return None;
        }
        let (command, after) = rest.split_at(long);
        rest = after;
        Some((command, reach(command)))
    })
}

fn reach(command: &[u8]) -> Rect {
    let f = |word: usize| f32::from_bits(number(command, word));
    let clip = Rect::new(f(2), f(3), f(4), f(5));
    let bounds = Rect::new(f(6), f(7), f(8), f(9));
    let all = match number(command, 0) {
        2 => {
            // Nothing is seen of a blur beyond three standard deviations of half of it.
            let far = f(18) * 1.5 + f(19).max(0.) + 2.;
            Rect::new(
                bounds.x + f(16),
                bounds.y + f(17),
                bounds.width,
                bounds.height,
            )
            .inflate(far)
        }
        // A letter may hang over its line and its neighbor.
        3 => bounds.inflate(f(16) * 0.5),
        4 => {
            let (ax, ay, bx, by) = (f(6), f(7), f(8), f(9));
            Rect::new(ax.min(bx), ay.min(by), (ax - bx).abs(), (ay - by).abs()).inflate(f(16))
        }
        5 => Rect::new(f(6) - f(8), f(7) - f(8), f(8) * 2., f(8) * 2.),
        _ => bounds,
    };
    all.inflate(1.).intersection(&clip).unwrap_or(Rect::ZERO)
}
