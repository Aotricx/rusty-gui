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
    episode: Arc<str>,
    number: usize,
    total: usize,
}
impl ScenePage for ChapterPage {
    const NAME: &'static str = "chapter";
    fn heading(&self) -> String {
        self.chapter.title.clone()
    }
    fn detail(&self) -> String {
        format!("{}   ·   {}", clock(self.chapter.start), self.episode)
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
        for (x, y, color) in [(0., 0.18, hue), (1., 0.85, other)] {
            let center = at(r, x, y);
            for i in (1..=14).rev() {
                let radius = (r.width * 0.4).min(r.height) * i as f32 / 14.;
                c.fill_circle(center, radius, p.surface.mix(color, 0.9 - i as f32 * 0.04));
                c.fill_circle(
                    center,
                    (radius - t.border_width()).max(0.),
                    p.surface.mix(color, 0.28 + i as f32 * 0.03),
                );
            }
        }
        let text = if r.width + t.spacing.s4 * 2. < t.type_scale.heading * 18. {
            format!("Chapter {}", self.number + 1)
        } else {
            format!("Chapter {} of {}", self.number + 1, self.total)
        };
        let width = (crate::font::measure_text(&text, t.type_scale.copy, FontWeight::Medium).width
            + t.spacing.s8)
            .min(r.width);
        let pill = Rect::new(
            r.center().x - width * 0.5,
            r.center().y - t.spacing.s4,
            width,
            t.spacing.s8,
        );
        c.fill_rounded_rect(pill, CornerRadii::all(t.radii.pill), p.surface);
        line_label(
            c,
            pill,
            &text,
            t.type_scale.copy,
            FontWeight::Medium,
            p.text,
            true,
        );
    }
}

/// A [SoundTrack] with chapter navigation using its seek queue, waveform and play button.
pub struct EpisodePlayer {
    column: Column,
    chapters: Shared<ScenePanel<ChapterPage>>,
    track: Shared<SoundTrack>,
}
impl SoundTrack {
    /// Adds illustrated chapter navigation. Markers beyond the recording are ignored.
    pub fn with_chapters(
        self,
        episode: impl Into<String>,
        chapters: impl IntoIterator<Item = Chapter>,
    ) -> EpisodePlayer {
        let episode: Arc<str> = episode.into().into();
        let mut markers: Vec<_> = chapters
            .into_iter()
            .filter(|v| v.start < self.length())
            .collect();
        markers.sort_by_key(|v| v.start);
        markers.dedup_by_key(|v| v.start);
        if markers.first().is_some_and(|v| !v.start.is_zero()) {
            markers.insert(0, Chapter::new(Duration::ZERO, episode.as_ref()));
        }
        let total = markers.len();
        let chapters = shared(ScenePanel::new(markers.into_iter().enumerate().map(
            |(number, chapter)| ChapterPage {
                number,
                total,
                episode: episode.clone(),
                chapter,
            },
        )));
        let track = shared(self.with_label(episode.as_ref()));
        let fill = Sizing::new(Length::Fill, Length::Shrink);
        let column = Column::new()
            .push_sized(chapters.clone(), Sizing::fill())
            .push_sized(track.clone(), fill);
        let mut result = EpisodePlayer {
            column,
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
        self.chapters.borrow().current().map(ScenePage::heading)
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
        let mut pages = self.chapters.borrow_mut();
        let mut track = self.track.borrow_mut();
        if let Some(i) = pages.take_changed() {
            track.seek(pages.pages[i].chapter.start);
            return true;
        }
        let at = track.position();
        let i = pages
            .pages
            .partition_point(|p| p.chapter.start <= at)
            .saturating_sub(1);
        let changed = i != pages.at;
        pages.select(i);
        changed
    }
}
impl Widget for EpisodePlayer {
    fn id(&self) -> WidgetId {
        self.column.id()
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        self.column.measure(c, ctx)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.column.layout(r, ctx)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        self.column.paint(c, ctx);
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
