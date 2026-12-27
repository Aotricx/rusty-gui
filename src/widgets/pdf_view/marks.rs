//! Highlights on paper and keyboard-accessible notes along the reading edge.
use super::*;
use crate::widgets::{Tone, agent::common::Nav};

/// An annotation on a single sheet, independent of its current zoom and orientation.
#[derive(Clone, PartialEq)]
pub struct PdfMark {
    /// Stable host key, unique within the document.
    pub key: u64,
    /// Zero-based page.
    pub page: usize,
    /// Highlight boxes in original page points.
    pub lines: Vec<Rect>,
    /// A short accessible description.
    pub label: String,
    /// Public attribution. Leave absent for a private author.
    pub author: Option<String>,
    /// Highlight color role.
    pub tone: Tone,
}
impl PdfMark {
    /// A highlight with a note pin and no attribution.
    pub fn new(key: u64, page: usize, lines: Vec<Rect>, label: impl Into<String>) -> Self {
        Self {
            key,
            page,
            lines,
            label: label.into(),
            author: None,
            tone: Tone::Warning,
        }
    }
    /// Names the author on hover, focus and in the accessibility tree.
    #[must_use]
    pub fn with_author(mut self, name: impl Into<String>) -> Self {
        self.author = Some(name.into());
        self
    }
    /// Sets the semantic color of this highlight.
    #[must_use]
    pub fn with_tone(mut self, tone: Tone) -> Self {
        self.tone = tone;
        self
    }
    fn title(&self) -> &str {
        if self.label.trim().is_empty() {
            "Note"
        } else {
            &self.label
        }
    }
    fn name(&self) -> String {
        let mut name = display_text(self.title()).into_owned();
        if let Some(author) = self.author.as_ref().filter(|a| !a.trim().is_empty()) {
            name.push_str(" · ");
            name.push_str(&display_text(author));
        }
        name
    }
}

// Each pin owns one stop. A group expands in place with a second stop to cycle
// through notes, keeping both buttons reachable even on a narrow phone.
pub(super) const FIRST: u64 = 1 << 32;
struct Pin {
    rect: Rect,
    entries: Vec<usize>,
}
impl Pin {
    fn stop(&self) -> u64 {
        FIRST + self.entries[0] as u64 * 2
    }
}
#[derive(Default)]
pub(super) struct Marks {
    all: Vec<PdfMark>,
    pins: Vec<Pin>,
    quads: Vec<(Rect, Tone)>,
    choice: Option<usize>,
    actions: VecDeque<(u64, Rect)>,
}

impl PdfView {
    /// Replaces the notes. The next layout projects only those on visible sheets.
    pub fn set_marks(&mut self, mut marks: Vec<PdfMark>) {
        marks.sort_by_key(|m| m.page);
        self.marks = Marks {
            all: marks,
            ..Marks::default()
        };
        let nav = &mut self.shell.nav;
        // Pin stops use positions in the sorted list, not permanent note keys.
        let pins = FIRST..page_issues::RETRY;
        if nav.focus.is_some_and(|k| pins.contains(&k)) {
            nav.focus_on(PAGES);
        }
        nav.pressed = nav.pressed.filter(|k| !pins.contains(k));
        nav.hover = nav.hover.filter(|k| !pins.contains(k));
        nav.forget_ids(pins);
    }
    /// The pin in window coordinates at the last layout, shared by coincident notes.
    #[must_use]
    pub fn mark_anchor(&self, key: u64) -> Option<Rect> {
        self.marks
            .pins
            .iter()
            .find(|pin| pin.entries.iter().any(|&i| self.marks.all[i].key == key))
            .map(|pin| pin.rect)
    }
    /// Takes the key and pin rectangle of a chosen note, for an editor supplied by the host.
    pub fn take_mark_action(&mut self) -> Option<(u64, Rect)> {
        self.marks.actions.pop_front()
    }
    pub(super) fn project_marks(&mut self, ctx: &UiContext<'_>) {
        let view = self.pane.viewport;
        let pages = self.visible_pages();
        let mut visible = Vec::new();
        let mut quads = std::mem::take(&mut self.marks.quads);
        quads.clear();
        let start = self.marks.all.partition_point(|m| m.page < pages.start);
        for (i, m) in self
            .marks
            .all
            .iter()
            .enumerate()
            .skip(start)
            .take_while(|(_, m)| m.page < pages.end)
        {
            let first = quads.len();
            quads.extend(
                m.lines
                    .iter()
                    .filter_map(|&line| self.page_rect(m.page, line).map(|r| (r, m.tone))),
            );
            if let Some((r, _)) = quads.get(first) {
                visible.push((r.center().y, i));
            }
        }
        self.marks.quads = quads;
        let marks = &mut self.marks;
        marks.pins.clear();
        let side = ctx.control_height();
        let gap = ctx.theme.spacing.touch_gap;
        let edge = if ctx.compact {
            ctx.theme.focus_width + ctx.theme.focus_offset
        } else {
            ctx.theme.spacing.s2
        };
        if view.width < side * 2. + gap + edge * 2. || view.height < side + edge * 2. {
            return;
        }
        visible.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (y, i) in visible {
            let y = (y - side / 2.).clamp(view.y + edge, view.bottom() - side - edge);
            if let Some(last) = marks.pins.last_mut() {
                if y < last.rect.bottom() + gap {
                    last.entries.push(i);
                    continue;
                }
            }
            marks.pins.push(Pin {
                rect: Rect::new(view.right() - side - edge, y, side, side),
                entries: vec![i],
            });
        }
        if !marks
            .pins
            .iter()
            .any(|p| p.entries.len() > 1 && marks.chosen(p).is_some())
        {
            marks.choice = None;
        }
    }
}

