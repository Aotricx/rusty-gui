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
    lines: Vec<String>,
}
impl Details {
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
    pub(super) fn layout_details(&mut self, root: &mut LayoutNode, t: &Theme) {
        let caption = self.cursor.as_ref().map(|_| self.caption());
        let tip = &mut self.details;
        tip.layer.remove();
        tip.lines.clear();
        let Some(i) = tip
            .index
            .filter(|i| *i >= self.first && *i < self.first + self.visible.len())
        else {
            return;
        };
        let row = &self.rows[i];
        let anchor = self.visible[i - self.first];
        let area = self.control.bounds;
        let s = t.spacing;
        let size = t.type_scale.copy;
        let height = font::line_height(size) + s.s0_5;
        tip.lines.push(row.name.clone());
        if let Some(mark) = &row.mark {
            let numbers = Numbers {
                full: true,
                signs: self.numbers.signs,
                unit: self.numbers.unit.clone(),
                custom: None,
            };
            if let Some(caption) = caption {
                tip.lines.push(caption);
            }
            tip.lines.extend(mark.cells(&numbers));
            tip.lines.dedup();
        } else {
            tip.lines.push("No data".into());
        }
        let width = (tip
            .lines
            .iter()
            .map(|v| font::measure_text(v, size, FontWeight::SemiBold).width)
            .fold(0., f32::max)
            + 2. * s.s3)
            .min(area.width);
        let h = (height * tip.lines.len() as f32 + 2. * s.s2).min(area.height);
        let top = anchor.y - s.s1 - h;
        let bottom = anchor.bottom() + s.s1;
        let y = if top >= area.y {
            top
        } else {
            bottom.min(area.bottom() - h)
        };
        let bounds = Rect::new(area.right() - width, y, width, h);
        tip.bounds = bounds;
        tip.layer.register(LayerKind::Passive, vec![bounds], false);
        root.children.push(
            LayoutNode::new(tip.layer.id, "Details", WidgetRole::Overlay, bounds)
                .with_passive()
                .with_semantics(Semantics::new(AccessRole::Tooltip).named(tip.lines.join(", "))),
        );
    }
    pub(super) fn paint_details(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let tip = &self.details;
        if tip.lines.is_empty() {
            return;
        }
        let t = ctx.theme;
        let s = t.spacing;
        let size = t.type_scale.copy;
        surface(c, tip.bounds, CornerRadii::all(t.radii.md), 3, ctx);
        c.push_clip(tip.bounds);
        let r = tip.bounds.inset(Insets::symmetric(s.s3, s.s2));
        let h = font::line_height(size) + s.s0_5;
        for (i, text) in tip.lines.iter().enumerate() {
            line_label(
                c,
                Rect::new(r.x, r.y + i as f32 * h, r.width, h),
                text,
                size,
                if i == 0 {
                    FontWeight::SemiBold
                } else {
                    FontWeight::Regular
                },
                t.palette.text,
                false,
            );
        }
        c.pop_clip();
    }
}
