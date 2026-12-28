//! A watering plan and a parking reminder.
use super::*;

/// A scheduled run of one irrigation zone.
#[derive(Clone, Debug)]
pub struct WateringZone {
    /// Name of the zone.
    pub zone: String,
    /// Local start time as written by the app.
    pub start: String,
    /// Scheduled minutes.
    pub minutes: u32,
    /// Minutes already watered.
    pub elapsed: u32,
    /// Whether the valve is currently open.
    pub running: bool,
    /// Soil moisture in percent.
    pub wetness: u8,
    /// Bed vertices in normalized plan coordinates, top left to bottom right.
    pub outline: Vec<Point>,
    /// Label anchor inside the bed in the same coordinates.
    pub label: Point,
}
impl WateringZone {
    fn bed(&self, f: &mut Field<'_, '_>, ink: Tones<'_>, phase: f32) {
        let greens = [tone(ink, 2, 0.4), tone(ink, 5, 0.63), tone(ink, 5, 0.8)];
        let water = tone(ink, 0, 0.72);
        let soil = tone(ink, 1, 0.46);
        let rim = tone(ink, 1, 0.72);
        f.light((0., 53.), [70., 45.], greens[1], 0.2);
        f.poly(
            &[
                (-69., 62.),
                (-7., 41.),
                (69., 58.),
                (69., 68.),
                (6., 91.),
                (-69., 72.),
            ],
            soil,
        );
        f.poly(&[(-69., 62.), (6., 81.), (6., 91.), (-69., 72.)], rim);
        f.poly(&[(-69., 62.), (-7., 41.), (69., 58.), (6., 81.)], rim);
        f.poly(&[(-62., 62.), (-7., 44.), (62., 58.), (6., 78.)], soil);
        // Two staggered plantings. Individual leaf silhouettes survive at icon size.
        for j in 0..2 {
            for i in 0..5 {
                let x = -44. + i as f32 * 11. + j as f32 * 34.;
                let y = 66. - i as f32 * 3.6 + j as f32 * 8.;
                f.dot(x, y, 4., greens[0]);
                for k in 0..3 {
                    f.stamp(
                        "M0 0 Q-10 -6 0 -20 Q10 -6 0 0",
                        (x, y),
                        [(k as f32 - 1.) * 0.87, if k == 1 { 1. } else { 0.8 }],
                        greens[(k + i + j) % 3],
                    );
                }
            }
        }
        f.line((0., 56.), (0., 28.), 4., ink.steel(0.3));
        f.rect([-6., 25., 12., 5.], 2., greens[0]);
        if self.running {
            for side in [-1., 1.] {
                for i in 0..3 {
                    let end = side * (30. + i as f32 * 13.);
                    for k in 0..14 {
                        let u = (k as f32 + phase) / 14.;
                        f.dot(
                            end * u,
                            25. - (40. + i as f32 * 20.) * u * (1. - u) + 16. * u * u,
                            1.3 - u * 0.6,
                            water,
                        );
                    }
                }
            }
        }
    }
    fn contains(&self, plan: Rect, p: Point) -> bool {
        // Ray crossing handles concave beds. Walkways between beds select nothing.
        let points = self.outline.iter().map(|&v| relative(plan, v));
        let mut inside = false;
        for (a, b) in points.clone().zip(points.cycle().skip(1)) {
            if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (b.x - a.x) * (p.y - a.y) / (b.y - a.y) {
                inside = !inside;
            }
        }
        inside
    }
}
face!(
    IrrigationPlan,
    WateringZone,
    Browse,
    "Inspect a garden plan, moisture and watering order without operating valves."
);
impl IrrigationPlan {
    fn shown(&self) -> usize {
        if self.small() {
            self.readings
                .iter()
                .position(|v| v.running)
                .unwrap_or(self.index)
        } else {
            self.index
        }
    }
    fn headline(&self) -> String {
        let v = &self.readings[self.shown()];
        if v.running {
            format!("{} min left", v.minutes.saturating_sub(v.elapsed))
        } else if v.elapsed >= v.minutes {
            "Done".into()
        } else {
            format!("{} min", v.minutes)
        }
    }
}
impl Face for IrrigationPlan {
    fn summary(&self) -> String {
        let v = &self.readings[self.shown()];
        let mut words = format!("{} · {} · {}% moisture", v.zone, self.headline(), v.wetness);
        for z in &self.readings {
            words.push_str(&format!(
                ", {} {} for {} min{}",
                z.zone,
                z.start,
                z.minutes,
                if z.running { ", running" } else { "" }
            ));
        }
        words
    }
    fn refresh(&mut self) {
        self.state.drag = None;
    }
    fn moving(&self) -> bool {
        if self.large() {
            self.readings.iter().any(|z| z.running)
        } else {
            self.readings[self.shown()].running
        }
    }
    fn interval(&self) -> Option<f32> {
        Some(50.)
    }
    fn advance(&mut self, dt: f32) -> bool {
        self.state.phase = (self.state.phase + dt / (self.duration * 7.)).fract();
        true
    }
    fn arrange(&mut self, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        self.picture = room(&self.card, t);
        if self.small() {
            return;
        }
        let r = self.picture;
        let h = line(t) * 2.5;
        self.state.track = if self.large() {
            Rect::new(
                r.x,
                r.y + h,
                r.width,
                (r.height - h - line(t) - t.spacing.s3).clamp(0., r.width * 0.79),
            )
        } else {
            r
        };
        let summary = self.summary();
        self.state.bind(
            &mut self.controls,
            "Watering zone",
            self.state.track,
            (self.index, self.readings.len()),
            summary,
            t,
        );
    }
    fn act(&mut self, a: Act) {
        let plan = self.state.track;
        let zones = &self.readings;
        let large = self.large();
        if let Some(i) = self.state.choice(a, plan, self.index, zones.len(), |p| {
            if large {
                zones.iter().position(|z| z.contains(plan, p))
            } else {
                Some(((p.x - plan.x) / plan.width * zones.len() as f32) as usize)
            }
        }) {
            self.index = i;
            self.change = Some(i);
        }
    }
    fn paint_face(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let s = t.spacing;
        let l = line(t);
        let r = self.picture;
        let v = &self.readings[self.shown()];
        let ink = Tones::new(t, &self.card);
        let water = ink.state.tint(crate::glance_color(t, 0), t);
        if self.small() {
            let h = r.height * (v.elapsed as f32 / v.minutes.max(1) as f32).min(1.);
            let wave = bottom(r, h);
            if h > 0. {
                let mut points = vec![
                    Point::new(r.x, r.bottom()),
                    Point::new(r.right(), r.bottom()),
                ];
                for i in (0..=40).rev() {
                    let k = i as f32 / 40.;
                    let y = (wave.y + s.s1 * (TAU * (k + self.state.phase)).sin())
                        .clamp(r.y, r.bottom());
                    points.push(Point::new(r.x + r.width * k, y));
                }
                c.fill_polygon(&points, p.surface.mix(water, 0.19));
            }
            note(c, top(r, l * 1.5), &v.zone, t, 0.5);
            strong(c, r, &self.headline(), t, 0.5);
            note(
                c,
                bottom(r, l * 1.5),
                &format!("{}% wet", v.wetness),
                t,
                0.5,
            );
        } else if self.large() {
            let plan = self.state.track;
            let head = top(r, l * 2.);
            strong(c, left(head, r.width * 0.52), &v.zone, t, 0.);
            value(c, right(head, r.width * 0.47), &self.headline(), t, 1.);
            let green = tone(ink, 5, 0.72);
            for (i, z) in self.readings.iter().enumerate() {
                let poly: Vec<_> = z.outline.iter().map(|&v| relative(plan, v)).collect();
                if poly.len() < 3 {
                    continue;
                }
                let depth = f32::from(z.wetness.min(100)) / 100.;
                let mut fill = green.mix(tone(ink, 2, 0.31), depth);
                let pen = ink_on(fill, t);
                // A mid-green bed can sit too close to both neutral inks.
                // Move just that fill towards the opposite neutral.
                if pen.contrast_ratio(fill) < 4.5 {
                    let toward = ink_on(pen, t);
                    for _ in 0..10 {
                        fill = fill.mix(toward, 0.025);
                        if pen.contrast_ratio(fill) >= 4.5 {
                            break;
                        }
                    }
                }
                c.fill_polygon(&poly, fill);
                // Short furrows stop at the bed edge and clear the planting label.
                let o = relative(plan, z.label);
                let mut y = plan.y + s.s2;
                while y < plan.bottom() {
                    let mut x = plan.x + s.s2;
                    while x < plan.right() {
                        if (o.y - y).abs() > l + s.s2 || (o.x - x).abs() > plan.width * 0.21 {
                            let a = Point::new(x - s.s0_5, y + s.s0_5);
                            let b = Point::new(x + s.s0_5, y - s.s0_5);
                            if z.contains(plan, a) && z.contains(plan, b) {
                                c.draw_line(
                                    a,
                                    b,
                                    t.input_border_width(),
                                    ink.night().with_alpha(0.18),
                                );
                            }
                        }
                        x += s.s4;
                    }
                    y += s.s4;
                }
                if i == self.index {
                    for (a, b) in poly.iter().zip(poly.iter().cycle().skip(1)) {
                        c.draw_line(*a, *b, t.focus_width, p.text);
                    }
                }
                let w = 2.
                    * (o.x - plan.x)
                        .min(plan.right() - o.x)
                        .min(plan.width * 0.21);
                let lab = Rect::new(o.x - w * 0.5, o.y - l, w, 2. * l);
                text(
                    c,
                    t,
                    top(lab, l),
                    &format!("{} {}", i + 1, z.zone),
                    (t.type_scale.label, FontWeight::SemiBold),
                    pen,
                    0.5,
                );
                text(
                    c,
                    t,
                    bottom(lab, l),
                    &z.start,
                    (t.type_scale.label, FontWeight::Medium),
                    pen,
                    0.5,
                );
                if z.running {
                    let center = Point::new(o.x, o.y - l - s.s3);
                    c.fill_circle(center, s.s1, pen);
                    band(
                        c,
                        center,
                        s.s1 + self.state.phase * s.s2,
                        t.input_border_width(),
                        [0., 1.],
                        pen.with_alpha(1. - self.state.phase),
                    );
                }
            }
            note(
                c,
                bottom(r, l),
                &format!("{}% moisture · {} min", v.wetness, v.minutes),
                t,
                0.,
            );
        } else {
            let head = top(r, r.height * 0.62);
            v.bed(
                &mut field(c, left(head, r.width * 0.41)),
                ink,
                self.state.phase,
            );
            let info = right(head, r.width * 0.55);
            strong(c, top(info, head.height * 0.58), &v.zone, t, 0.);
            value(c, bottom(info, head.height * 0.42), &self.headline(), t, 0.);
            let strip = bottom(r, r.height - head.height);
            let n = self.readings.len();
            for (i, z) in self.readings.iter().enumerate() {
                let cell = column(strip, i, n, s.s1);
                let track = top(cell, s.s1);
                c.fill_rounded_rect(
                    track,
                    CornerRadii::all(s.s0_5),
                    if i == self.index { water } else { p.muted },
                );
                if i == self.index {
                    let fraction = (z.elapsed as f32 / z.minutes.max(1) as f32).min(1.);
                    c.fill_circle(
                        Point::new(track.x + fraction * track.width, track.center().y),
                        s.s1,
                        p.text,
                    );
                }
                if cell.width >= l * 2. {
                    note(c, bottom(cell, l), &z.start, t, 0.5);
                    if cell.height >= l * 2. + s.s1 {
                        text(
                            c,
                            t,
                            top(bottom(cell, l * 2.), l),
                            &z.zone,
                            (t.type_scale.label, FontWeight::SemiBold),
                            p.text,
                            0.5,
                        );
                    }
                }
            }
        }
    }
}

