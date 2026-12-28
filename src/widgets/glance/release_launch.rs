//! A release as a rocket on its pad: every step lets go of one arm, and a lever sends it up.
use super::home_parts::{
    Act, BUTTON, Controls, Deed, PICTURE, Story, Told, Wants, card_access, card_methods, smooth,
    text, tick,
};
use super::live_parts::{
    Beat, Field, Tones, button_room, eases, fault_mark, is_small, live_card, paint_news, steam,
    story_button,
};
use super::time_parts::{chance, fade};
use super::{GlanceCard, GlanceSize, GlanceState};
use crate::widgets::fields::{LEVER_END, LEVER_MS, LeverLook, LeverPlace};
use crate::{
    AccessAction, font,
    platform::{Haptic, haptic},
    prelude::*,
};

const LEVER: usize = 10;
/// So many steps have an arm of their own.
const ARMS: usize = 6;

/// How far a step of a [`ReleaseLaunch`] is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StepState {
    /// It has not begun.
    #[default]
    Waiting,
    /// It works.
    Running,
    /// It is done.
    Done,
    /// It went wrong.
    Failed,
}
/// Where the release of a [`ReleaseLaunch`] is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LaunchStage {
    /// Its steps are worked off, or it waits for somebody who pulls the lever.
    #[default]
    Pad,
    /// It is on its way to the people.
    Rising,
    /// It is live.
    Live,
}

/// The words of a [`ReleaseLaunch`].
#[derive(Clone, Debug)]
pub struct LaunchWords {
    /// When every step is done, on the way, and when it is live.
    pub stages: [String; 3],
    /// When a step went wrong, after its name.
    pub failed: String,
    /// What the lever does.
    pub lever: String,
    /// What to do when it is ready: "Pull the lever to launch".
    pub hint: String,
    /// The button that tries the failed step again.
    pub again: String,
    /// The states of a step for a screen reader: waiting, running, done.
    pub steps: [String; 3],
    /// How many steps are done of how many.
    pub count: fn(usize, usize) -> String,
}
impl Default for LaunchWords {
    fn default() -> Self {
        Self {
            stages: ["Ready", "On its way", "Live"].map(Into::into),
            failed: "failed".into(),
            lever: "Launch".into(),
            hint: "Pull the lever to launch".into(),
            again: "Try again".into(),
            steps: ["waiting", "running", "done"].map(Into::into),
            count: |done, all| format!("{done} of {all}"),
        }
    }
}

