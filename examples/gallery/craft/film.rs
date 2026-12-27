//! A small film studio: clips on a timeline, their colors, a sticker that flies in, and the sound.
//! All of it is made from the tools, and only the pictures are its own.
use super::{
    super::stage::{Held, entered},
    badge, film, moves, photo_look,
    scenes::{LONG, WIDE, picture},
};
use rusty_gui::{AccessAction, Router, font, input::RouteItem, prelude::*, scene::ImageData};
use std::sync::Arc;

const PLAY: usize = 0;
const CHOICE: usize = 1;
const PLACES: usize = 2;
const PAGE: usize = 3;
/// What the places of the app are called.
const NAMES: [(&str, IconName); 5] = [
    ("Cut", IconName::Columns),
    ("Color", IconName::Palette),
    ("Sticker", IconName::Star),
    ("Motion", IconName::Diagram),
    ("Sound", IconName::Volume),
];
/// How wide the frame of the film is where the sticker's way is counted.
const FRAME: Size = Size {
    width: 1280.,
    height: 720.,
};

pub struct Studio {
    id: WidgetId,
    router: Router<usize>,
    play: IconButton,
    timeline: Held<VideoTimeline>,
    grade: Held<GradingWheels>,
    adjust: Held<AdjustStrip>,
    tones: Held<ToneHistogram>,
    sticker: Held<StickerMaker>,
    curves: Held<CurveEditor>,
    desk: Held<MixerDesk>,
    tabs: TabBar,
    choice: SegmentedControl,
    pages: Vec<Page>,
    page: usize,
    playing: bool,
    /// Which picture of which film is developed, and the look it has.
    shown: Option<(usize, u32, PhotoLook)>,
    picture: Option<Arc<ImageData>>,
    badge: Arc<ImageData>,
    image: WidgetId,
    rects: Rects,
    wide: bool,
}
/// Where everything lies.
#[derive(Clone, Copy, Default)]
struct Rects {
    view: Rect,
    play: Rect,
    clock: Rect,
    places: Rect,
    panel: Rect,
    cut: Rect,
}
type Page = Scrollable<Container<Column>>;
fn page(parts: Column) -> Page {
    Scrollable::new(Container::new(parts).with_padding(Insets::symmetric(16., 12.)))
}
fn fill() -> Sizing {
    Sizing::new(Length::Fill, Length::Shrink)
}
impl Studio {
    pub fn new() -> Self {
        let mut cut = film();
        let mut tracks = vec![TimelineTrack::new(
            "Sticker",
            TrackKind::Words,
            [TimelineClip::new("sticker", "Film club", 5.6, 6.)],
        )];
        tracks.extend(cut.tracks().iter().cloned());
        cut.set_tracks(tracks);
        cut.set_position(8.4);
        cut.choose(None);
        let timeline = Held::new(cut);
        let grade = Held::new(super::wheels());
        let adjust = Held::new(AdjustStrip::photo(&photo_look()));
        let tones = Held::new(ToneHistogram::new(&picture(0, 0., 0.3)));
        let sticker = Held::new(StickerMaker::new(badge()));
        let curves = Held::new(moves());
        let desk = Held::new(MixerDesk::new([
            MixerChannel::new("Music").with_level(-5.),
            MixerChannel::new("Sounds").with_level(-8.).with_pan(0.2),
        ]));
        let one = |c: Column| page(c.with_gap(16.));
        let pages = vec![
            one(Column::new().push_sized(timeline.share(), fill())),
            one(Column::new()
                .push_sized(tones.share(), fill())
                .push_sized(adjust.share(), fill())
                .push_sized(grade.share(), fill())),
            one(Column::new().push_sized(sticker.share(), fill())),
            one(Column::new().push_sized(curves.share(), fill())),
            one(Column::new().push_sized(desk.share(), fill())),
        ];
        let options = NAMES[1..]
            .iter()
            .map(|(name, _)| SegmentOption::new(*name, *name))
            .collect();
        let mut studio = Self {
            id: WidgetId::next(),
            router: Router::new(),
            play: IconButton::new(IconName::Play, "Play")
                .with_variant(IconButtonVariant::Primary)
                .with_round(true),
            timeline,
            grade,
            adjust,
            tones,
            badge: Arc::new(badge().picture(512)),
            sticker,
            curves,
            desk,
            tabs: TabBar::new(NAMES.map(|(name, icon)| TabBarItem::new(name, icon))),
            choice: SegmentedControl::new(options).with_label("What to work on"),
            pages,
            page: 0,
            playing: false,
            shown: None,
            picture: None,
            image: WidgetId::next(),
            rects: Rects::default(),
            wide: false,
        };
        studio.develop();
        studio
    }
    /// Opens one of its places without a press, for pictures.
    pub fn at_page(mut self, page: usize) -> Self {
        self.page = page.min(NAMES.len() - 1);
        self.tabs.set_selected(self.page);
        let name = NAMES[self.page.max(1)].0;
        self.choice = self.choice.with_selected(name);
        self
    }
    #[allow(dead_code)]
    pub fn is_playing(&self) -> bool {
        self.playing
    }
    pub fn position(&self) -> f64 {
        self.timeline.with(|t| t.position())
    }
    fn look(&self) -> PhotoLook {
        let look = self.adjust.with(|a| a.photo_look());
        look.with_grade(self.grade.with(|g| g.grade()))
    }
    /// The clip a track of this name shows now.
    fn clip(&self, track: &str) -> Option<TimelineClip> {
        self.timeline.with(|t| {
            let at = t.position();
            let track = t.tracks().iter().find(|t| t.name() == track)?;
            track.clip_at(at).filter(|_| !track.is_off()).cloned()
        })
    }
    /// Develops the picture at the line, when it is another one or looks different.
    fn develop(&mut self) -> bool {
        let at = self.position();
        let clip = self.clip("Film");
        let Some((source, film)) = clip.and_then(|c| {
            let film = ["a", "b", "c", "d"]
                .iter()
                .position(|id| *id == c.origin())?;
            Some((c.source_at(at)? as f32, film))
        }) else {
            self.shown = None;
            return self.picture.take().is_some();
        };
        let key = (film, (source.min(LONG) * 12.) as u32, self.look());
        if self.shown.as_ref() == Some(&key) {
            return false;
        }
        let fine = if self.wide { 720. } else { 540. };
        let picture = key.2.apply(&picture(film, source, fine / WIDE));
        self.tones.with(|t| t.set_picture(&picture));
        self.picture = Some(Arc::new(picture));
        self.shown = Some(key);
        true
    }
    /// How loud each track is, through its fader.
    fn listen(&mut self) {
        let at = self.position();
        let tracks = ["Music", "Sounds"].map(|name| {
            let clip = self.clip(name).filter(|_| self.playing);
            clip.map_or(0., |c| c.peak_at(at))
        });
        self.desk.with(|desk| {
            let mut all: Vec<[f32; 2]> = Vec::new();
            let mut sum = [0_f32; 2];
            for (i, loud) in tracks.into_iter().enumerate() {
                let one = desk.gains(i).map(|g| g * loud * 0.9);
                sum = [sum[0] + one[0], sum[1] + one[1]];
                all.push(one);
            }
            all.push(sum);
            desk.set_levels(&all);
        });
    }
    /// Puts everything at the second the line is at.
    fn follow(&mut self) {
        let at = self.position();
        if let Some(clip) = self.clip("Sticker") {
            let part = (at - clip.start()) / clip.length().max(0.01);
            self.curves.with(|c| c.set_position(part as f32 * 6.));
        }
        self.listen();
    }
    fn set_playing(&mut self, on: bool) {
        if on && self.position() >= self.timeline.with(|t| t.length()) - 0.05 {
            self.timeline.with(|t| t.set_position(0.));
        }
        self.playing = on;
        self.timeline.with(|t| t.set_playing(on));
        let (icon, name) = if on {
            (IconName::Pause, "Pause")
        } else {
            (IconName::Play, "Play")
        };
        self.play = IconButton::new(icon, name)
            .with_variant(IconButtonVariant::Primary)
            .with_round(true);
        self.listen();
    }
    fn run(&mut self, e: &Event) -> EventResponse {
        let mut changed = false;
        if self.play.was_clicked() {
            self.set_playing(!self.playing);
            changed = true;
        }
        if let (Event::Tick { dt_ms }, true) = (e, self.playing) {
            let next = self.position() + f64::from(dt_ms.min(100.)) / 1000.;
            let end = self.timeline.with(|t| t.length());
            self.timeline.with(|t| t.set_position(next.min(end)));
            if next >= end {
                self.set_playing(false);
            }
            changed = true;
        }
        while let Some(change) = self.timeline.with(VideoTimeline::take_change) {
            if self.playing && matches!(change, TimelineChange::Sought(_)) {
                self.set_playing(false);
            }
            changed = true;
        }
        // The line of the curves is that of the film.
        while let Some(change) = self.curves.with(CurveEditor::take_change) {
            if let (Some(time), Some(clip)) = (change, self.clip("Sticker")) {
                let at = clip.start() + f64::from(time) / 6. * clip.length();
                self.timeline
                    .with(|t| t.set_position(at.min(clip.end() - 0.01)));
            }
            changed = true;
        }
        if self.sticker.with(StickerMaker::take_change) {
            self.badge = Arc::new(self.sticker.with(|s| s.sticker().picture(512)));
            changed = true;
        }
        changed |= self.grade.with(GradingWheels::take_change).is_some();
        changed |= self.adjust.with(AdjustStrip::take_change).is_some();
        changed |= self.desk.with(MixerDesk::take_change).is_some();
        if let Some(page) = self.tabs.take_choice() {
            self.page = page;
            changed = true;
        }
        if self.choice.take_changed() {
            let name = self.choice.selected().unwrap_or("Color");
            self.page = NAMES.iter().position(|n| n.0 == name).unwrap_or(1);
            self.tabs.set_selected(self.page);
            changed = true;
        }
        if changed {
            self.follow();
            self.develop();
        }
        EventResponse {
            needs_repaint: changed,
            request_tick: self.wants_tick(),
            ..EventResponse::IGNORED
        }
    }
    fn focus(&self) -> Option<WidgetId> {
        match *self.router.focused()? {
            PLAY => Some(self.play.id()),
            CHOICE => Some(self.choice.id()),
            PLACES => Some(self.tabs.id()),
            page => self.pages.get(page - PAGE).map(|p| p.id()),
        }
    }
    /// The place that is open: on a wide window the timeline has its own.
    fn open(&self) -> usize {
        if self.wide {
            self.page.max(1)
        } else {
            self.page
        }
    }
    fn paint_frame(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let (t, p) = (ctx.theme, &ctx.theme.palette);
        let r = self.rects.view;
        let round = CornerRadii::all(t.radii.md);
        c.fill_rounded_rect(r, round, Color::BLACK);
        c.push_clip(r);
        if let Some(picture) = &self.picture {
            c.draw_shared_image(picture, r, r, round, 1.);
        }
        let k = r.width / FRAME.width;
        if let Some(title) = self.clip("Titles") {
            // A title comes up and goes again.
            let at = self.position();
            let part = ((at - title.start()).min(title.end() - at) / 0.4).clamp(0., 1.) as f32;
            let size = (76. * k).max(14.);
            let line = Rect::new(r.x, r.bottom() - size * 2.3, r.width, size * 1.4);
            for (dy, ink) in [
                (size * 0.05, Color::BLACK.with_alpha(0.45 * part)),
                (0., Color::WHITE.with_alpha(part)),
            ] {
                let at = Rect::new(line.x, line.y + dy, line.width, line.height);
                words(c, at, title.name(), (size, FontWeight::SemiBold), ink, 0.5);
            }
        }
        if self.clip("Sticker").is_some() {
            let [x, y, size] = self.curves.with(|c| {
                let at = c.position();
                [0, 1, 2].map(|i| c.sample(i, at))
            });
            let side = r.height * 0.55 * size / 100.;
            let o = Point::new(r.x + r.width * x / 100., r.y + r.height * y / 100.);
            let at = Rect::new(o.x - side * 0.5, o.y - side * 0.5, side, side);
            c.draw_shared_image(&self.badge, at, at, CornerRadii::ZERO, 1.);
        }
        c.pop_clip();
        c.stroke_rounded_rect(r, round, t.border_width(), p.border);
    }
    /// Everything that can be pressed, in the order the keyboard goes.
    fn items(&mut self) -> Vec<RouteItem<'_, usize>> {
        let (open, wide, rects) = (self.open(), self.wide, self.rects);
        let mut all = vec![RouteItem::leaf(PLAY, rects.play, &mut self.play)];
        if wide {
            all.push(RouteItem::leaf(CHOICE, rects.places, &mut self.choice));
        }
        for (i, page) in self.pages.iter_mut().enumerate() {
            if i == open {
                all.push(RouteItem::leaf(PAGE + i, rects.panel, page));
            } else if wide && i == 0 {
                all.push(RouteItem::leaf(PAGE, rects.cut, page));
            }
        }
        if wide {
            // The timeline comes after what is above it.
            all.sort_by_key(|item| item.key == PAGE);
        } else {
            all.push(RouteItem::leaf(PLACES, rects.places, &mut self.tabs));
        }
        all
    }
    fn arrange(&mut self, r: Rect, ctx: &UiContext<'_>) {
        let s = ctx.theme.spacing;
        self.wide = r.width >= 760.;
        let play = ctx.theme.control_heights.touch;
        let bar = play + s.s2;
        let shape = FRAME.width / FRAME.height;
        let mut rects = Rects::default();
        if self.wide {
            let cut = self.pages[0].measure(Constraints::loose(Size::new(r.width, r.height)), ctx);
            let cut = cut.height.min(r.height * 0.5);
            rects.cut = Rect::new(r.x, r.bottom() - cut, r.width, cut);
            let top = r.height - cut;
            let side = (r.width * 0.42).clamp(330., 460.);
            let left = r.width - side;
            let most = Size::new(left - s.s4 * 2., top - bar - s.s4 - s.s2);
            let high = most.height.min(most.width / shape).max(1.);
            let y = r.y + s.s4 + (most.height - high) * 0.5;
            let x = r.x + s.s4 + (most.width - high * shape) * 0.5;
            rects.view = Rect::new(x, y, high * shape, high);
            let places = self
                .choice
                .measure(Constraints::loose(Size::new(side, bar)), ctx);
            let x = r.right() - side;
            rects.places = Rect::new(x + s.s4, r.y + s.s4, side - s.s4 * 2., places.height);
            let y = rects.places.bottom() + s.s2;
            rects.panel = Rect::new(x, y, side, r.y + top - y);
        } else {
            let wide = r.width.min((r.height * 0.36 * shape).max(1.));
            let x = r.center().x - wide * 0.5;
            rects.view = Rect::new(x, r.y, wide, wide / shape);
            let room = Constraints::loose(Size::new(r.width, r.height));
            let places = self.tabs.measure(room, ctx).height;
            rects.places = Rect::new(r.x, r.bottom() - places, r.width, places);
            let y = rects.view.bottom() + bar;
            rects.panel = Rect::new(r.x, y, r.width, (r.bottom() - places - y).max(1.));
        }
        let y = rects.view.bottom() + s.s2;
        let x = if self.wide { rects.view.x } else { r.x + s.s4 };
        rects.play = Rect::new(x, y, play, play);
        let x = rects.play.right() + s.s3;
        rects.clock = Rect::new(x, y, rects.view.right() - x, play);
        self.rects = rects;
    }
}
fn words(
    c: &mut Canvas<'_>,
    r: Rect,
    text: &str,
    (size, weight): (f32, FontWeight),
    ink: Color,
    side: f32,
) {
    let wide = font::measure_text(text, size, weight).width;
    let y = r.y + (r.height - font::line_height(size)) * 0.5;
    c.draw_text(
        text,
        Point::new(r.x + (r.width - wide) * side, y),
        size,
        weight,
        ink,
    );
}
fn clock(seconds: f64) -> String {
    format!("{}:{:04.1}", (seconds / 60.) as u32, seconds % 60.)
}
impl Widget for Studio {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        c.constrain(Size::new(c.max_width, c.max_height))
    }
    fn fills_width(&self) -> bool {
        true
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.arrange(r, ctx);
        self.develop();
        let all = self.router.paint_ctx(self.id, self.focus(), ctx);
        let said = match self.clip("Film") {
            Some(clip) => format!("{}, {}", clip.name(), clock(self.position())),
            None => clock(self.position()),
        };
        let mut nodes = vec![
            LayoutNode::new(
                self.image,
                "Preview",
                WidgetRole::Container,
                self.rects.view,
            )
            .with_semantics(
                Semantics::new(AccessRole::Image)
                    .named("Preview")
                    .described(said),
            ),
        ];
        for item in self.items() {
            let at = item.rect;
            nodes.push(item.widget.layout(at, &all));
        }
        LayoutNode::new(self.id, "Film studio", WidgetRole::Container, r).with_children(nodes)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let (t, p) = (ctx.theme, &ctx.theme.palette);
        self.paint_frame(c, ctx);
        let size = t.type_scale.copy;
        let long = self.timeline.with(|t| t.length());
        let now = format!("{} / {}", clock(self.position()), clock(long));
        words(
            c,
            self.rects.clock,
            &now,
            (size, FontWeight::Medium),
            p.text,
            0.,
        );
        let all = self.router.paint_ctx(self.id, self.focus(), ctx);
        self.play.paint(c, &all);
        let open = self.open();
        self.pages[open].paint(c, &all);
        if self.wide {
            let cut = self.rects.cut;
            c.fill_rect(Rect::new(cut.x, cut.y, cut.width, 1.), p.border_subtle);
            self.pages[0].paint(c, &all);
            self.choice.paint(c, &all);
        } else {
            self.tabs.paint(c, &all);
        }
    }
    fn wants_tick(&self) -> bool {
        let open = self.open();
        self.playing
            || self.play.wants_tick()
            || self.tabs.wants_tick()
            || self.choice.wants_tick()
            || self.pages[open].wants_tick()
            || self.wide && self.pages[0].wants_tick()
    }
    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        let i = self.router.focused()?.checked_sub(PAGE)?;
        let page = self.pages.get(i)?;
        page.ime_cursor_rect(&self.router.child_ctx(self.id, &(PAGE + i), page.id(), ctx))
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        // Space plays, wherever the keyboard is not writing or pressing something.
        let own = ctx.is_focused(self.id) && self.router.focused().is_none();
        if let (
            Event::KeyDown {
                key: Key::Character(' '),
                ..
            },
            true,
        ) = (e, own)
        {
            self.set_playing(!self.playing);
            return EventResponse {
                request_tick: true,
                ..EventResponse::HANDLED_REPAINT
            };
        }
        let mut router = std::mem::replace(&mut self.router, Router::new());
        let id = self.id;
        let mut items = self.items();
        entered(&mut router, id, &mut items, e, ctx);
        let response = router.route(id, &mut items, e, ctx);
        self.router = router;
        response.merge(self.run(e))
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        let child = self.router.paint_ctx(self.id, self.focus(), ctx);
        let (mut found, mut response) = (None, EventResponse::IGNORED);
        for item in self.items() {
            let key = item.key;
            let r = item
                .widget
                .handle_accessibility_action(target, action, &child);
            if r.handled || r.request_focus {
                (found, response) = (Some(key), r);
                break;
            }
        }
        if response.request_focus {
            self.router.set_focused(found);
        }
        response.merge(self.run(&Event::Tick { dt_ms: 0. }))
    }
}