impl Marks {
    fn chosen(&self, pin: &Pin) -> Option<usize> {
        self.choice
            .and_then(|i| pin.entries.iter().position(|&n| n == i))
    }
    pub(super) fn highlights(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        for &(r, tone) in &self.quads {
            c.fill_rect(r, tone.color(ctx.theme).with_alpha(0.26));
        }
    }
    pub(super) fn buttons(&self, doc: &mut Doc, view: Rect, shell: &Shell, ctx: &UiContext<'_>) {
        let nav = &shell.nav;
        let t = ctx.theme;
        let p = &t.palette;
        let s = t.spacing;
        for pin in &self.pins {
            let key = pin.stop();
            let count = pin.entries.len();
            let current = self.chosen(pin);
            let mark = &self.all[pin.entries[current.unwrap_or(0)]];
            let name = mark.name();
            let r = pin.rect;
            let over = nav.hover == Some(key) || nav.focus_key(ctx, shell.id) == Some(key);
            // Keep the passage itself readable, even when its highlight
            // spans the full width. Leave the right lane free for other pins.
            let above = r.y - r.height - s.touch_gap;
            let below = r.bottom() + s.touch_gap;
            let top = view.y + t.focus_width + t.focus_offset;
            let y = if ctx.compact && (top..top + r.height).contains(&above) {
                // Use the margin just under the toolbar when a full row
                // would otherwise leave too little space for the heading.
                top
            } else if above >= view.y + s.s2 {
                above
            } else if below + r.height <= view.bottom() - s.s2 {
                below
            } else {
                r.y
            };
            let mut left = r.x;
            let mut cycle = None;
            if let Some(index) = current {
                let next = Rect::new(r.x - r.width - s.touch_gap, y, r.width, r.height);
                left = next.x;
                doc.rect(
                    next,
                    t.radii.md,
                    Some(p.surface_overlay),
                    Some((t.border_width(), p.border)),
                );
                cycle = Some(
                    Stop::new(key + 1, next, "Next note")
                        .chrome(Chrome::Icon(IconName::ChevronRight))
                        .described(format!("{} of {count}", index + 1)),
                );
            }
            if current.is_some() || (over && self.choice.is_none()) {
                let text = match current {
                    Some(n) => format!("{} / {count}   {name}", n + 1),
                    None => name.clone(),
                };
                let width = (left - view.x - s.s2 * 2.)
                    .min(text_width(&text, t.type_scale.copy) + s.s3 * 2.);
                if width > r.height {
                    let label = Rect::new(left - s.s2 - width, y, width, r.height);
                    doc.rect(
                        label,
                        t.radii.md,
                        Some(p.surface_overlay),
                        Some((t.border_width(), p.border)),
                    );
                    let mut body = label.inset(Insets::symmetric(s.s3, 0.));
                    if ctx.compact && (current.is_some() || mark.author.is_some()) {
                        let mut detail = current
                            .map(|i| format!("{} of {count}", i + 1))
                            .unwrap_or_default();
                        if let Some(author) = mark.author.as_ref().filter(|a| !a.trim().is_empty())
                        {
                            if !detail.is_empty() {
                                detail.push_str(" · ");
                            }
                            detail.push_str(&display_text(author));
                        }
                        body.height *= 0.5;
                        body.y += s.s0_5;
                        doc.text(body, mark.title(), t.type_scale.copy, p.text);
                        body.y += body.height - s.s1;
                        doc.text(body, &detail, t.type_scale.meta, p.muted);
                    } else {
                        doc.text(body, &text, t.type_scale.copy, p.text);
                    }
                }
            }
            doc.rect(
                r,
                t.radii.md,
                Some(p.surface_overlay),
                Some((t.border_width(), p.field_border(over))),
            );
            if count > 1 && current.is_none() {
                doc.stop(
                    Stop::new(key, r, format!("{count} notes"))
                        .described(name)
                        .labelled(count.to_string())
                        .chrome(Chrome::Choice(false)),
                );
            } else {
                doc.stop(Stop::new(key, r, name).chrome(Chrome::Icon(IconName::Chat)));
            }
            if let Some(next) = cycle {
                doc.stop(next);
            }
        }
    }
    pub(super) fn activate(&mut self, key: u64, nav: &mut Nav) -> EventResponse {
        let Some(pin) = self
            .pins
            .iter()
            .find(|p| key == p.stop() || key == p.stop() + 1)
        else {
            return EventResponse::IGNORED;
        };
        let n = self.chosen(pin);
        if key != pin.stop() {
            self.choice = Some(pin.entries[(n.unwrap_or(0) + 1) % pin.entries.len()]);
        } else if pin.entries.len() > 1 && n.is_none() {
            self.choice = Some(pin.entries[0]);
        } else {
            let mark = &self.all[pin.entries[n.unwrap_or(0)]];
            self.actions.push_back((mark.key, pin.rect));
            self.choice = None;
        }
        nav.focus_on(pin.stop());
        EventResponse::HANDLED_REPAINT
    }
    pub(super) fn cancel(&mut self) -> bool {
        self.choice.take().is_some()
    }
}