/// A build pipeline that ends in a launch.
///
/// Each step holds the rocket with one arm until it is done. When all of them have let go, a
/// person pulls the lever of the large layout to its end and the rocket takes off. Nobody
/// releases by accident: a lever that is let go before springs back.
///
/// ```
/// use rusty_gui::{LaunchStage, ReleaseLaunch, StepState};
/// let mut launch = ReleaseLaunch::new("Website 2.4", ["Build", "Test", "Sign"]);
/// launch.set_step(0, StepState::Done);
/// launch.set_step(1, StepState::Running);
/// assert!(!launch.is_ready());
/// if launch.take_launch() {
///     // Publish it, and say when it has arrived.
///     launch.set_stage(LaunchStage::Live);
/// }
/// ```
#[derive(Debug)]
pub struct ReleaseLaunch {
    id: WidgetId,
    card: GlanceCard,
    controls: Controls,
    beat: Beat,
    /// How far each arm has let go.
    ease: [Animated<f32>; Self::EASES],
    name: String,
    steps: Vec<(String, StepState)>,
    stage: LaunchStage,
    /// How high it is, from 0 on its pad to 1 in orbit.
    height: f32,
    pull: f32,
    /// Between the pointer and the grip that it holds.
    grab: Option<f32>,
    lever: LeverPlace,
    launch: bool,
    again: Option<usize>,
    words: LaunchWords,
    places: Story,
}
impl ReleaseLaunch {
    const EASES: usize = ARMS;
    /// What is released, and the steps before it.
    pub fn new<S: Into<String>>(
        name: impl Into<String>,
        steps: impl IntoIterator<Item = S>,
    ) -> Self {
        Self {
            id: WidgetId::next(),
            card: GlanceCard::new(),
            controls: Controls::default(),
            beat: Beat::default(),
            ease: eases(),
            name: name.into(),
            steps: steps
                .into_iter()
                .map(|s| (s.into(), StepState::Waiting))
                .collect(),
            stage: LaunchStage::default(),
            height: 0.,
            pull: 0.,
            grab: None,
            lever: LeverPlace::default(),
            launch: false,
            again: None,
            words: LaunchWords::default(),
            places: Story::default(),
        }
    }
    /// How far the steps are, from the first one on.
    #[must_use]
    pub fn with_steps(mut self, states: impl IntoIterator<Item = StepState>) -> Self {
        for (step, state) in self.steps.iter_mut().zip(states) {
            step.1 = state;
        }
        self
    }
    /// Where the release is.
    #[must_use]
    pub fn with_stage(mut self, stage: LaunchStage) -> Self {
        self.stage = stage;
        self.height = Self::goal(stage);
        self.pull = f32::from(stage != LaunchStage::Pad);
        self
    }
    /// Your own words.
    #[must_use]
    pub fn with_words(mut self, words: LaunchWords) -> Self {
        self.words = words;
        self
    }
    /// Says how far one step is.
    pub fn set_step(&mut self, step: usize, state: StepState) {
        if let Some(step) = self.steps.get_mut(step) {
            step.1 = state;
        }
    }
    /// Says where the release is. Back on the pad the lever goes back too.
    pub fn set_stage(&mut self, stage: LaunchStage) {
        self.stage = stage;
        if stage == LaunchStage::Pad {
            self.height = 0.;
        }
    }
    /// Where the release is.
    #[must_use]
    pub fn stage(&self) -> LaunchStage {
        self.stage
    }
    /// Whether every step is done and it stands on its pad.
    #[must_use]
    pub fn is_ready(&self) -> bool {
        self.stage == LaunchStage::Pad && self.steps.iter().all(|s| s.1 == StepState::Done)
    }
    /// Whether a person pulled the lever to its end since the last call.
    pub fn take_launch(&mut self) -> bool {
        std::mem::take(&mut self.launch)
    }
    /// The failed step that a person wants to try again.
    pub fn take_again(&mut self) -> Option<usize> {
        self.again.take()
    }
    card_methods!();

