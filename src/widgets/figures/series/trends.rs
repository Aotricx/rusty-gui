use super::*;
use std::{cell::Cell, rc::Rc};
#[derive(Clone)]
pub(super) struct Cursor {
    index: Rc<Cell<usize>>,
    last: usize,
}
impl Cursor {
    pub(super) fn seek(&self, x: f32) {
        self.index
            .set(((x.clamp(0., 1.) as f64 * self.last as f64).round() as usize).min(self.last));
    }
    pub(super) fn step(&self, right: bool) {
        self.index.set(
            self.index
                .get()
                .saturating_add_signed(if right { 1 } else { -1 })
                .min(self.last),
        );
    }
}
struct Trend {
    values: Vec<f64>,
    cursor: Cursor,
    scale: Scale,
    levels: Vec<Vec<usize>>,
}
impl SeriesChart {
    /// Sparklines aligned on sample zero with one shared vertical and horizontal scale.
    /// Nonfinite readings and missing tails leave gaps.
    pub fn trends<N: Into<String>>(
        title: impl Into<String>,
        data: impl IntoIterator<Item = (N, Vec<f64>)>,
    ) -> Self {
        let data: Vec<_> = data.into_iter().collect();
        let scale = Scale::new(data.iter().flat_map(|(_, v)| v.iter().copied()));
        let count = data.iter().map(|(_, v)| v.len()).max().unwrap_or(0);
        let last = count.saturating_sub(1);
        let cursor = Cursor {
            index: Rc::new(Cell::new(last)),
            last,
        };
        let rows = data
            .into_iter()
            .map(|(name, values)| {
                let levels = levels(&values);
                Row::new(
                    name,
                    Some(Trend {
                        values,
                        cursor: cursor.clone(),
                        scale,
                        levels,
                    }),
                )
            })
            .collect();
        let mut chart = Self::new(title, "Shared scale   ·   Move across to compare", rows);
        chart.cursor = (count > 0).then_some(cursor);
        chart
    }
    /// Zero-based sample under the shared cursor for a table of trends.
    pub fn sample(&self) -> Option<usize> {
        self.cursor.as_ref().map(|v| v.index.get())
    }
}

// Keep extrema in time order, including gaps, for progressively smaller plots.
fn levels(v: &[f64]) -> Vec<Vec<usize>> {
    let mut levels = vec![(0..v.len()).collect::<Vec<_>>()];
    while let Some(last) = levels.last().filter(|v| v.len() > 8) {
        let mut next = vec![];
        for chunk in last.chunks(8) {
            let mut lo = chunk[0];
            let mut hi = lo;
            let mut gap = None;
            for &i in chunk {
                if !v[i].is_finite() {
                    gap = Some(i);
                    continue;
                }
                if !v[lo].is_finite() || v[i] < v[lo] {
                    lo = i;
                }
                if !v[hi].is_finite() || v[i] > v[hi] {
                    hi = i;
                }
            }
            let mut keep = [chunk[0], lo, hi, gap.unwrap_or(lo), chunk[chunk.len() - 1]];
            keep.sort_unstable();
            for i in keep {
                if next.last() != Some(&i) {
                    next.push(i);
                }
            }
        }
        levels.push(next);
    }
    levels
}
impl Trend {
    fn value(&self, f: &Numbers) -> String {
        self.values
            .get(self.cursor.index.get())
            .filter(|x| x.is_finite())
            .map_or_else(|| "No data".into(), |v| f.value(*v))
    }
}
impl Mark for Trend {
    fn summary(&self, f: &Numbers) -> String {
        format!(
            "{} / {}   ·   {}",
            f.number((self.cursor.index.get() + 1) as f64),
            f.number((self.cursor.last + 1) as f64),
            self.value(f)
        )
    }
    fn cells(&self, f: &Numbers) -> Vec<String> {
        vec![
            format!(
                "Sample {} of {}",
                f.number((self.cursor.index.get() + 1) as f64),
                f.number((self.cursor.last + 1) as f64)
            ),
            format!("Value {}", self.value(f)),
        ]
    }
    fn draw(&self, c: &mut Canvas<'_>, p: Plot<'_>) {
        let fraction = |i: usize| i as f32 / self.cursor.last.max(1) as f32;
        let at = |i| {
            Point::new(
                p.x(fraction(i)),
                p.r.bottom() - p.r.height * self.scale.at(self.values[i]),
            )
        };
        let indices = self
            .levels
            .iter()
            .find(|level| level.len() <= p.r.width as usize * 2)
            .or_else(|| self.levels.last());
        if let Some(level) = indices {
            let mut previous = None;
            for &i in level {
                if !self.values[i].is_finite() {
                    previous = None;
                    continue;
                }
                let point = at(i);
                if let Some(prev) = previous {
                    c.draw_line(prev, point, p.t.spacing.s0_5, p.ink);
                } else {
                    c.fill_circle(point, p.t.spacing.s0_5, p.ink);
                }
                previous = Some(point);
            }
        }
        let i = self.cursor.index.get();
        p.tick(c, fraction(i), p.t.palette.muted);
        if self.values.get(i).is_some_and(|v| v.is_finite()) {
            c.fill_circle(at(i), p.t.spacing.s1, p.t.palette.text);
        }
    }
}
