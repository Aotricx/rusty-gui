//! One local itinerary. The same choices survive changing pages and window size.
use super::{Arc, ImageData};
use rusty_gui::{
    AccessAction, font, locale,
    media::{PlayerStage, PlayerStatus},
    prelude::*,
};
use std::time::Duration;

const RISE: u16 = 351;
const SET: u16 = 1162;
const HIGH: u16 = 815;
const GUIDE: [(&str, &str, &str); 3] = [
    (
        "Leaving Fern Bay",
        "Watch for the blue roofs",
        "just beyond the station.",
    ),
    (
        "The salt marsh",
        "On the left, pale ribbons of water",
        "thread through the reeds.",
    ),
    (
        "The last bend",
        "Look right for the white sails",
        "at the mouth of Gull Sound.",
    ),
];
const CHAPTER: u64 = 8;
const LENGTH: Duration = Duration::from_secs(CHAPTER * GUIDE.len() as u64);

pub(super) fn make() -> Box<dyn Widget> {
    let Some((photo, covers)) = super::collection() else {
        return Box::new(Text::new("Trip photos unavailable"));
    };
    let mut weather = WeatherPanel::new((8..=19).map(|hour| {
        let sky = match hour {
            8 | 9 => Sky::Rain,
            10 | 11 | 15 => Sky::PartlyCloudy,
            _ => Sky::Clear,
        };
        let temp = [12, 13, 15, 17, 18, 19, 20, 20, 19, 18, 16, 14][usize::from(hour - 8)];
        Forecast::new("Gull Sound", hour, temp, sky).with_daylight(RISE, SET)
    }));
    weather.select(9);
    let peaks = (0..144)
        .map(|i| 0.1 + (i as f32 * 0.21).sin().abs() * (i * 41 % 97) as f32 / 110.)
        .collect();
    let chapters = GUIDE.iter().enumerate().map(|(i, (title, _, _))| {
        let chapter = Chapter::new(Duration::from_secs(i as u64 * CHAPTER), *title);
        if let Some(picture) = covers.get([4, 5, 0][i]) {
            chapter.with_cover(picture.clone())
        } else {
            chapter
        }
    });
    let player = SoundTrack::new(peaks, LENGTH).with_chapters("Window guide", chapters);
    Box::new(Trip {
        id: WidgetId::next(),
        tabs: Tabs::new(
            ["Plan", "Shore", "Train", "Photo"]
                .map(|s| TabItem::new(s, s))
                .into(),
        )
        .with_variant(TabsVariant::Pill)
        .with_label("Trip views"),
        weather,
        daylight: DaylightPanel::new([SunDay::new("Saturday, 14 June", RISE, SET, None)]),
        tide: TideChart::new([water(17)]),
        seats: super::coach(),
        player,
        photo,
        covers,
        status: PlayerStatus {
            stage: PlayerStage::Paused,
            length: Some(LENGTH),
            silent: true,
            ..PlayerStatus::default()
        },
        router: Router::new(),
        parts: Parts::default(),
    })
}

fn water(hour: u8) -> TideLeg {
    if u16::from(hour) * 60 < HIGH {
        TideLeg::new("Gull Sound", 430, 42, HIGH, 326)
    } else {
        TideLeg::new("Gull Sound", HIGH, 326, 1179, 62)
    }
}

struct Trip {
    id: WidgetId,
    tabs: Tabs,
    weather: WeatherPanel,
    daylight: DaylightPanel,
    tide: TideChart,
    seats: SeatPicker,
    player: EpisodePlayer,
    status: PlayerStatus,
    photo: PhotoPicker,
    covers: Vec<Arc<ImageData>>,
    router: Router<WidgetId>,
    parts: Parts,
}