    fn goal(stage: LaunchStage) -> f32 {
        match stage {
            LaunchStage::Pad => 0.,
            LaunchStage::Rising => 0.72,
            LaunchStage::Live => 1.,
        }
    }
    fn known(&self) -> bool {
        self.card.state().has_value()
    }
    fn failed(&self) -> Option<usize> {
        let on_pad = self.stage == LaunchStage::Pad;
        self.steps
            .iter()
            .position(|s| on_pad && s.1 == StepState::Failed)
    }
    fn done(&self) -> usize {
        self.steps.iter().filter(|s| s.1 == StepState::Done).count()
    }
    fn up(&self) -> f32 {
        if self.beat.lively {
            self.height
        } else {
            Self::goal(self.stage)
        }
    }
    fn aims(&self) -> [f32; Self::EASES] {
        std::array::from_fn(|i| {
            let done = self.steps.get(i).is_none_or(|s| s.1 == StepState::Done);
            f32::from(done || self.stage != LaunchStage::Pad)
        })
    }
    fn pulls(&self) -> bool {
        self.controls.holding() == Some(LEVER)
    }
    /// Where the lever goes when nobody holds it.
    fn rest(&self) -> f32 {
        f32::from(self.stage != LaunchStage::Pad)
    }
    fn runs(&self) -> Option<f32> {
        if !self.card.state().is_live() {
            return None;
        }
        // A key pulls the lever also for those who want no motion.
        if self.pulls() || (self.grab.is_none() && self.pull != self.rest()) {
            return Some(16.);
        }
        let works = self.steps.iter().any(|s| s.1 == StepState::Running);
        let flies = self.stage == LaunchStage::Rising || self.height != Self::goal(self.stage);
        (self.beat.lively && (works || flies || self.is_ready())).then_some(33.)
    }
    fn pass(&mut self, seconds: f32) {
        self.beat.clock += seconds.min(0.1);
        if self.pulls() {
            self.pull = (self.pull + seconds * 1000. / LEVER_MS).min(1.);
            if self.pull >= LEVER_END {
                self.controls.let_go();
                self.go();
            }
        } else if self.grab.is_none() {
            let rest = self.rest();
            self.pull += (rest - self.pull) * (1. - (-seconds / 0.06).exp());
            if (self.pull - rest).abs() < 0.004 || !self.beat.lively {
                self.pull = rest;
            }
        }
        let goal = Self::goal(self.stage);
        // It lifts off slowly and gets faster.
        let speed = 0.05 + 0.3 * self.height;
        self.height = if self.beat.lively {
            (self.height + speed * seconds.min(0.1)).min(goal)
        } else {
            goal
        };
    }
    fn go(&mut self) {
        if self.is_ready() {
            self.stage = LaunchStage::Rising;
            self.launch = true;
            self.grab = None;
            self.pull = 1.;
            haptic(Haptic::Success);
        }
    }
    fn act(&mut self, act: Act) {
        match act {
            Act::Drag(LEVER, pos) => {
                let to = self.lever.pull(pos);
                let off = *self.grab.get_or_insert(to - self.pull);
                self.pull = (to - off).clamp(0., 1.);
                if self.pull >= LEVER_END {
                    self.controls.let_go();
                    self.go();
                }
            }
            Act::Press(LEVER) => self.go(),
            Act::Press(BUTTON) => self.again = self.failed(),
            _ => self.grab = None,
        }
    }
    fn status(&self) -> String {
        let [ready, rises, live] = &self.words.stages;
        let running = self.steps.iter().find(|s| s.1 == StepState::Running);
        match self.stage {
            _ if !self.known() => String::new(),
            LaunchStage::Rising => rises.clone(),
            LaunchStage::Live => live.clone(),
            LaunchStage::Pad => match (self.failed(), running) {
                (Some(i), _) => format!("{} {}", self.steps[i].0, self.words.failed),
                _ if self.is_ready() => ready.clone(),
                (_, Some(step)) => step.0.clone(),
                _ => (self.words.count)(self.done(), self.steps.len()),
            },
        }
    }
    fn aloud(&self) -> String {
        self.status()
    }
    fn summary(&self) -> String {
        if !self.known() {
            return self.name.clone();
        }
        let [waits, runs, done] = &self.words.steps;
        let steps: Vec<_> = self
            .steps
            .iter()
            .map(|(name, state)| {
                let state = match state {
                    StepState::Waiting => waits,
                    StepState::Running => runs,
                    StepState::Done => done,
                    StepState::Failed => &self.words.failed,
                };
                format!("{name} {state}")
            })
            .collect();
        super::spoken([self.name.as_str(), &self.status(), &steps.join(", ")])
    }

