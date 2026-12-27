//! Search decorations on visible suggestions. Keep the original string for shaping and speech.
use super::{Canvas, Color, Point, Rect, UiContext, copy_size, width};
use crate::{
    FontWeight,
    text::{Selection, TextLayout, clamp_to_grapheme_boundary, prev_grapheme},
    untrusted::display_text,
};
use std::ops::Range;

#[derive(Debug, Default)]
pub(super) struct Marks(Vec<Vec<char>>);

// Carry the original character's end through expansions such as ß → SS.
// A dotted capital I also matches a plain i in a search box.
fn folded(text: &str) -> impl Iterator<Item = (usize, char)> + '_ {
    text.char_indices().flat_map(|(i, ch)| {
        let end = i + ch.len_utf8();
        let ch = match ch {
            'İ' => 'I',
            'ẞ' => 'ß',
            c => c,
        };
        ch.to_uppercase().map(move |c| (end, c))
    })
}

impl Marks {
    pub(super) fn new(query: &str) -> Self {
        Self(
            query
                .split_whitespace()
                .map(|s| folded(s).map(|(_, c)| c).collect())
                .collect(),
        )
    }

    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    fn hits<'a>(&'a self, text: &'a str, until: usize) -> impl Iterator<Item = Range<usize>> + 'a {
        text[..until].char_indices().filter_map(move |(at, _)| {
            self.0
                .iter()
                .filter_map(|word| {
                    let mut chars = folded(&text[at..]);
                    let mut end = 0;
                    for &wanted in word {
                        let (next, ch) = chars.next()?;
                        if ch != wanted {
                            return None;
                        }
                        end = next;
                    }
                    Some(at..at + end)
                })
                .max_by_key(|r| r.end)
        })
    }

    // Spend at most a quarter of the line on context before a distant hit.
    fn snippet(&self, text: &str, size: f32, room: f32) -> Option<String> {
        let hit = self.hits(text, text.len()).next()?;
        if hit.start == 0 || width(&text[..hit.end], size) + width("…", size) <= room {
            return None;
        }
        let mut start = clamp_to_grapheme_boundary(text, hit.start);
        let spare = (room - width(&text[hit.clone()], size) - width("……", size)).min(room * 0.25);
        while start > 0 {
            let prev = prev_grapheme(text, start);
            if width(&text[prev..hit.start], size) > spare {
                break;
            }
            start = prev;
        }
        // Avoid opening halfway through a word when there is a word break nearby.
        if let Some(space) = text[start..hit.start].find(char::is_whitespace) {
            if start > 0 && !text[..start].ends_with(char::is_whitespace) {
                start += space;
            }
        }
        Some(format!("…{}", text[start..].trim_start()))
    }

    pub(super) fn paint(
        &self,
        canvas: &mut Canvas<'_>,
        r: Rect,
        source: &str,
        ink: Color,
        ctx: &UiContext<'_>,
        detail: bool,
    ) {
        if r.is_empty() {
            return;
        }
        let size = if detail {
            ctx.theme.type_scale.label
        } else {
            copy_size(ctx)
        };
        let text = display_text(source);
        let snippet = if detail && width(&text, size) > r.width {
            self.snippet(&text, size, r.width)
        } else {
            None
        };
        let mut short = String::new();
        let weight = FontWeight::Medium;
        let source = snippet.as_deref().unwrap_or(&text);
        let (shown, measured) = super::super::fitted_label(r, source, size, weight, &mut short);
        if shown.is_empty() {
            return;
        }
        let end = if source == shown {
            source.len()
        } else {
            shown.len() - '…'.len_utf8()
        };
        let mut layout = None;
        let stroke = ctx.theme.border_width();
        let y = r.bottom() - stroke;
        canvas.push_clip(r);
        canvas.draw_text(
            shown,
            Point::new(r.x, r.center().y - measured.height * 0.5),
            size,
            weight,
            ink,
        );
        for hit in self.hits(source, end) {
            let line = layout.get_or_insert_with(|| TextLayout::single_line(shown, size, weight));
            for mark in line.selection_rects(Selection::new(hit.start, hit.end.min(end))) {
                canvas.draw_line(
                    Point::new(r.x + mark.x, y),
                    Point::new(r.x + mark.right(), y),
                    stroke,
                    ink,
                );
            }
        }
        canvas.pop_clip();
    }
}
