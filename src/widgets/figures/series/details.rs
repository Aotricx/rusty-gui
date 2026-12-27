use super::*;
use crate::{
    LayerKind, LayerStack,
    widgets::dialog::{Layer, surface},
};
use std::{cell::RefCell, rc::Rc};

pub(super) struct Details {
    layer: Layer,
    pub(super) index: Option<usize>,
    bounds: Rect,
    lines: Vec<(&'static str, String)>,
}
impl Details {
    pub(super) fn clear(&mut self) {
        self.layer.remove();
        self.index = None;
        self.lines.clear();
    }
    pub(super) fn new() -> Self {
        Self {
            layer: Layer::new(),
            index: None,
            bounds: Rect::ZERO,
            lines: vec![],
        }
    }
}
impl SeriesChart {
    /// Shares the passive measurement tooltip with a window's layer stack.
    #[must_use]
    pub fn with_layers(mut self, layers: Rc<RefCell<LayerStack>>) -> Self {
        self.details.layer.bind(layers);
        self
    }
    /// The name of a row and all its numbers unabbreviated.
    fn measurements(&self, i: usize) -> Vec<(&'static str, String)> {
        let row = &self.rows[i];
        let mut lines = vec![("", row.name.clone())];
        if let Some(mark) = &row.mark {
            let numbers = Numbers {
                csv: false,
                full: true,
                signs: self.numbers.signs,
                unit: self.numbers.unit.clone(),
                custom: None,
            };
            if self.cursor.is_some() {
                lines.push(("Position", self.caption()));
            }
            lines.extend(mark.fields(&numbers));
            lines.dedup();
        } else {
            lines.push(("", "No data".into()));
        }
        lines
    }
    /// What a screen reader says after the name of a row: the numbers beside it, or all of them
    /// while they stand in the open hint.
    pub(super) fn spoken(&self, i: usize) -> String {
        let row = &self.rows[i];
        if self.details.index == Some(i) && !row.hidden {
            let lines = self.measurements(i);
            let lines = lines.iter().skip(1).map(|(k, v)| format!("{k} {v}"));
            lines.collect::<Vec<_>>().join(", ").trim().to_owned()
        } else {
            row.summary(&self.numbers)
        }
    }
    pub(super) fn layout_details(&mut self, root: &mut LayoutNode, t: &Theme) {
        self.details.layer.remove();
        self.details.lines.clear();
        let Some(i) = self
            .details
            .index
            .filter(|i| *i >= self.first && *i < self.first + self.visible.len())
        else {
            return;
        };
        let row = &self.rows[i];
        if row.hidden {
            return;
        }
        let lines = self.measurements(i);
        let tip = &mut self.details;
        let anchor = self.visible[i - self.first];
        let area = self.control.bounds;
        let s = t.spacing;
        let size = t.type_scale.label;
        let height = font::line_height(size);
        tip.lines = lines;
        let measure = |v: &str| font::measure_text(v, size, FontWeight::SemiBold).width;
        let left = tip.lines.iter().map(|(k, _)| measure(k)).fold(0., f32::max);
        let right = tip
            .lines
            .iter()
            .skip(1)
            .map(|(_, v)| measure(v))
            .fold(0., f32::max);
        let width = (measure(&row.name).max(left + s.s4 + right) + 2. * s.s3).min(area.width);
        let h = (height * tip.lines.len() as f32 + 2. * s.s2).min(area.height);
        let top = anchor.y - s.s1 - h;
        let bottom = anchor.bottom() + s.s1;
        let y = if top >= area.y
            || (bottom + h > area.bottom() && anchor.y - area.y > area.bottom() - anchor.bottom())
        {
            top.max(area.y)
        } else {
            bottom.min(area.bottom() - h)
        };
        let bounds = Rect::new(area.right() - width, y, width, h);
        tip.bounds = bounds;
        tip.layer.register(LayerKind::Passive, vec![bounds], false);
        root.children.push(
            LayoutNode::new(tip.layer.id, "Details", WidgetRole::Overlay, bounds)
                .with_passive()
                .with_semantics(
                    Semantics::new(AccessRole::Tooltip).named(
                        tip.lines
                            .iter()
                            .map(|(k, v)| format!("{k} {v}").trim().to_owned())
                            .collect::<Vec<_>>()
                            .join(", "),
                    ),
                ),
        );
    }
    pub(super) fn paint_details(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let tip = &self.details;
        if tip.lines.is_empty() {
            return;
        }
        let t = ctx.theme;
        let s = t.spacing;
        let size = t.type_scale.label;
        surface(c, tip.bounds, CornerRadii::all(t.radii.md), 3, ctx);
        c.push_clip(tip.bounds);
        let r = tip.bounds.inset(Insets::symmetric(s.s3, s.s2));
        let h = font::line_height(size);
        for (i, (key, value)) in tip.lines.iter().enumerate() {
            let y = r.y + i as f32 * h;
            let w = font::measure_text(value, size, FontWeight::SemiBold)
                .width
                .min(r.width);
            if !key.is_empty() {
                label(
                    c,
                    Rect::new(r.x, y, (r.width - w - s.s2).max(0.), h),
                    key,
                    size,
                    t.palette.muted,
                    false,
                );
            }
            let (x, width) = if i == 0 {
                (r.x, r.width)
            } else {
                (r.right() - w, w)
            };
            line_label(
                c,
                Rect::new(x, y, width, h),
                value,
                size,
                FontWeight::SemiBold,
                t.palette.text,
                false,
            );
        }
        c.pop_clip();
    }
}
