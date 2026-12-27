//! The download and installation are local state transitions on the example clock.
use super::{data::*, parts::*};
use rusty_gui::prelude::*;

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Step {
    #[default]
    Idle,
    Checking,
    Found,
    Downloading,
    Ready,
    Installing,
    Current,
}
#[derive(Default)]
pub struct Update {
    step: Step,
    elapsed: f32,
    failed: bool,
    later: bool,
    installed: bool,
    size: u64,
}
pub fn sample() -> Update {
    Update {
        size: 24_000_000,
        ..Default::default()
    }
}
impl Update {
    /// What to tell somebody who is not on the page of the updates.
    pub fn offer(&self) -> Option<String> {
        let bytes = size(self.size);
        match self.step {
            _ if self.later || self.failed => None,
            Step::Found => Some(format!("An update is available ({bytes}).")),
            Step::Ready => Some("An update is ready to install.".into()),
            _ => None,
        }
    }
    pub fn find(&mut self) {
        self.step = Step::Found;
    }
    fn duration(&self) -> Option<f32> {
        match self.step {
            Step::Checking => Some(1800.),
            Step::Downloading => Some(4500.),
            Step::Installing => Some(2400.),
            _ => None,
        }
    }
    fn fraction(&self) -> f32 {
        self.duration()
            .map_or(0., |total| (self.elapsed / total).clamp(0., 1.))
    }
}
impl Data {
    fn begin_update(&mut self) {
        let update = &mut self.updates;
        if !update.failed {
            update.step = match update.step {
                Step::Idle | Step::Current => Step::Checking,
                Step::Found => Step::Downloading,
                Step::Ready => Step::Installing,
                _ => return,
            };
            update.elapsed = 0.;
        }
        update.failed = false;
        update.later = false;
        self.changed();
    }
    pub fn defer_update(&mut self) {
        self.updates.later = true;
        self.changed();
    }
    fn advance_update(&mut self, event: &Event) -> bool {
        let update = &mut self.updates;
        let Some(duration) = update.duration() else {
            return false;
        };
        if update.failed {
            return false;
        }
        if !self.online && update.step != Step::Installing {
            update.failed = true;
            self.changed();
            return true;
        }
        let Event::Tick { dt_ms } = event else {
            return false;
        };
        // Only transitions require rebuilding all screens. The visible page reads the clock.
        update.elapsed += dt_ms;
        if update.elapsed >= duration {
            update.step = match update.step {
                Step::Checking if !update.installed => Step::Found,
                Step::Downloading => Step::Ready,
                _ => {
                    update.installed = true;
                    Step::Current
                }
            };
            update.elapsed = 0.;
        } else {
            return false;
        }
        self.changed();
        true
    }
}

/// A check or download keeps going while the user visits another page.
pub fn advance(desk: &Desk, root: &mut Root, event: &Event) {
    let mut data = desk.store.borrow_mut();
    if data.advance_update(event) {
        root.repaint();
    }
    if !data.updates.failed && data.updates.duration().is_some() {
        root.request_tick();
    }
}

pub struct Updates {
    desk: Desk,
    columns: Shared<PageColumns>,
    state: Slot,
    shown: Option<(Step, bool, bool, u32)>,
    action: Shared<Button>,
    later: Shared<Button>,
}
impl Updates {
    pub fn new(desk: Desk) -> (Self, impl Widget + 'static) {
        let state = slot(Space::fill());
        let columns = beyond(PageColumn::new(
            "App updates",
            Scrollable::new(page(state.clone(), 640.)),
        ));
        (
            Self {
                desk,
                columns: columns.clone(),
                state,
                shown: None,
                action: main_button("Check for updates"),
                later: shared(Button::new("Later")),
            },
            columns,
        )
    }
}
impl Screen for Updates {
    fn deep(&self) -> bool {
        true
    }
    fn open(&mut self, _: &Target) {
        self.refresh();
    }
    fn react(&mut self, root: &mut Root, event: &Event) {
        if went_back(&self.columns, &self.desk) {
            return;
        }
        if matches!(event, Event::Tick { .. })
            && self.desk.store.borrow().updates.duration().is_some()
        {
            self.refresh();
            root.repaint();
        }
        if self.action.borrow_mut().was_clicked() {
            self.desk.store.borrow_mut().begin_update();
        }
        if self.later.borrow_mut().was_clicked() {
            self.desk.store.borrow_mut().defer_update();
        }
    }
    fn refresh(&mut self) {
        let data = self.desk.store.borrow();
        let update = &data.updates;
        let percent = (update.fraction() * 100.).floor();
        let state = (update.step, update.failed, update.later, percent as u32);
        if self.shown == Some(state) {
            return;
        }
        self.shown = Some(state);
        let s = space();
        let (title, description, action) = match update.step {
            Step::Idle => (
                "Workplace",
                "Check for improvements to this app.",
                "Check for updates",
            ),
            Step::Found => (
                "Update available",
                "Faster file previews and clearer calendar reminders.",
                "Download",
            ),
            Step::Ready => (
                "Ready to install",
                "The download is complete. You can install it offline.",
                "Install now",
            ),
            Step::Current => (
                "Up to date",
                "No further updates are available.",
                "Check for updates",
            ),
            Step::Installing => ("Installing", "Applying the downloaded update.", ""),
            Step::Checking => ("Checking for updates", "Looking for improvements.", ""),
            Step::Downloading => (
                "Downloading",
                "You can leave this page and keep working.",
                "",
            ),
        };
        let mut content = Column::new().with_gap(s.s4);
        if update.failed {
            let title = if update.step == Step::Checking {
                "Check failed"
            } else {
                "Download interrupted"
            };
            content = content.push(SectionTitle::new(title)).push_sized(
                Notice::new(
                    "Connection lost",
                    "Reconnect and try again. Your progress is saved.",
                )
                .with_tone(Tone::Warning),
                rest(),
            );
        } else {
            content = content
                .push(SectionTitle::new(title))
                .push(Text::new(description));
        }
        if update.duration().is_some() {
            content = content
                .push_sized(ProgressBar::new(percent, 100.).with_label(title), rest())
                .push(Text::new(format!("{percent:.0}%")).tone(Tone::Neutral));
        } else if matches!(update.step, Step::Found | Step::Ready) {
            content = content.push(
                Text::new(format!("Download size  ·  {}", size(update.size))).tone(Tone::Neutral),
            );
        }
        if update.later {
            content = content.push(Text::new("Set aside for later."));
        }
        if update.failed || !action.is_empty() {
            self.action
                .borrow_mut()
                .set_label(if update.failed { "Try again" } else { action });
            let mut buttons = WrapRow::new().with_gap(s.s2).push(self.action.clone());
            if !update.later && matches!(update.step, Step::Found | Step::Ready) {
                buttons = buttons.push(self.later.clone());
            }
            content = content.push_sized(buttons, rest());
        }
        put(
            &self.state,
            content.push_sized(Rule::horizontal(), rest()).push(
                Text::new("This example simulates updates. Files on your device stay unchanged.")
                    .tone(Tone::Neutral),
            ),
        );
    }
}
