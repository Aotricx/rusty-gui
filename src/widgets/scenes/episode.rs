use super::*;
use crate::{scene::ImageData, widgets::voice::clock};
use std::{sync::Arc, time::Duration};

/// A named starting point in a recording.
pub struct Chapter {
    start: Duration,
    title: String,
    cover: Option<Arc<ImageData>>,
}
impl Chapter {
    /// Starts at a position measured from the beginning of the recording.
    pub fn new(start: Duration, title: impl Into<String>) -> Self {
        Self {
            start,
            title: title.into(),
            cover: None,
        }
    }
    /// Illustrates the chapter with a shared picture fitted inside the available space.
    #[must_use]
    pub fn with_cover(mut self, image: Arc<ImageData>) -> Self {
        self.cover = Some(image);
        self
    }
}

struct ChapterPage {
    chapter: Chapter,
    number: usize,
    end: Duration,
}
impl ScenePage for ChapterPage {
    const NAME: &'static str = "chapter";
    fn heading(&self) -> String {
        self.chapter.title.clone()
    }
    fn detail(&self) -> String {
        format!("{} to {}", clock(self.chapter.start), clock(self.end))
    }
    fn draw(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        if let Some(image) = &self.chapter.cover {
            let scale = (r.width / image.width() as f32).min(r.height / image.height() as f32);
            let (w, h) = (image.width() as f32 * scale, image.height() as f32 * scale);
            let area = Rect::new(r.center().x - w * 0.5, r.center().y - h * 0.5, w, h);
            c.draw_shared_image(
                image,
                area,
                area,
                CornerRadii::all(t.radii.xxl).inner(t.spacing.s4),
                1.,
            );
            return;
        }
        let p = &t.palette;
        let hues = [6, 2, 4, 0, 1];
        let hue = data_color(t, hues[self.number % hues.len()]);
        let other = data_color(t, hues[(self.number + 1) % hues.len()]);
        c.fill_rect(r, p.surface.mix(hue, 0.19));
        for (x, y, color) in [(0.22, 0.14, hue), (0.78, 0.86, other)] {
            let center = at(r, x, y);
            for i in (1..=14).rev() {
                let radius = (r.width * 0.54).min(r.height) * i as f32 / 14.;
                c.fill_circle(center, radius, p.surface.mix(color, 0.9 - i as f32 * 0.04));
                c.fill_circle(
                    center,
                    (radius - t.border_width()).max(0.),
                    p.surface.mix(color, 0.28 + i as f32 * 0.03),
                );
            }
        }
    }
}

// Keep the chapter arrows in the normal Tab order and use the same navigation
// and accessibility actions as the other panels.
struct ChapterArt {
    panel: ScenePanel<ChapterPage>,
    episode: String,
    art: Rect,
    line: Rect,
}
impl Widget for ChapterArt {
    fn id(&self) -> WidgetId {
        self.panel.id()
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let t = ctx.theme;
        let h = if self.panel.pages.is_empty() {
            0.
        } else {
            t.type_scale.display * 5. + t.spacing.s2
        };
        c.constrain(Size::new(t.spacing.s8 * 15., h + ctx.control_height()))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let s = ctx.theme.spacing;
        let h = ctx.control_height();
        let w = if self.panel.pages.len() > 1 {
            2. * h + s.touch_gap
        } else {
            0.
        };
        self.art = Rect::new(r.x, r.y, r.width, (r.height - h - s.s2).max(0.));
        self.line = Rect::new(r.x, r.bottom() - h, r.width - w, h);
        let name = format!("{}, {}", self.episode, self.panel.summary());
        let mut node = LayoutNode::new(self.id(), &name, WidgetRole::Surface, r).with_semantics(
            Semantics::new(AccessRole::Group)
                .named(name.as_str())
                .live(LivePoliteness::Polite),
        );
        if w > 0. {
            node.children = self
                .panel
                .nav
                .layout(Rect::new(r.right() - w, self.line.y, w, h), ctx)
                .children;
        }
        node
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let n = self.panel.pages.len();
        let label = if let Some(page) = self.panel.current() {
            if !self.art.is_empty() {
                illustration(c, self.art, t, |c| page.draw(c, self.art, t));
            }
            if n > 1 {
                Widget::paint(&self.panel.nav, c, ctx);
            }
            format!("Chapter {} of {}", self.panel.at + 1, n)
        } else {
            "No chapters".into()
        };
        line_label(
            c,
            self.line,
            &label,
            t.type_scale.copy,
            FontWeight::Medium,
            t.palette.muted,
            false,
        );
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        self.panel.handle_event(e, ctx)
    }
    fn handle_accessibility_action(
        &mut self,
        id: WidgetId,
        a: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        self.panel.handle_accessibility_action(id, a, ctx)
    }
}