#[derive(Default)]
struct Parts {
    title: Rect,
    tabs: Rect,
    first: Rect,
    second: Rect,
    note: Rect,
}
impl Parts {
    fn height(&self) -> f32 {
        self.first
            .bottom()
            .max(self.second.bottom())
            .max(self.note.bottom())
            - self.title.y
    }
}
impl Trip {
    fn view(&self) -> &str {
        self.tabs.selected().unwrap_or("Plan")
    }
    fn hour(&self) -> u8 {
        self.weather.current().map_or(17, Forecast::hour)
    }
    fn seats_line(&self) -> String {
        let places = self.seats.selected();
        if places.is_empty() {
            return "2 travellers   ·   Return".into();
        }
        let fare: usize = places
            .iter()
            .map(|name| if name.starts_with('6') { 24 } else { 18 })
            .sum();
        format!("Coach 4   ·   {}   ·   ${fare}", places.join(", "))
    }
    fn stops(&self) -> [(u16, &'static str, String); 4] {
        [
            (
                8 * 60,
                "Train from Fern Bay",
                "Platform 3   ·   Coach 4".into(),
            ),
            (10 * 60, "Old harbour", "Walk the west pier".into()),
            (14 * 60, "Cliff path", "Walk to the beacon".into()),
            (
                17 * 60,
                "Sunset quay",
                format!("Train back at {}", locale::current().minutes(1170)),
            ),
        ]
    }
    fn note(&self) -> [String; 2] {
        match self.view() {
            "Shore" => [
                format!(
                    "Shore at {}",
                    locale::current().minutes(u16::from(self.hour()) * 60)
                ),
                {
                    let left = SET.saturating_sub(u16::from(self.hour()) * 60);
                    format!("{}h {:02}m until sunset", left / 60, left % 60)
                },
            ],
            "Train" => {
                let i = (self.status.at.as_secs() / CHAPTER) as usize;
                let (_, a, b) = GUIDE[i.min(GUIDE.len() - 1)];
                [a.into(), b.into()]
            }
            "Photo" => [
                "Gull Sound".into(),
                format!(
                    "{} cover   ·   14 June",
                    self.photo.current().unwrap_or_default()
                ),
            ],
            _ => ["Saturday, 14 June".into(), self.seats_line()],
        }
    }
    fn geometry(&self, r: Rect, ctx: &UiContext<'_>) -> Parts {
        let t = ctx.theme;
        let (s, a) = (t.spacing, t.type_scale);
        let gap = s.s5;
        let wide = r.width >= s.s8 * 21.;
        let w = if wide { (r.width - gap) * 0.5 } else { r.width };
        let title = Rect::new(r.x, r.y, w, a.label + a.display + a.copy + s.s5);
        let size = |widget: &dyn Widget, width| {
            widget
                .measure(Constraints::loose(Size::new(width, f32::INFINITY)), ctx)
                .height
        };
        let x = if wide { r.right() - w } else { r.x };
        let tabs_h = size(&self.tabs, w);
        let tabs = Rect::new(
            x,
            if wide {
                title.center().y - tabs_h * 0.5
            } else {
                title.bottom() + s.s3
            },
            w,
            tabs_h,
        );
        let y = tabs.bottom().max(title.bottom()) + gap;
        let (first, second): (&dyn Widget, Option<&dyn Widget>) = match self.view() {
            "Train" => (&self.seats, Some(&self.player)),
            "Shore" => (&self.daylight, Some(&self.tide)),
            "Photo" => (&self.photo, None),
            _ => (&self.weather, None),
        };
        let first = Rect::new(r.x, y, w, size(first, w));
        let next = if wide { y } else { first.bottom() + gap };
        let mut second = Rect::new(x, next, w, second.map_or(0., |v| size(v, w)));
        let line = a.copy_lg + s.s1;
        let note = match self.view() {
            "Train" => Rect::new(x, second.bottom() + s.s3, w, line * 2.),
            "Shore" => Rect::new(
                r.x,
                first.bottom().max(second.bottom()) + gap,
                r.width,
                line * 2. + s.s1,
            ),
            "Photo" => {
                second.height = (w - s.s6) * 250. / 480. + s.s6;
                Rect::new(x, second.bottom() + s.s2, w, line * 2. + s.s1)
            }
            _ => {
                second.height = (line * 2. + s.s5) * 4.;
                // Beside the forecast the first stop starts level with its sky.
                if wide {
                    second.y += s.s2;
                }
                Rect::ZERO
            }
        };
        Parts {
            title,
            tabs,
            first,
            second,
            note,
        }
    }
    fn summary(&self) -> String {
        format!(
            "Gull Sound, 14 June, {}, {} cover",
            self.seats_line(),
            self.photo.current().unwrap_or_default()
        )
    }
    fn entries(&mut self) -> Vec<RouteItem<'_, WidgetId>> {
        let p = &self.parts;
        let mut items = Vec::with_capacity(3);
        match self.tabs.selected() {
            Some("Train") => {
                items.push(RouteItem::leaf(self.seats.id(), p.first, &mut self.seats));
                items.push(RouteItem::nested(
                    self.player.id(),
                    p.second,
                    &mut self.player,
                ));
            }
            Some("Shore") => {}
            Some("Photo") => {
                items.push(RouteItem::nested(self.photo.id(), p.first, &mut self.photo))
            }
            _ => items.push(RouteItem::leaf(
                self.weather.id(),
                p.first,
                &mut self.weather,
            )),
        }
        items.insert(0, RouteItem::leaf(self.tabs.id(), p.tabs, &mut self.tabs));
        items
    }
    fn child<'a>(&self, ctx: &UiContext<'a>) -> UiContext<'a> {
        self.router
            .paint_ctx(self.id, self.router.focused().copied(), ctx)
    }
    fn follow(&mut self, mut response: EventResponse, dt: f32) -> EventResponse {
        if self.weather.take_changed().is_some() {
            self.tide.set_pages([water(self.hour())]);
            response.needs_repaint = true;
        }
        if self.tabs.take_changed() && self.view() != "Train" {
            self.status.stage = PlayerStage::Paused;
        }
        while let Some(event) = self.player.take_event() {
            match event {
                SoundTrackEvent::Play => self.status.stage = PlayerStage::Playing,
                SoundTrackEvent::Pause => self.status.stage = PlayerStage::Paused,
                SoundTrackEvent::Seek(at) => self.status.at = at,
            }
        }
        if self.status.stage == PlayerStage::Playing && dt > 0. {
            self.status.at += Duration::from_secs_f32(dt / 1000.);
            if self.status.at >= LENGTH {
                self.status.at = LENGTH;
                self.status.stage = PlayerStage::Ended;
            }
        }
        response.needs_repaint |= self.player.follow(&self.status);
        response.request_tick |= self.wants_tick();
        response
    }
}