/// A garage level. All positions are fractions of its width and height.
#[derive(Clone, Debug)]
pub struct ParkingPlan {
    /// Individual space outlines.
    pub bays: Vec<Rect>,
    /// Stairwell position.
    pub stairs: Point,
    /// Walking path from the person's position to the centre of the parked bay.
    pub route: Vec<Point>,
}
/// A parked vehicle and its position relative to the person.
#[derive(Clone, Debug)]
pub struct ParkingSpot {
    /// Bay or level.
    pub bay: String,
    /// Local expiry time.
    pub until: String,
    /// Remaining paid time.
    pub minutes_left: u32,
    /// Distance back to the vehicle.
    pub metres: u32,
    /// Direction to the car in degrees clockwise from north.
    pub bearing: u16,
    /// Wayfinding cue, such as the entrance.
    pub landmark: String,
    /// Total paid minutes.
    pub duration: u32,
    /// Formatted price so far.
    pub price: Option<String>,
    /// North-up route on this level, if known.
    pub plan: Option<ParkingPlan>,
}
#[derive(Default)]
struct Requests {
    find: bool,
    extend: bool,
}
face!(
    ParkingSession,
    ParkingSpot,
    Requests,
    "Watch a parking meter or find a parked vehicle on its level."
);
impl ParkingSession {
    /// Consume an extension request. The host confirms price and changes the paid time.
    pub fn take_extend(&mut self) -> bool {
        std::mem::take(&mut self.state.extend)
    }
    /// Consume a request for walking directions.
    pub fn take_find(&mut self) -> bool {
        std::mem::take(&mut self.state.find)
    }
}
impl Face for ParkingSession {
    fn summary(&self) -> String {
        let v = &self.readings[self.index];
        format!(
            "{} min left, Until {}{}, {} · {} m, {}° · {}",
            v.minutes_left,
            v.until,
            v.price
                .as_ref()
                .map(|s| format!(", {s}"))
                .unwrap_or_default(),
            v.bay,
            v.metres,
            v.bearing % 360,
            v.landmark
        )
    }
    fn arrange(&mut self, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        self.picture = room(&self.card, t);
        let r = self.picture;
        let b = bottom(r, t.control_heights.touch);
        if self.small() {
            self.controls.add(0, r, "Find car", Deed::Press, true);
        } else if self.large() {
            self.controls
                .add(0, right(b, b.width * 0.44), "Find car", Deed::Press, true);
        } else {
            self.controls
                .add(1, right(b, b.width * 0.43), "Extend", Deed::Press, true);
        }
    }
    fn act(&mut self, a: Act) {
        match a {
            Act::Press(0) => self.state.find = true,
            Act::Press(1) => self.state.extend = true,
            _ => {}
        }
    }
    fn paint_face(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let s = t.spacing;
        let p = &t.palette;
        let ink = Tones::new(t, &self.card);
        let r = self.picture;
        let l = line(t);
        let v = &self.readings[self.index];
        let time = format!("{} min", v.minutes_left);
        let fill = ink.state.tint(crate::glance_color(t, 1), t);
        let part = (v.minutes_left as f32 / v.duration.max(1) as f32).min(1.);
        if self.small() {
            let o = r.center();
            let radius = r.width.min(r.height) * 0.46;
            band(c, o, radius, s.s1_5, [0., 1.], p.border);
            if part > 0. {
                band(c, o, radius, s.s1_5, [0., part], fill);
            }
            let area = Rect::new(
                o.x - radius * 0.75,
                o.y - radius * 0.76,
                radius * 1.5,
                radius * 1.46,
            );
            let f = &mut field(c, top(area, area.height * 0.5));
            let paint = tone(ink, 1, 0.75);
            let shade = tone(ink, 1, 0.52);
            let glass = tone(ink, 0, 0.31);
            let shine = ink.white();
            f.rect([-48., 29., 104., 49.], 14., ink.night().with_alpha(0.32));
            f.rect([-48., 25., 104., 49.], 14., shade);
            f.rect([-47., 25., 102., 45.], 13., paint);
            f.rect([-38., 29., 70., 38.], 9., glass);
            f.poly(&[(-23., 27.), (13., 27.), (15., 69.), (-23., 69.)], paint);
            f.rect([-23., 33., 37., 29.], 6., shade);
            f.rect([-21., 34., 33., 26.], 5., paint);
            for y in [32., 63.] {
                f.line((38., y), (49., y), 4., shine);
                f.line((-44., y), (-40., y), 4., tone(ink, 7, 0.59));
            }
            for y in [23., 72.] {
                f.rect([17., y - 3., 7., 6.], 2., shade);
            }
            strong(c, bottom(area, area.height * 0.53), &time, t, 0.5);
            return;
        }
        if !self.large() {
            let b = self.controls.rect(1);
            let header = top(r, r.height - b.height - s.s2);
            strong(c, left(header, r.width * 0.54), &time, t, 0.);
            let facts = right(header, r.width * 0.44);
            note(
                c,
                top(facts, header.height * 0.5),
                &format!("Until {}", v.until),
                t,
                1.,
            );
            if let Some(price) = &v.price {
                value(c, bottom(facts, header.height * 0.5), price, t, 1.);
            }
            let track = Rect::new(r.x, header.bottom() - s.s1, r.width, s.s1);
            c.fill_rounded_rect(track, CornerRadii::all(s.s0_5), p.border);
            c.fill_rounded_rect(
                left(track, track.width * part),
                CornerRadii::all(s.s0_5),
                fill,
            );
            value(c, left(bottom(r, b.height), r.width * 0.54), &v.bay, t, 0.);
            button(c, b, "Extend", t);
            return;
        }
        let b = self.controls.rect(0);
        let head = top(r, l * 2.4);
        strong(c, left(head, r.width * 0.39), &v.bay, t, 0.);
        strong(
            c,
            right(head, r.width * 0.60),
            &format!("{} m · {}°", v.metres, v.bearing % 360),
            t,
            1.,
        );
        let map = Rect::new(
            r.x,
            head.bottom() + s.s2,
            r.width,
            (b.y - head.bottom() - l - s.s4).max(0.),
        );
        c.fill_rounded_rect(map, CornerRadii::all(t.radii.md), p.surface_sunken);
        let blue = ink.state.tint(crate::glance_color(t, 0), t);
        let mut origin = map.center();
        if let Some(plan) = &v.plan {
            c.push_clip(map);
            for bay in &plan.bays {
                let a = relative(map, Point::new(bay.x, bay.y));
                let z = relative(map, Point::new(bay.right(), bay.bottom()));
                let rect = Rect::new(a.x, a.y, z.x - a.x, z.y - a.y);
                c.stroke_rounded_rect(
                    rect,
                    CornerRadii::all(t.radii.xs),
                    t.input_border_width(),
                    p.border,
                );
            }
            let stairs = relative(map, plan.stairs);
            let mut step = Point::new(stairs.x - s.s3, stairs.y + s.s2);
            for _ in 0..4 {
                let rise = Point::new(step.x, step.y - s.s1);
                let tread = Point::new(rise.x + s.s1_5, rise.y);
                c.draw_line(step, rise, s.s0_5, p.text);
                c.draw_line(rise, tread, s.s0_5, p.text);
                step = tread;
            }
            if let Some(first) = plan.route.first() {
                origin = relative(map, *first);
            }
            for pair in plan.route.windows(2) {
                c.draw_line(relative(map, pair[0]), relative(map, pair[1]), s.s1_5, blue);
            }
            if let Some(end) = plan.route.last() {
                let o = relative(map, *end);
                let tag = Rect::new(o.x - s.s6, o.y - s.s3, 2. * s.s6, 2. * s.s3);
                c.fill_rounded_rect(tag, CornerRadii::all(t.radii.sm), fill);
                text(
                    c,
                    t,
                    tag,
                    &v.bay,
                    (t.type_scale.label, FontWeight::SemiBold),
                    ink_on(fill, t),
                    0.5,
                );
            }
            c.pop_clip();
        }
        let a = f32::from(v.bearing % 360) * TAU / 360.;
        let at =
            |d: f32, angle: f32| Point::new(origin.x + angle.sin() * d, origin.y - angle.cos() * d);
        c.fill_circle(origin, s.s5, p.surface);
        c.fill_polygon(
            &[at(s.s4, a), at(s.s3, a + 2.4), origin, at(s.s3, a - 2.4)],
            blue,
        );
        note(
            c,
            Rect::new(r.x, map.bottom(), r.width, l + s.s2),
            &v.landmark,
            t,
            0.,
        );
        value(c, left(bottom(r, b.height), r.width * 0.52), &time, t, 0.);
        button(c, b, "Find car", t);
    }
}