    fn arrange(&mut self, r: Rect, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let line = font::line_height(t.type_scale.copy) + t.spacing.s0_5;
        let rows = self.steps.len().clamp(1, 5) as f32;
        let wants = Wants {
            bar: (line * rows).max(t.spacing.s8 * 3.),
            beside: self.failed().map(|_| 0.),
            small_button: false,
        };
        self.places = Story::arrange_with(&mut self.card, r, ctx, wants, false);
        self.controls.start();
        let bar = self.places.bar;
        if !bar.is_empty() {
            let wide = (bar.height * 1.42).min(bar.width * 0.5);
            let place = Rect::new(bar.right() - wide, bar.y, wide, bar.height);
            self.lever = LeverPlace::new(place, t);
            let grip = self.lever.grip(self.pull);
            let room = ctx.control_height() * 0.5;
            let place = Rect::new(grip.x - room, grip.y - room, room * 2., room * 2.);
            let on = self.usable() && self.is_ready();
            self.controls
                .add(LEVER, place, &self.words.lever, Deed::Pull, on);
        }
        if self.failed().is_some() {
            let place = button_room(&self.places, ctx);
            let on = self.usable();
            self.controls
                .add(BUTTON, place, &self.words.again, Deed::Press, on);
        }
    }
    fn paint_parts(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>, seen: f32) {
        let t = ctx.theme;
        let picture = self.card.drawn(PICTURE);
        self.card
            .paint_picture(c, picture, None, t, |c, r| self.paint_scene(c, r, t));
        let known = self.known();
        let status = self.status();
        let count = (self.words.count)(self.done(), self.steps.len());
        let works = self.stage == LaunchStage::Pad && !self.is_ready();
        let mut told = Told {
            name: self.name.clone(),
            value: match () {
                () if !known => "–".into(),
                () if works => count,
                () => status.clone(),
            },
            short: if known && works {
                status.clone()
            } else {
                self.name.clone()
            },
            more: String::new(),
            detail: if known && self.is_ready() {
                format!("{status}  ·  {}", self.words.hint)
            } else {
                status.clone()
            },
        };
        let news = if known && works { status.as_str() } else { "" };
        paint_news(c, &self.card, &self.places, (&mut told, news), t, seen);
        let own = (&self.card, &self.controls, self.id);
        story_button(c, own, IconName::Refresh, None, ctx);
        self.paint_steps(c, ctx, seen);
    }
    /// The steps as a list, and the lever beside them.
    fn paint_steps(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>, seen: f32) {
        let bar = self.places.bar;
        if bar.is_empty() {
            return;
        }
        let t = ctx.theme;
        let (p, s, a) = (&t.palette, t.spacing, t.type_scale);
        let ink = Tones::new(t, &self.card);
        let look = self.controls.look(self.id, LEVER, ctx);
        let ready = self.is_ready() && self.usable();
        let look = LeverLook {
            tone: self.tone(&ink),
            usable: ready || self.stage != LaunchStage::Pad,
            hover: look.hover && ready,
            held: self.grab.is_some() || self.pulls(),
            focus: look.focus,
            seen,
        };
        self.lever.paint(c, self.pull, look, t);
        // More steps than lines: the ones around the work that goes on.
        let line = font::line_height(a.copy) + s.s0_5;
        let rows = ((bar.height + s.s0_5) / line).floor().max(1.) as usize;
        let now = self.steps.iter().position(|x| x.1 != StepState::Done);
        let from = now
            .unwrap_or(self.steps.len())
            .saturating_sub(rows.saturating_sub(2).max(1))
            .min(self.steps.len().saturating_sub(rows));
        let high = line * rows.min(self.steps.len()) as f32;
        let top = bar.y + ((bar.height - high) * 0.5).max(0.);
        let wide = bar.width - (bar.height * 1.42).min(bar.width * 0.5) - s.s2;
        for (i, (name, state)) in self.steps.iter().skip(from).take(rows).enumerate() {
            let row = Rect::new(bar.x, top + line * i as f32, wide, line);
            let side = a.copy;
            let mark = Rect::new(row.x, row.y + (line - side) * 0.5, side, side);
            let state = if self.known() {
                *state
            } else {
                StepState::Waiting
            };
            let strong = matches!(state, StepState::Running | StepState::Failed);
            let color = if strong { p.text } else { p.muted }.with_alpha(seen);
            match state {
                StepState::Waiting => {
                    let edge = p.muted.with_alpha(0.7 * seen);
                    let mark = mark.inset(Insets::all(2.));
                    let round = CornerRadii::all(mark.height * 0.5);
                    c.stroke_rounded_rect(mark, round, t.border_width(), edge);
                }
                StepState::Running => {
                    let tone = ink.of(0, [0.58, 0.72], 0.16).with_alpha(seen);
                    let turn = self.beat.clock * 5.;
                    let o = mark.center();
                    let arc: Vec<_> = (0..=20)
                        .map(|n| {
                            let (sin, cos) = (turn + n as f32 * 0.22).sin_cos();
                            Point::new(o.x + cos * side * 0.36, o.y + sin * side * 0.36)
                        })
                        .collect();
                    crate::widgets::fields::draw_way(c, &arc, t.focus_width, tone);
                }
                StepState::Done => {
                    let tone = ink.of(5, [0.52, 0.76], 0.14).with_alpha(seen);
                    crate::widgets::draw_icon(c, mark, IconName::Check, t.focus_width, tone);
                }
                StepState::Failed => {
                    let tone = p.danger.with_alpha(seen);
                    crate::widgets::draw_icon(c, mark, IconName::CrossCircle, 1.5, tone);
                }
            }
            let x = mark.right() + s.s2;
            let words = Rect::new(x, row.y, (row.right() - x).max(0.), row.height);
            let weight = if strong {
                FontWeight::Medium
            } else {
                FontWeight::Regular
            };
            text(c, t, words, name, (a.copy, weight), color, 0.);
        }
    }
    fn tone(&self, ink: &Tones<'_>) -> Color {
        ink.of(7, [0.6, 0.66], 0.19)
    }

