//! One living character: its clock, the blend between poses, where it looks and its picture.
//! [`Companion`](super::Companion) shows one, [`CompanionCrew`](super::CompanionCrew) several.
use super::{
    figure::{self, Species},
    ink::{Digest, Inks, picture, seed_of},
    pose::{
        CompanionState, FRAME_MS, Pose, REST_AFTER_MS, is_moving, petted, pose_at, still_moment,
    },
};
use crate::{
    Canvas, Point, Rect, Theme, UiContext,
    animation::{Animated, Easing, Pace},
    data_color,
    graphics::GeometryCache,
    theme::Motion,
    widgets::agent::agent_avatar::agent_avatar_hues,
};

/// Whether a data hue lies between orange and olive. A cloud with a curl on top must not have
/// such a color: it would look like something else.
fn is_earthy(t: &Theme, index: usize) -> bool {
    (25. ..135.).contains(&data_color(t, index).to_oklch().h)
}

/// How long the reaction to a touch lasts after the release.
const PET_MS: f32 = 1_000.;
/// How fast a character enters and leaves that reaction.
const PET_EDGE_MS: f32 = 160.;

/// Words and the state they describe.
#[derive(Debug, Default)]
struct Words {
    state: CompanionState,
    text: String,
}

/// The reaction to a press.
#[derive(Clone, Copy, Debug)]
struct Pet {
    held: bool,
    /// Since the press, and since the release.
    ms: f32,
    released: f32,
}

#[derive(Debug)]
pub(crate) struct Actor {
    pub species: Species,
    hues: (usize, usize),
    seed: u64,
    state: CompanionState,
    /// Time in this state.
    ms: f32,
    from: Pose,
    blend: Animated<f32>,
    gaze: Animated<Point>,
    attention: Animated<f32>,
    level: Option<f32>,
    pet: Option<Pet>,
    /// Whether motion was allowed at the last layout or event.
    motion: bool,
    drawn: u64,
    /// Whether the arms are drawn. Somebody behind an edge holds on to it instead.
    pub arms: bool,
    /// Whether good news sparkles around it.
    pub sparkles: bool,
    cache: GeometryCache,
    /// The words that belong to the pose on screen. `None` before anything was shown.
    said: Option<Words>,
    /// The words last given to [`Self::say`], on screen or still waiting for their pose.
    asked: Words,
}
/// Whether a pointer position is one: a pointer that left is reported at negative coordinates.
pub(crate) fn is_inside_window(p: Point) -> bool {
    p.x.is_finite() && p.y.is_finite() && p.x >= 0. && p.y >= 0.
}