fn text(
    t: &Theme,
    c: &mut Canvas<'_>,
    r: Rect,
    label: &str,
    size: f32,
    weight: FontWeight,
    ink: Color,
) {
    let fit = (r.width / font::measure_text(label, size, weight).width.max(1.)).min(1.);
    let size = (size * fit).max(t.type_scale.label);
    c.draw_text(
        label,
        Point::new(r.x, r.center().y - font::line_height(size) * 0.5),
        size,
        weight,
        ink,
    );
}
impl Trip {
    fn cover(&self, c: &mut Canvas<'_>, r: Rect, corners: CornerRadii) {
        if let Some(image) = self.photo.selected_index().and_then(|i| self.covers.get(i)) {
            let width = r.width.max(r.height * 480. / 250.);
            let height = width * 250. / 480.;
            let mapping = Rect::new(
                r.center().x - width * 0.5,
                r.center().y - height * 0.5,
                width,
                height,
            );
            c.draw_shared_image(image, mapping, r, corners, 1.);
        }
    }
    fn heading(&self, c: &mut Canvas<'_>, t: &Theme) {
        let (s, a, p) = (t.spacing, t.type_scale, t.palette);
        let r = self.parts.title;
        let width = (r.height * 1.4).min(r.width * 0.29);
        let cover = Rect::new(r.x, r.y, width, r.height);
        self.cover(c, cover, CornerRadii::all(t.radii.lg));
        let x = cover.right() + s.s3;
        let row = |y, h| Rect::new(x, y, r.right() - x, h);
        text(
            t,
            c,
            row(r.y, a.label + s.s1),
            "A day trip   /   Sat, 14 June",
            a.label,
            FontWeight::Medium,
            p.muted,
        );
        text(
            t,
            c,
            row(r.y + a.label + s.s1, a.display + s.s2),
            "Gull Sound",
            a.display,
            FontWeight::Bold,
            p.text,
        );
        text(
            t,
            c,
            row(r.bottom() - a.copy - s.s1, a.copy + s.s1),
            &self.seats_line(),
            a.copy,
            FontWeight::Regular,
            p.muted,
        );
    }
    fn itinerary(&self, c: &mut Canvas<'_>, t: &Theme) {
        let (s, a, p) = (t.spacing, t.type_scale, t.palette);
        let r = self.parts.second;
        let step = r.height * 0.25;
        let inset = if r.width > s.s8 * 12. { s.s6 } else { 0. };
        let x = r.x + inset;
        let at = self.hour() as u16 * 60;
        let stops = self.stops();
        let current = stops
            .partition_point(|(start, _, _)| *start <= at)
            .saturating_sub(1);
        let time_width = stops
            .iter()
            .map(|(start, _, _)| {
                font::measure_text(
                    &locale::current().minutes(*start),
                    a.copy,
                    FontWeight::Medium,
                )
                .width
            })
            .fold(0., f32::max);
        let rail = x + time_width + s.s4;
        let point = |i: usize| Point::new(rail, r.y + step * (i as f32 + 0.5));
        c.draw_line(point(0), point(3), t.focus_width, p.border);
        for (i, (start, name, note)) in stops.into_iter().enumerate() {
            let center = point(i);
            let active = i == current;
            let ink = if active { p.accent_ink } else { p.muted };
            let mark = if active { s.s2 } else { s.s1 };
            c.fill_circle(center, mark + s.s1, p.bg);
            c.fill_circle(center, mark, ink);
            if !active {
                c.fill_circle(center, mark - t.border_width(), p.bg);
            }
            let h = a.copy_lg + s.s1;
            let when = Rect::new(x, center.y - h * 0.5, time_width, h);
            text(
                t,
                c,
                when,
                &locale::current().minutes(start),
                a.copy,
                FontWeight::Medium,
                ink,
            );
            let left = rail + s.s5;
            let row = |y| Rect::new(left, y, r.right() - left, h);
            text(
                t,
                c,
                row(center.y - h),
                name,
                a.copy_lg,
                if active {
                    FontWeight::Bold
                } else {
                    FontWeight::Medium
                },
                p.text,
            );
            text(
                t,
                c,
                row(center.y),
                &note,
                a.copy,
                FontWeight::Regular,
                p.muted,
            );
        }
    }
}
impl Widget for Trip {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn wants_tick(&self) -> bool {
        self.view() == "Train" && self.status.stage == PlayerStage::Playing
    }
    fn measure(&self, l: Constraints, ctx: &UiContext<'_>) -> Size {
        let width = l.max_width.min(ctx.theme.spacing.s8 * 32.);
        let parts = self.geometry(Rect::new(0., 0., width, 0.), ctx);
        l.constrain(Size::new(width, parts.height()))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let width = r.width.min(ctx.theme.spacing.s8 * 32.);
        self.parts = self.geometry(
            Rect::new(r.center().x - width * 0.5, r.y, width, r.height),
            ctx,
        );
        let p = &self.parts;
        if self.status.stage == PlayerStage::Playing
            && rusty_gui::overlay::visible_area()
                .is_some_and(|v| v.intersection(&p.second).is_none())
        {
            self.status.stage = PlayerStage::Paused;
            self.player.follow(&self.status);
        }
        let child = &self.child(ctx);
        let mut nodes = vec![
            LayoutNode::new(
                self.id.derived(0),
                self.summary(),
                WidgetRole::Text,
                p.title,
            ),
            self.tabs.layout(p.tabs, child),
        ];
        match self.tabs.selected() {
            Some("Train") => {
                nodes.push(self.seats.layout(p.first, child));
                nodes.push(self.player.layout(p.second, child));
            }
            Some("Shore") => {
                nodes.push(self.daylight.layout(p.first, child));
                nodes.push(self.tide.layout(p.second, child));
            }
            Some("Photo") => nodes.push(self.photo.layout(p.first, child)),
            _ => {
                nodes.push(self.weather.layout(p.first, child));
                let stops = self.stops().map(|(m, name, note)| {
                    format!("{}, {name}, {note}", locale::current().minutes(m))
                });
                nodes.push(LayoutNode::new(
                    self.id.derived(1),
                    stops.join(". "),
                    WidgetRole::Text,
                    p.second,
                ));
            }
        }
        if !p.note.is_empty() {
            nodes.push(LayoutNode::new(
                self.id.derived(2),
                self.note().join(" "),
                WidgetRole::Text,
                p.note,
            ));
        }
        LayoutNode::new(self.id, "A day trip", WidgetRole::Container, r)
            .with_semantics(Semantics::new(AccessRole::Group).named("A day trip"))
            .with_children(nodes)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let (s, a, p) = (t.spacing, t.type_scale, t.palette);
        let child = &self.child(ctx);
        self.heading(c, t);
        self.tabs.paint(c, child);
        let note = self.parts.note;
        if !note.is_empty() {
            let mut row = note;
            row.height *= 0.5;
            let [first, second] = self.note();
            text(t, c, row, &first, a.copy_lg, FontWeight::SemiBold, p.text);
            row.y += row.height;
            text(t, c, row, &second, a.copy, FontWeight::Regular, p.muted);
        }
        match self.view() {
            "Train" => {
                self.seats.paint(c, child);
                self.player.paint(c, child);
            }
            "Shore" => {
                self.daylight.paint(c, child);
                self.tide.paint(c, child);
            }
            "Photo" => {
                self.photo.paint(c, child);
                let r = self.parts.second;
                let corners = CornerRadii::all(t.radii.xxl);
                c.fill_rounded_rect(r, corners, p.surface);
                c.stroke_rounded_rect(r, corners, t.border_width(), p.border);
                self.cover(c, r.inset(Insets::all(s.s3)), corners.inner(s.s3));
            }
            _ => {
                self.weather.paint(c, child);
                self.itinerary(c, t);
            }
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let id = self.id;
        let mut router = std::mem::take(&mut self.router);
        let mut items = self.entries();
        let response = if matches!(e, Event::FocusGained)
            && ctx.is_focused(id)
            && router.focused().is_none()
        {
            router.traverse(id, &mut items, false, ctx)
        } else {
            router.route(id, &mut items, e, ctx)
        };
        self.router = router;
        let dt = if let Event::Tick { dt_ms } = e {
            *dt_ms
        } else {
            0.
        };
        self.follow(response, dt)
    }
    fn handle_accessibility_action(
        &mut self,
        id: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        let child = self.child(ctx);
        let mut focus = None;
        let mut response = EventResponse::IGNORED;
        for item in self.entries() {
            response = item.widget.handle_accessibility_action(id, action, &child);
            if response.request_focus {
                focus = Some(item.key);
            }
            if response.handled || focus.is_some() {
                break;
            }
        }
        if focus.is_some() {
            self.router.set_focused(focus);
        }
        self.follow(response, 0.)
    }
}
