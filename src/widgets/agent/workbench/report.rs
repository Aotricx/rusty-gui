//! Shared layout for the expandable rows of a run report.
use super::super::common::{Doc, Metrics, Stop, metrics, para_height};
use crate::{AccessRole, Point, Rect, UiContext, font};

/// Header and rows share one text column. Only the row heading takes a focus stop.
pub(super) struct Report<'a, 'b> {
    pub doc: Doc,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub m: Metrics,
    ctx: &'a UiContext<'b>,
    origin: Point,
    width: f32,
}
impl<'a, 'b> Report<'a, 'b> {
    pub fn new(o: Point, w: f32, ctx: &'a UiContext<'b>, title: &str, summary: &str) -> Self {
        let t = ctx.theme;
        let m = metrics(ctx);
        let mut d = Doc::new();
        let x = o.x + m.pad;
        let iw = (w - 2. * m.pad).max(1.);
        let mut y = o.y + m.pad;
        let h = font::line_height(t.type_scale.heading);
        d.strong(
            Rect::new(x, y, iw, h),
            title,
            t.type_scale.heading,
            t.palette.text,
        );
        y += h + t.spacing.s1;
        let sh = d.para(x, y, iw, summary, m.copy, t.palette.muted);
        super::announce(&mut d, 0, Rect::new(x, y, iw, sh), summary);
        y += sh + t.spacing.s3;
        Self {
            doc: d,
            x,
            y,
            w: iw,
            m,
            ctx,
            origin: o,
            width: w,
        }
    }
    pub fn space(&mut self, height: f32) -> Rect {
        let r = Rect::new(self.x, self.y, self.w, height);
        self.y += height + self.m.gap;
        r
    }
    /// Wrapping name and metadata, with optional chart below the heading.
    pub fn row(&mut self, index: usize, open: bool, title: &str, meta: &str, detail: &str) -> Rect {
        let (m, t) = (&self.m, self.ctx.theme);
        let (p, s) = (&t.palette, t.spacing);
        let pad = s.s2 * 2. + m.icon;
        let x = self.x + pad;
        let w = (self.w - pad - s.s2).max(1.);
        let th = para_height(title, m.copy, w);
        let mh = para_height(meta, m.label, w);
        let h = (th + mh + s.s1 + s.s2 * 2.).max(m.row);
        let row = Rect::new(self.x, self.y, self.w, h);
        let key = index as u64 * 2 + 1;
        let label = format!("{title}, {meta}");
        if detail.is_empty() {
            self.doc
                .stop(Stop::new(key, row, label).passive(AccessRole::ListItem));
        } else {
            self.doc.disclosure(row, key, &label, open, self.ctx);
        }
        self.doc.para(x, self.y + s.s2, w, title, m.copy, p.text);
        self.doc
            .para(x, self.y + s.s2 + th + s.s1, w, meta, m.label, p.muted);
        self.y += h;
        if open {
            let h = self.doc.para(x, self.y + s.s1, w, detail, m.copy, p.text);
            self.doc.stop(
                Stop::new(key + 1, Rect::new(x, self.y + s.s1, w, h), detail)
                    .passive(AccessRole::StaticText),
            );
            self.doc.rect(
                Rect::new(
                    self.x + s.s2 + m.icon * 0.5 - s.s0_5,
                    self.y + s.s1,
                    s.s1,
                    h,
                ),
                s.s0_5,
                Some(p.accent_ink),
                None,
            );
            self.y += h + s.s3;
        }
        self.y += m.gap;
        row
    }
    pub fn finish(mut self) -> Doc {
        let o = self.origin;
        self.doc.height = self.y - o.y + self.m.pad - self.m.gap;
        self.doc.card_behind(
            Rect::new(o.x, o.y, self.width, self.doc.height),
            self.ctx.theme,
        );
        self.doc
    }
}

pub(super) fn grouped(n: u128, group: char) -> String {
    let mut text = n.to_string();
    let mut i = text.len();
    while i > 3 {
        i -= 3;
        text.insert(i, group);
    }
    text
}
// The platform supplies a language tag. Apps with a regional override can set it directly.
pub(super) fn group_separator() -> char {
    let tag = crate::platform::locale::language().unwrap_or_default();
    match tag.split(['_', '-', '.']).next().unwrap_or_default() {
        "de" | "it" | "es" | "pt" | "nl" | "da" | "el" | "tr" => '.',
        "fr" => '\u{202f}',
        "pl" | "ru" | "sv" | "fi" | "nb" | "cs" => '\u{a0}',
        _ => ',',
    }
}