impl Actor {
    pub fn new(name: &str) -> Self {
        Self {
            species: Species::for_name(name),
            hues: agent_avatar_hues(name),
            seed: seed_of(name),
            state: CompanionState::Idle,
            ms: 0.,
            from: Pose::default(),
            blend: Animated::new(1., Pace::Slow, Easing::EaseInOutCubic),
            gaze: Animated::new(Point::ZERO, Pace::Normal, Easing::EaseOutCubic),
            attention: Animated::new(0., Pace::Slow, Easing::EaseInOutCubic),
            level: None,
            pet: None,
            motion: true,
            drawn: 0,
            arms: true,
            sparkles: true,
            cache: GeometryCache::new(),
            said: None,
            asked: Words::default(),
        }
    }
    pub fn state(&self) -> CompanionState {
        self.state
    }
    /// Starts in `state`, without a blend.
    pub fn begin(&mut self, state: CompanionState) {
        self.state = state;
        self.ms = 0.;
        self.blend.snap_to(1.);
    }
    /// Blends into `state` from whatever is on screen. Before anything was shown there is
    /// nothing to blend from, so it starts there.
    pub fn set_state(&mut self, state: CompanionState) -> bool {
        if self.state == state {
            return false;
        }
        if self.said.is_none() {
            self.begin(state);
            return true;
        }
        // A blend cut off past its middle leaves a picture nearer to where it was going.
        if self.blend.value() >= 0.5 && self.asked.state == self.state {
            self.said = Some(Words {
                state: self.state,
                text: self.asked.text.clone(),
            });
        }
        self.from = self.pose();
        self.state = state;
        self.ms = 0.;
        self.restart_blend();
        true
    }
    /// Takes the words for `state`, which the character shows or is about to. They are kept for
    /// later only once its pose is complete, so call this at every layout.
    pub fn say(&mut self, state: CompanionState, text: &str) {
        let waits = self.is_waiting_for(state);
        if self.asked.state != state || self.asked.text != text {
            self.asked.state = state;
            text.clone_into(&mut self.asked.text);
        }
        if !waits {
            let said = self.said.get_or_insert_with(Words::default);
            if said.state != state || said.text != text {
                said.state = state;
                text.clone_into(&mut said.text);
            }
        }
    }
    /// The words and state to show now, when `text` describes `state`: those of the pose left
    /// behind until the pose of `state` is complete.
    pub fn words<'a>(&'a self, state: CompanionState, text: &'a str) -> (CompanionState, &'a str) {
        match &self.said {
            Some(said) if self.is_waiting_for(state) => (said.state, &said.text),
            _ => (state, text),
        }
    }
    fn is_waiting_for(&self, state: CompanionState) -> bool {
        self.motion
            && self.said.as_ref().is_some_and(|said| said.state != state)
            && (self.state != state || self.blend.active())
    }
    fn restart_blend(&mut self) {
        self.blend.snap_to(0.);
        // Durations follow the theme; without motion the next event completes it at once.
        self.blend.set_target(1., &Motion::default());
    }
    pub fn set_level(&mut self, level: Option<f32>) {
        self.level = level.map(|v| if v.is_nan() { 0. } else { v.clamp(0., 1.) });
    }
    /// Looks from `eyes` toward `target`; `None` returns to the look of the state.
    pub fn look(&mut self, eyes: Rect, target: Option<Point>, motion: &Motion) {
        match target {
            Some(p) if p.x.is_finite() && p.y.is_finite() => {
                let c = eyes.center();
                let (dx, dy) = (p.x - c.x, p.y - (c.y + eyes.height * 0.12));
                // Straight ahead for something close, all the way for something a body away.
                let reach = (dx.hypot(dy)).max(eyes.width.max(1.) * 0.9);
                self.gaze
                    .set_target(Point::new(dx / reach, dy / reach), motion);
                self.attention.set_target(1., motion);
            }
            _ => self.attention.set_target(0., motion),
        }
    }
    /// Gives a character that had come to rest a new spell of breathing and blinking.
    pub fn stir(&mut self) {
        if self.state == CompanionState::Idle && !is_moving(self.state, self.ms) {
            self.from = self.pose();
            self.ms = 0.;
            self.restart_blend();
        }
    }
    pub fn press(&mut self) {
        self.pet = Some(Pet {
            held: true,
            ms: 0.,
            released: 0.,
        });
    }
    pub fn release(&mut self) {
        if let Some(pet) = &mut self.pet {
            pet.held = false;
        }
    }
    /// Whether a press still holds it.
    pub fn is_held(&self) -> bool {
        self.pet.is_some_and(|p| p.held)
    }
    /// Stands in the present state as if it had long been there.
    pub fn finish(&mut self) {
        self.ms = REST_AFTER_MS;
        self.blend.snap_to(1.);
    }
    /// Comes to rest in the present state before its time.
    pub fn rest(&mut self) {
        if is_moving(self.state, self.ms) {
            self.from = self.pose();
            self.ms = REST_AFTER_MS;
            self.restart_blend();
        }
    }
    /// Whether another frame can look different.
    pub fn is_active(&self) -> bool {
        let timed = self.pet.is_some_and(|p| !p.held || p.ms < PET_EDGE_MS);
        if !self.motion {
            return timed;
        }
        timed
            || self.blend.active()
            || self.gaze.active()
            || self.attention.active()
            || is_moving(self.state, self.ms)
    }
    /// Whether every display frame matters, as opposed to the slower pace of the loops.
    pub fn is_blending(&self) -> bool {
        self.pet.is_some()
            || self.motion && (self.blend.active() || self.gaze.active() || self.attention.active())
    }
    /// Follows a change of the motion setting.
    pub fn sync(&mut self, motion: &Motion) {
        self.motion = !motion.reduced;
        if motion.reduced {
            self.blend.advance(0., motion);
            self.gaze.advance(0., motion);
            self.attention.advance(0., motion);
        }
    }
    /// Moves time on. Returns whether the character looks different now.
    pub fn advance(&mut self, dt_ms: f32, motion: &Motion) -> bool {
        self.sync(motion);
        let dt = if dt_ms.is_finite() { dt_ms.max(0.) } else { 0. };
        if self.motion {
            // Bounded, so that a state may last for days without losing precision.
            self.ms += dt;
            if self.state.is_ongoing() && self.ms > 3_600_000. {
                self.ms -= 3_600_000.;
            }
            self.ms = self.ms.min(3_700_000.);
        }
        let blending = self.blend.active();
        self.blend.advance(dt, motion);
        self.gaze.advance(dt, motion);
        self.attention.advance(dt, motion);
        if let Some(pet) = &mut self.pet {
            pet.ms += dt;
            if !pet.held {
                pet.released += dt;
                if pet.released >= PET_MS {
                    self.pet = None;
                }
            }
        }
        // The end of a blend brings its words, even where the picture barely moved.
        let arrived = blending && !self.blend.active();
        self.look_changed() || arrived
    }
    /// Whether the picture differs from the one last asked about.
    pub fn look_changed(&mut self) -> bool {
        let mut digest = Digest::new(self.state as u64);
        self.pose().each(1024., |v| digest.add(v as u64));
        std::mem::replace(&mut self.drawn, digest.0) != digest.0
    }
    /// What is on screen now.
    pub fn pose(&self) -> Pose {
        let ms = if self.motion {
            (self.ms / FRAME_MS).floor() * FRAME_MS
        } else {
            still_moment(self.state)
        };
        let mut pose = pose_at(self.state, ms, self.seed, self.level);
        let attention = self.attention.value();
        if attention > 0. && self.state != CompanionState::Asleep {
            let gaze = self.gaze.value();
            pose.look_x += (gaze.x - pose.look_x) * attention;
            pose.look_y += (gaze.y - pose.look_y) * attention;
        }
        let blend = self.blend.value();
        if blend < 1. && self.motion {
            pose = self.from.mix(&pose, blend);
        }
        if let Some(pet) = self.pet {
            let on = if self.motion {
                let fade = (PET_MS - pet.released) / PET_EDGE_MS;
                Motion::ease_enter((pet.ms / PET_EDGE_MS).min(1.)) * fade.clamp(0., 1.)
            } else {
                1.
            };
            let beat = if self.motion {
                (pet.released / 700.).min(1.)
            } else {
                1.
            };
            pose = pose.mix(&petted(&pose, self.state, beat), on);
        }
        pose
    }
    pub fn inks(&self, t: &Theme) -> Inks {
        let (mut body, mut second) = self.hues;
        if self.species == Species::Puff && is_earthy(t, body) {
            std::mem::swap(&mut body, &mut second);
            if is_earthy(t, body) {
                body = (0..8).find(|&n| !is_earthy(t, n)).unwrap_or(body);
            }
        }
        Inks::new(t, body, second)
    }
    /// Paints the character into the square `area`.
    pub fn paint(&self, c: &mut Canvas<'_>, area: Rect, ctx: &UiContext<'_>) {
        let inks = self.inks(ctx.theme);
        let mut pose = self.pose();
        if !self.sparkles {
            pose.sparkle = 0.;
        }
        let mut digest = Digest::new(self.species as u64);
        digest.add(u64::from(self.arms));
        digest.inks(&inks);
        pose.each(1024., |v| digest.add(v as u64));
        let detail = area.width >= ctx.theme.spacing.s8 * 2.;
        picture(c, &self.cache, area, digest, ctx, |frame| {
            figure::staged(frame, area.size(), |pen| {
                figure::draw(pen, self.species, &inks, &pose, detail, self.arms);
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_puff_is_never_brown_whatever_its_name() {
        for theme in [Theme::default_dark(), Theme::default_light()] {
            for n in 0..200 {
                let mut actor = Actor::new(&format!("Agent {n}"));
                actor.species = Species::Puff;
                let hue = actor.inks(&theme).body.to_oklch().h;
                assert!(!(30. ..130.).contains(&hue), "Agent {n}: {hue}");
            }
        }
    }
}
