use super::*;
impl SeriesChart {
    /// Adds a checkbox beside each series. Space switches the current series
    /// and Enter still activates a visible row. The scale and positions stay fixed.
    #[must_use]
    pub fn with_legend(mut self) -> Self {
        self.legend_enabled = true;
        self
    }
    /// Whether this original input index exists and is switched on.
    pub fn series_visible(&self, index: usize) -> bool {
        self.rows
            .iter()
            .any(|row| row.source == index && !row.hidden)
    }
    /// Restores a legend choice by original input index without selecting the row.
    /// Unknown indices have no effect. The row stays in place, as with a switch press.
    pub fn set_series_visible(&mut self, index: usize, visible: bool) {
        if let Some(i) = self.rows.iter().position(|row| row.source == index) {
            if self.rows[i].hidden == visible {
                self.rows[i].hidden = !visible;
                if self.details.index == Some(i) {
                    self.details.clear();
                }
                if self.down == Some(Hit::Row(i)) || self.down == Some(Hit::Switch(i)) {
                    self.down = None;
                }
            }
        }
    }
    pub(super) fn key_id(&self, i: usize) -> WidgetId {
        self.legend_ids.derived(i as u32)
    }
    pub(super) fn key_bounds(&self, r: Rect) -> Rect {
        Rect::new(r.x, r.y, self.key_width.min(r.width), r.height)
    }
    pub(super) fn content(&self, r: Rect) -> Rect {
        let w = self.key_offset.min(r.width);
        Rect::new(r.x + w, r.y, r.width - w, r.height)
    }
    pub(super) fn paint_key(&self, c: &mut Canvas<'_>, i: usize, r: Rect, t: &Theme) {
        let s = t.spacing;
        let p = &t.palette;
        let b = self.key_bounds(r);
        let mid = b.center();
        let key = Some(Hit::Switch(i));
        if self.hover == key || self.down == key {
            c.fill_rounded_rect(
                b,
                CornerRadii::all(t.radii.md),
                if self.down == key { p.press } else { p.hover },
            );
        }
        let side = s.s4;
        let outline = Rect::new(mid.x - side / 2., mid.y - side / 2., side, side);
        c.stroke_rounded_rect(
            outline,
            CornerRadii::all(t.radii.xs),
            t.input_border_width(),
            p.muted,
        );
        if !self.rows[i].hidden {
            let joint = Point::new(mid.x - s.s0_5, mid.y + s.s0_5);
            c.draw_line(Point::new(mid.x - s.s1, mid.y), joint, s.s0_5, p.text);
            c.draw_line(
                joint,
                Point::new(mid.x + s.s1, mid.y - s.s0_5),
                s.s0_5,
                p.text,
            );
        }
    }
}