    fn paint_scene(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        let ink = Tones::new(t, &self.card);
        let up = self.up();
        let clock = self.beat.clock;
        // The higher, the darker, whatever the mode is.
        let k = smooth(up / 0.7);
        let night = |index: usize, light: f32, chroma: f32| ink.of(index, [light; 2], chroma);
        let sky = [
            (
                0.,
                ink.of(0, [0.7, 0.19], 0.09).mix(night(0, 0.13, 0.04), k),
            ),
            (
                0.55,
                ink.of(0, [0.87, 0.31], 0.05).mix(night(0, 0.16, 0.05), k),
            ),
            (
                1.,
                ink.of(1, [0.93, 0.47], 0.06).mix(night(6, 0.24, 0.07), k),
            ),
        ];
        fade(c, r, 0., &sky);
        let mut f = Field::new(c, r, 100.);
        let half = r.width / f.scale * 0.5;
        let flies = self.stage == LaunchStage::Rising && self.known();
        let stars = k.max(if ink.dark { 0.45 } else { 0. });
        if stars > 0.01 {
            for i in 0..54_u32 {
                let (x, y) = (chance(i, 1) * 2. - 1., chance(i, 2));
                // On its way the stars go by.
                let y = (y * 100. + up * 60. + if flies { clock * 5. * k } else { 0. }) % 100.;
                let star = ink.white().with_alpha(stars * (0.3 + 0.65 * chance(i, 3)));
                f.dot(x * half, y, 0.3 + 0.4 * chance(i, 4), star);
            }
        }
        let drop = 170. * up * up + 26. * up;
        self.clouds(&mut f, half, (drop, k), &ink);
        let ground = 84. + drop;
        if ground < 130. {
            self.pad(&mut f, half, ground, &ink);
        }
        if up > 0.68 {
            planet(&mut f, half, (up - 0.68) / 0.32, &ink);
        }
        if !self.known() {
            return;
        }
        let small = is_small(&self.card);
        // In orbit it leans over and goes along the planet.
        let turn = smooth(((up - 0.7) / 0.3).clamp(0., 1.));
        let shake = if flies && self.beat.lively {
            (clock * 61.).sin() * 0.35 * (1. - k * 0.7)
        } else {
            0.
        };
        let at = (-6. * (1. - turn) + shake, 78. - 9. * k - turn * 30.);
        let lit = flies && (up > 0. || self.beat.lively);
        if up < 0.35 && (lit || self.is_ready()) {
            let strong: f32 = if lit { 1. } else { 0.35 };
            let base = 82. + drop;
            for i in 0..if lit { 15_u32 } else { 5 } {
                let k = (clock * (0.5 + 0.3 * chance(i, 11)) + chance(i, 12)) % 1.;
                let side = if i % 2 == 0 { 1. } else { -1. };
                let far = (6. + 46. * k) * (0.4 + 0.6 * chance(i, 13)) * strong.max(0.5);
                let size = (2.5 + 9. * k) * strong.max(0.5);
                let color = ink.white().with_alpha(0.5 * (1. - k) * strong);
                let y = base - 3. * k * chance(i, 14) * 4.;
                f.dot(at.0 + side * far, y, size, color);
            }
        }
        let angle = turn * 1.05;
        let size = if small { 1.06 } else { 1. } * (1. - 0.32 * turn);
        let fire = if lit { (0.45 + up * 5.).min(1.) } else { 0. };
        rocket(
            &mut f,
            at,
            [angle, size, clock],
            fire,
            self.tone(&ink),
            &ink,
        );
        if drop < 75. {
            self.arms(&mut f, at, drop, &ink);
        }
        if self.failed().is_some() {
            let o = f.at(-half + 19., 24.);
            fault_mark(f.c, o, (16. * f.scale).max(24.), t);
        }
    }
    fn clouds(&self, f: &mut Field<'_, '_>, half: f32, (drop, k): (f32, f32), ink: &Tones<'_>) {
        let white = ink
            .white()
            .with_alpha(if ink.dark { 0.13 } else { 0.8 } * (1. - k));
        for (x, y, size) in [
            (-0.7, 16., 0.9),
            (0.62, 30., 0.7),
            (0.2, -38., 1.2),
            (-0.5, -70., 1.1),
        ] {
            let (x, y) = (x * half, y + drop * 0.9);
            if y > 112. {
                continue;
            }
            for (dx, dy, r) in [
                (-9., 1., 4.),
                (-3.6, -1.6, 5.6),
                (3., -0.6, 5.),
                (9., 1.4, 3.6),
            ] {
                f.dot(x + dx * size, y + dy * size, r * size, white);
            }
            f.rect([x - 11. * size, y, 22. * size, 5. * size], 9., white);
        }
    }
    /// The coast, the pad and the tower.
    fn pad(&self, f: &mut Field<'_, '_>, half: f32, ground: f32, ink: &Tones<'_>) {
        let hills: Vec<_> = (0..=26)
            .map(|i| {
                let x = -half + half * 2. * i as f32 / 26.;
                let high = 8. + 5. * (x * 0.06).sin() + 3. * (x * 0.13 + 2.).cos();
                (x, ground - high)
            })
            .chain([(half, ground + 1.), (-half, ground + 1.)])
            .collect();
        f.poly(&hills, ink.of(0, [0.72, 0.3], 0.045));
        f.rect(
            [-half, ground, half * 2., 60.],
            0.,
            ink.of(2, [0.66, 0.25], 0.04),
        );
        f.rect(
            [-half, ground, half * 2., 1.2],
            0.,
            ink.of(2, [0.78, 0.36], 0.04),
        );
        // The tower: two posts, crosses between them, and a lamp on top.
        let (left, right) = (17., 29.);
        let top = ground - 74.;
        let steel = ink.of(1, [0.52, 0.42], 0.09);
        for y in 0..7 {
            let y = ground - 4. - 10. * y as f32;
            f.line((left, y), (right, y - 10.), 0.8, steel);
            f.line((right, y), (left, y - 10.), 0.8, steel);
            f.rect([left, y - 10.4, right - left, 0.9], 0., steel);
        }
        for x in [left, right] {
            f.rect([x - 1., top, 2., ground - top], 0.4, steel);
        }
        f.rect([left - 2.4, top - 1.6, right - left + 4.8, 2.4], 0.6, steel);
        f.rect([22.4, top - 9., 1.2, 8.], 0.4, steel);
        f.dot(23., top - 9.6, 1.3, self.tone(ink));
        // The pad.
        let stone = ink.of(0, [0.62, 0.38], 0.012);
        let edge = ink.of(0, [0.48, 0.26], 0.014);
        f.poly(
            &[
                (-34., ground - 4.),
                (36., ground - 4.),
                (42., ground + 5.),
                (-40., ground + 5.),
            ],
            edge,
        );
        f.rect([-34., ground - 5.4, 70., 3.6], 0.8, stone);
        for i in 0..7 {
            let x = -31. + 5. * i as f32;
            f.poly(
                &[
                    (x, ground + 3.6),
                    (x + 2.4, ground + 3.6),
                    (x + 4.4, ground + 1.2),
                    (x + 2., ground + 1.2),
                ],
                ink.of(3, [0.84, 0.76], 0.14),
            );
        }
        f.rect([-14., ground - 7.4, 16., 2.4], 0.6, edge);
    }
    /// One arm for each step, from the lowest up. Its lamp says how the step is.
    fn arms(&self, f: &mut Field<'_, '_>, at: (f32, f32), drop: f32, ink: &Tones<'_>) {
        let count = self.steps.len().min(ARMS);
        let now = self.now();
        for (i, step) in self.steps.iter().take(count).enumerate() {
            let k = i as f32 / count.max(2).saturating_sub(1) as f32;
            let y = 70. - 41. * k + drop;
            let gone = smooth(now[i]);
            let reach = at.0 + 7.4 + (13.4 - at.0 - 7.4) * gone;
            let steel = ink.steel(0.35);
            f.rect([reach, y - 1.3, 18. - reach, 2.6], 0.6, steel);
            f.rect([reach, y - 1.3, 18. - reach, 0.8], 0.4, ink.steel(0.8));
            f.rect([reach - 1.6, y - 2.5, 2.4, 5.], 0.7, ink.steel(0.1));
            let (color, glow) = match step.1 {
                StepState::Done => (ink.of(5, [0.62, 0.78], 0.18), 0.6),
                StepState::Failed => (ink.of(7, [0.6, 0.66], 0.21), 0.9),
                StepState::Running => {
                    let beat = 0.5 + 0.5 * (self.beat.clock * 6.).sin();
                    (ink.of(3, [0.82, 0.86], 0.16), 0.35 + 0.6 * beat)
                }
                StepState::Waiting => (ink.of(0, [0.42, 0.3], 0.02), 0.),
            };
            if glow > 0. {
                f.light((23., y), [9., 9.], color, glow);
            }
            f.dot(23., y, 2.5, ink.steel(0.1));
            f.dot(23., y, 1.8, color);
            // Where work goes on, sparks fall.
            if step.1 == StepState::Running && self.beat.lively {
                for n in 0..5_u32 {
                    let k = (self.beat.clock * 1.8 + n as f32 * 0.21) % 1.;
                    let turn = chance((self.beat.clock * 1.8 + n as f32 * 0.21) as u32, n) - 0.5;
                    let spark = ink.of(3, [0.9, 0.92], 0.13).with_alpha(1. - k);
                    f.dot(
                        reach - 1. + turn * 9. * k,
                        y + 9. * k * k - 2. * k,
                        0.6,
                        spark,
                    );
                }
            }
        }
        // The cold tank smokes a little until it goes.
        if self.stage == LaunchStage::Pad && self.failed().is_none() {
            let color = ink.white().with_alpha(if ink.dark { 0.3 } else { 0.7 });
            steam(
                f,
                (at.0 - 8., 60. + drop),
                16.,
                self.beat.clock * 0.6,
                color,
            );
        }
    }
}

