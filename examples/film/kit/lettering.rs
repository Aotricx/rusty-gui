//! Large type in the scene, set by Rusty GUI's own text engine.
use super::{picture::Picture, stage::Subject};
use rusty_gui::{
    Pixmap,
    font::{self, FontRole, FontStyle},
    prelude::*,
};

/// One line of type. A unit of it is one logical pixel at `size` 100.
#[derive(Debug, Clone)]
pub struct Words {
    pub text: String,
    pub weight: FontWeight,
    pub color: Color,
    /// Room between letters in hundredths of the size.
    pub track: f32,
    pub mono: bool,
}
const SIZE: f32 = 100.;
const ROOM: f32 = 20.;
impl Words {
    pub fn new(text: &str, color: Color) -> Self {
        Self {
            text: text.into(),
            weight: FontWeight::SemiBold,
            color,
            track: -3.2,
            mono: false,
        }
    }
    pub fn weight(mut self, weight: FontWeight) -> Self {
        self.weight = weight;
        self
    }
    pub fn mono(mut self) -> Self {
        self.mono = true;
        self.track = -2.;
        self
    }
    fn set<R>(&self, f: impl FnOnce() -> R) -> R {
        let role = if self.mono {
            FontRole::Mono
        } else {
            FontRole::Ui
        };
        font::with_text_style(role, FontStyle::Normal, || {
            font::with_letter_spacing(self.track, f)
        })
    }
    pub fn width(&self) -> f32 {
        self.set(|| font::measure_text(&self.text, SIZE, self.weight).width)
    }
    /// Every letter or word (`part` splits them) and where its middle lies from the middle of the
    /// line.
    pub fn split(&self, by_word: bool) -> Vec<(Self, f32)> {
        let full = self.width();
        let mut out = Vec::new();
        let mut word = String::new();
        let mut from = 0;
        let chars: Vec<char> = self.text.chars().collect();
        let mut push = |word: &mut String, from: usize| {
            if word.trim().is_empty() {
                word.clear();
                return;
            }
            let mut one = self.clone();
            one.text = std::mem::take(word);
            let start = self.set(|| font::char_x_offset(&self.text, from, SIZE, self.weight));
            let at = start + one.width() * 0.5 - full * 0.5;
            out.push((one, at));
        };
        for (i, ch) in chars.iter().enumerate() {
            if ch.is_whitespace() {
                push(&mut word, from);
                continue;
            }
            if word.is_empty() {
                from = i;
            }
            word.push(*ch);
            if !by_word {
                push(&mut word, from);
            }
        }
        push(&mut word, from);
        out
    }
}
impl Subject for Words {
    fn plane(&self) -> (f32, f32) {
        (self.width() + 2. * ROOM, SIZE * 1.3 + 2. * ROOM)
    }
    fn paint(&mut self, view: Rect, scale: f32) -> Picture {
        let long = |v: f32| (v * scale).ceil().max(1.) as u32;
        let mut map = Pixmap::with_physical_size(long(view.width), long(view.height), scale);
        map.scale_factor = scale;
        let mut c = map.canvas_at(Point::new(view.x, view.y));
        let high = font::line_height(SIZE);
        let y = ROOM + (SIZE * 1.3 - high) * 0.5;
        self.set(|| {
            c.draw_text(
                &self.text,
                Point::new(ROOM, y),
                SIZE,
                self.weight,
                self.color,
            );
        });
        drop(c);
        Picture::new(&map, view)
    }
}