// Use a full-width, two-line disclosure for the chapter's title and bounds.
struct ChapterTitle {
    list: PickList,
    art: Shared<ChapterArt>,
    touch_y: Option<f32>,
}
impl Widget for ChapterTitle {
    fn id(&self) -> WidgetId {
        self.list.id()
    }
    fn wants_tick(&self) -> bool {
        self.list.wants_tick()
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let t = ctx.theme;
        c.constrain(Size::new(
            t.spacing.s8 * 15.,
            (t.type_scale.heading + t.type_scale.copy + t.spacing.s4).max(ctx.control_height()),
        ))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.list.layout(r, ctx)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let (p, s, a) = (&t.palette, t.spacing, t.type_scale);
        let control = &self.list.control;
        let r = control.bounds;
        control.focus(c, ctx);
        if !control.disabled && (control.hovered || control.pressed) {
            c.fill_rounded_rect(
                Rect::new(r.x - s.s2, r.y, r.width + 2. * s.s2, r.height),
                CornerRadii::all(t.radii.control()),
                if control.pressed { p.press } else { p.hover },
            );
        }
        let art = self.art.borrow();
        let mut text = r;
        if !control.disabled {
            let icon = if self.list.is_open() {
                IconName::ChevronUp
            } else {
                IconName::ChevronDown
            };
            let spot = Rect::new(
                r.right() - s.s6,
                r.y + (a.heading + s.s1 - s.s4) * 0.5,
                s.s4,
                s.s4,
            );
            crate::widgets::draw_icon(c, spot, icon, t.focus_width, p.muted);
            text.width -= s.s8;
        }
        if let Some(page) = art.panel.current() {
            let h = a.heading + s.s1;
            line_label(
                c,
                Rect::new(text.x, text.y, text.width, h),
                &page.heading(),
                a.heading,
                FontWeight::SemiBold,
                p.text,
                false,
            );
            line_label(
                c,
                Rect::new(text.x, text.y + h, r.width, text.height - h),
                &format!("{}  ·  {}", page.detail(), art.episode),
                a.copy,
                FontWeight::Regular,
                p.muted,
                false,
            );
        } else {
            line_label(
                c,
                text,
                &art.episode,
                a.heading,
                FontWeight::SemiBold,
                p.text,
                false,
            );
        }
        self.list.paint_options(c, ctx);
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        match e {
            Event::PointerDown { pos, .. }
                if self
                    .list
                    .overlay_bounds()
                    .is_some_and(|r| r.contains_half_open(*pos))
                    && e.pointer_info()
                        .is_some_and(|i| i.kind == PointerKind::Touch) =>
            {
                self.touch_y = Some(pos.y)
            }
            Event::PointerMove(pos) if self.list.is_open() => {
                if let Some(y) = self.touch_y {
                    self.touch_y = Some(pos.y);
                    if let Some(menu) = self.list.overlay_bounds() {
                        return self.list.handle_event(
                            &Event::Scroll {
                                pos: menu.center(),
                                delta_y: y - pos.y,
                                delta_x: 0.,
                                modifiers: Modifiers::default(),
                            },
                            ctx,
                        );
                    }
                }
            }
            Event::PointerUp { .. } | Event::FocusLost => self.touch_y = None,
            _ => {}
        }
        self.list.handle_event(e, ctx)
    }
    fn handle_accessibility_action(
        &mut self,
        id: WidgetId,
        a: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        if self.list.is_open() && matches!(a, AccessAction::Press) {
            if let Some(row) = self.list.option_bounds(id, ctx) {
                let pos = row.center();
                let button = MouseButton::Left;
                let modifiers = Modifiers::default();
                self.list.handle_event(
                    &Event::PointerDown {
                        pos,
                        button,
                        modifiers,
                    },
                    ctx,
                );
                return self.list.handle_event(
                    &Event::PointerUp {
                        pos,
                        button,
                        modifiers,
                    },
                    ctx,
                );
            }
        }
        self.list.handle_accessibility_action(id, a, ctx)
    }
}