/// The planet below, with a thin line of air.
fn planet(f: &mut Field<'_, '_>, half: f32, k: f32, ink: &Tones<'_>) {
    let rise = 40. * smooth(k.clamp(0., 1.));
    let wide = half * 2.1;
    let level = |x: f32| 104. - rise + 26. * (x / wide) * (x / wide) * 2.;
    let edge = |up: f32| -> Vec<(f32, f32)> {
        (0..=36)
            .map(|i| {
                let x = -half + half * 2. * i as f32 / 36.;
                (x, level(x) - up)
            })
            .chain([(half, 140.), (-half, 140.)])
            .collect()
    };
    for (up, alpha) in [(5., 0.12), (3.2, 0.18), (1.6, 0.3)] {
        f.poly(&edge(up), ink.of(0, [0.78; 2], 0.12).with_alpha(alpha));
    }
    f.poly(&edge(0.), ink.of(0, [0.48; 2], 0.12));
    let land = ink.of(5, [0.56; 2], 0.09);
    for (x, y, w, h) in [
        (-0.62, 9., 30., 4.),
        (0.1, 15., 38., 5.),
        (0.72, 10., 26., 3.4),
    ] {
        let x = x * half;
        let y = level(x) + y;
        for (dx, dy, k) in [(-0.3, 0., 0.7), (0.1, -0.3, 1.), (0.36, 0.4, 0.6)] {
            f.rect(
                [
                    x + dx * w - w * k * 0.5,
                    y + dy * h - h * k * 0.5,
                    w * k,
                    h * k,
                ],
                9.,
                land,
            );
        }
    }
    let cloud = ink.white().with_alpha(0.55);
    for i in 0..9_u32 {
        let x = -half + half * 2. * (i as f32 + chance(i, 90)) / 9.;
        let y = level(x) + 3. + 24. * chance(i, 91);
        let long = 9. + 13. * chance(i, 92);
        f.rect([x, y, long, 1.3], 0.7, cloud);
        f.rect([x + long * 0.3, y + 1.6, long * 0.8, 1.], 0.5, cloud);
    }
}
/// The rocket, 52 steps high, with its lower end at a point.
fn rocket(
    f: &mut Field<'_, '_>,
    at: (f32, f32),
    [angle, size, clock]: [f32; 3],
    fire: f32,
    tone: Color,
    ink: &Tones<'_>,
) {
    let mut draw = |path: &str, color: Color| f.stamp(path, at, [angle, size], color);
    if fire > 0. {
        let long = 21. + 5. * (clock * 37.).sin() + 3. * (clock * 23.).cos();
        let long = long * fire;
        let flame = |wide: f32, long: f32| {
            format!(
                "M-{wide} 1.5C-{w} {a} -2 {b} 0 {long}C2 {b} {w} {a} {wide} 1.5Z",
                w = wide * 1.5,
                a = long * 0.35,
                b = long * 0.7
            )
        };
        draw(&flame(4.4, long), ink.of(1, [0.72; 2], 0.18));
        draw(&flame(3., long * 0.72), ink.of(3, [0.86; 2], 0.16));
        draw(&flame(1.6, long * 0.42), ink.white());
    }
    let white = ink.of(0, [0.97, 0.93], 0.008);
    let shade = ink.of(0, [0.8, 0.7], 0.02);
    let dark = ink.of(0, [0.34, 0.24], 0.03);
    draw("M-4-2H4L5.4 3H-5.4Z", dark);
    draw("M-7-22L-13.4-5V1.4L-7-2.4ZM7-22L13.4-5V1.4L7-2.4Z", tone);
    draw("M7-22L13.4-5V1.4L7-2.4Z", tone.mix(ink.night(), 0.22));
    draw(
        "M-7.4-1.4V-32C-7.4-41-3.6-48.6 0-52C3.6-48.6 7.4-41 7.4-32V-1.4Z",
        white,
    );
    draw(
        "M2.6-1.4V-32C2.6-41 1.4-48.6 0-52C3.6-48.6 7.4-41 7.4-32V-1.4Z",
        shade,
    );
    draw(
        "M-5.9-41C-4.6-45.4-2.2-49.9 0-52C2.2-49.9 4.6-45.4 5.9-41Z",
        tone,
    );
    draw(
        "M1.9-41C1.9-45.4 .9-49.9 0-52C2.2-49.9 4.6-45.4 5.9-41Z",
        tone.mix(ink.night(), 0.2),
    );
    draw("M-7.4-9.6H7.4V-6.4H-7.4ZM-7.4-20.6H7.4V-19.4H-7.4Z", tone);
    draw("M-.8-22L-1.4-3V1H1.4V-3L.8-22Z", tone.mix(ink.night(), 0.3));
    draw("M0-34.6A4.1 4.1 0 1 1 0-26.4A4.1 4.1 0 1 1 0-34.6Z", dark);
    draw(
        "M0-33.6A3.1 3.1 0 1 1 0-27.4A3.1 3.1 0 1 1 0-33.6Z",
        ink.of(0, [0.78, 0.72], 0.1),
    );
    draw(
        "M-1.4-32.4A1.1 1.1 0 1 1-1.4-30.2A1.1 1.1 0 1 1-1.4-32.4Z",
        ink.white(),
    );
}
live_card!(ReleaseLaunch);