/// A [SoundTrack] with chapter navigation using its seek queue, waveform and play button.
pub struct EpisodePlayer {
    column: Column,
    chapters: Shared<ChapterArt>,
    title: Shared<ChapterTitle>,
    bounds: Rect,
    track: Shared<SoundTrack>,
}
impl SoundTrack {
    /// Adds illustrated chapter navigation. Markers beyond the recording are ignored.
    pub fn with_chapters(
        self,
        episode: impl Into<String>,
        chapters: impl IntoIterator<Item = Chapter>,
    ) -> EpisodePlayer {
        let episode = episode.into();
        let mut markers: Vec<_> = chapters
            .into_iter()
            .filter(|v| v.start < self.length())
            .collect();
        markers.sort_by_key(|v| v.start);
        markers.dedup_by_key(|v| v.start);
        if markers.first().is_some_and(|v| !v.start.is_zero()) {
            markers.insert(0, Chapter::new(Duration::ZERO, episode.clone()));
        }

        let list = PickList::new(
            markers
                .iter()
                .map(|m| format!("{}   ·   {}", m.title, clock(m.start))),
        )
        .with_label("Choose chapter")
        .with_disabled(markers.len() < 2);
        let mut end = self.length();
        let mut pages: Vec<_> = markers
            .into_iter()
            .enumerate()
            .rev()
            .map(|(number, chapter)| {
                let page = ChapterPage {
                    number,
                    chapter,
                    end,
                };
                end = page.chapter.start;
                page
            })
            .collect();
        pages.reverse();
        let chapters = shared(ChapterArt {
            panel: ScenePanel::new(pages),
            episode: episode.clone(),
            art: Rect::ZERO,
            line: Rect::ZERO,
        });
        let title = shared(ChapterTitle {
            list,
            art: chapters.clone(),
            touch_y: None,
        });
        let track = shared(self.with_label(episode));
        track.borrow_mut().show_total = true;
        let fill = Sizing::new(Length::Fill, Length::Shrink);
        let column = Column::new()
            .push_sized(chapters.clone(), Sizing::fill())
            .push_sized(title.clone(), fill)
            .push_sized(track.clone(), fill);
        let mut result = EpisodePlayer {
            column,
            title,
            bounds: Rect::ZERO,
            chapters,
            track,
        };
        result.sync();
        result
    }
}
impl EpisodePlayer {
    /// Visible title, absent in recordings without markers.
    pub fn chapter(&self) -> Option<String> {
        self.chapters
            .borrow()
            .panel
            .current()
            .map(ScenePage::heading)
    }
    /// Updates the waveform and chapter from the player.
    pub fn follow(&mut self, status: &crate::media::PlayerStatus) -> bool {
        let changed = self.track.borrow_mut().follow(status);
        self.sync() || changed
    }
    /// Reflects an app-driven seek without issuing a new request.
    pub fn set_position(&mut self, position: Duration) {
        self.track.borrow_mut().set_position(position);
        self.sync();
    }
    /// Returns the next transport request, including chapter jumps.
    pub fn take_event(&mut self) -> Option<SoundTrackEvent> {
        self.track.borrow_mut().take_event()
    }
    fn sync(&mut self) -> bool {
        let mut art = self.chapters.borrow_mut();
        let pages = &mut art.panel;
        let mut title = self.title.borrow_mut();
        let mut track = self.track.borrow_mut();
        if let Some(i) = pages.take_changed().or_else(|| title.list.take_changed()) {
            track.seek(pages.pages[i].chapter.start);
        }
        let at = track.position();
        let i = pages
            .pages
            .partition_point(|p| p.chapter.start <= at)
            .saturating_sub(1);
        let changed = i != pages.at;
        pages.select(i);
        if !title.list.is_open() && title.list.selected() != Some(i) {
            title.list.set_selected(i);
        }
        changed
    }
    fn marks(&self, c: &mut Canvas<'_>, t: &Theme) {
        let track = self.track.borrow();
        let (wave, hover) = track.timeline();
        if wave.is_empty() || track.length().is_zero() {
            return;
        }
        let art = self.chapters.borrow();
        let s = t.spacing;
        let p = &t.palette;
        let mut tip = None;
        let mut nearest = s.s2;
        for page in &art.panel.pages {
            let part = page.chapter.start.as_secs_f32() / track.length().as_secs_f32();
            if part > 1. {
                break;
            }
            let x = wave.x + wave.width * part;
            c.draw_line(
                Point::new(x, wave.bottom() - s.s1_5),
                Point::new(x, wave.bottom() - s.s0_5),
                t.focus_width,
                p.text,
            );
            if let Some(pos) = hover {
                let d = (pos.x - x).abs();
                if d < nearest {
                    nearest = d;
                    tip = Some((page, x));
                }
            }
        }
        if let Some((page, x)) = tip {
            let mut text = format!("{}  ·  {}", clock(page.chapter.start), page.chapter.title);
            let size = t.type_scale.copy;
            // Keep both lines above the wave legible while inspecting a mark.
            let width = |label: &str| {
                crate::font::measure_text(label, size, FontWeight::Medium)
                    .width
                    .ceil()
                    + s.s5
            };
            let room = wave.width + s.s2;
            if width(&text) > room {
                text.clone_from(&page.chapter.title);
            }
            let w = width(&text).min(room);
            let left = wave.x - s.s1;
            let x0 = (x - w * 0.5).clamp(left, left + (room - w).max(0.));
            let h = crate::font::line_height(size) + s.s2;
            let area = Rect::new(x0, wave.bottom() - s.s3 - h, w, h);
            c.fill_polygon(
                &[
                    Point::new(x - s.s1_5, area.bottom() - s.s0_5),
                    Point::new(x + s.s1_5, area.bottom() - s.s0_5),
                    Point::new(x, area.bottom() + s.s1),
                ],
                p.border,
            );
            let corners = CornerRadii::all(t.radii.md);
            c.fill_rounded_rect(area, corners, p.surface_overlay);
            c.stroke_rounded_rect(area, corners, t.border_width(), p.border);
            line_label(
                c,
                area.inset(Insets::symmetric(s.s2, 0.)),
                &text,
                size,
                FontWeight::Medium,
                p.text,
                true,
            );
        }
    }
}
impl Widget for EpisodePlayer {
    fn id(&self) -> WidgetId {
        self.column.id()
    }
    fn wants_tick(&self) -> bool {
        self.column.wants_tick()
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let pad = ctx.theme.spacing.s4 * 2.;
        let inner = self.column.measure(c, ctx);
        c.constrain(Size::new(inner.width + pad, inner.height + pad))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        let mut node = self
            .column
            .layout(r.inset(Insets::all(ctx.theme.spacing.s4)), ctx);
        node.bounds = r;
        node
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let corners = CornerRadii::all(t.radii.xxl);
        c.fill_rounded_rect(self.bounds, corners, t.palette.surface);
        c.stroke_rounded_rect(self.bounds, corners, t.border_width(), t.palette.border);
        self.column.paint(c, ctx);
        if !self.title.borrow().list.is_open() {
            self.marks(c, t);
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let mut result = self.column.handle_event(e, ctx);
        result.needs_repaint |= self.sync();
        result
    }
    fn handle_accessibility_action(
        &mut self,
        id: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        let mut result = self.column.handle_accessibility_action(id, action, ctx);
        result.needs_repaint |= self.sync();
        result
    }
}
