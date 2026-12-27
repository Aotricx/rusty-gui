//! A home screen that a person arranges: cards on a [`GlanceBoard`] and a bar with one button.
//! The example `home_screen` opens it as an app, the gallery shows it as a sample.
use super::{free, home, time, travel};
use rusty_gui::{AccessAction, prelude::*};
use std::time::Duration;

const fn minutes(m: u64, s: u64) -> Duration {
    Duration::from_secs(m * 60 + s)
}

/// The cards somebody can have, some of them put away at first. No size is given to a card
/// itself, so that it follows the place it gets.
pub fn cards() -> Vec<BoardCard> {
    use GlanceSize::{Large, Small};
    let alarm = NextAlarm::new(420, minutes(432, 0))
        .named("Work days")
        .with_bedtime(1380);
    let song = PlayingTrack::new("Low Tide", "Paper Harbour").with_length(minutes(3, 55));
    let goals = ActivityRings::new([
        ActivityGoal::new("Move", 412., 520.).with_unit("kcal"),
        ActivityGoal::new("Exercise", 21., 30.).with_unit("min"),
        ActivityGoal::new("Outside", 55., 90.).with_unit("min"),
    ]);
    let timers = TimerCard::new([
        NamedTimer::new("Pasta", minutes(10, 0)).with_left(minutes(4, 32)),
        NamedTimer::new("Dough", minutes(45, 0)).with_left(minutes(31, 8)),
    ]);
    let hall = Thermostat::new("Living room", 22.5)
        .with_now(19.5)
        .with_activity(ClimateActivity::Heating);
    let water = WaterDay::new(2000.).with_drinks([(8 * 60, 300.), (11 * 60, 500.)]);
    let steps = StepsToday::new(10_000).with_hours(6, [120, 640, 1480, 310, 190, 260, 1720]);
    let recipes = [("Espresso", 36.), ("Lungo", 60.)].map(|(n, grams)| ShotRecipe::new(n, grams));
    let coffee = EspressoShot::new("Coffee bar", recipes)
        .with_stage(EspressoStage::Ready)
        .with_water("93°");
    vec![
        BoardCard::new("weather", "Weather", travel::weather(16)),
        BoardCard::new("alarm", "Alarm", AlarmCard::new(alarm)).with_size(Small),
        BoardCard::new("lamp", "Lamp", RoomLight::new("Dining table", 75.)).with_size(Small),
        BoardCard::new("way", "Directions", travel::navigation()).with_size(Large),
        BoardCard::new("music", "Music", NowPlaying::new(song)),
        BoardCard::new("heating", "Heating", hall).with_size(Small),
        BoardCard::new("goals", "Goals of the day", goals).with_size(Small),
        BoardCard::new("flight", "Flight", travel::flight()).put_away(),
        BoardCard::new("hours", "Friends and time", time::places()).put_away(),
        BoardCard::new("timers", "Timers", timers).put_away(),
        BoardCard::new("compass", "Compass", travel::compass()).put_away(),
        BoardCard::new("water", "Water", water).put_away(),
        BoardCard::new("steps", "Steps", steps).put_away(),
        BoardCard::new("robot", "Robot vacuum", home::robot(VacuumStage::Docked)).put_away(),
        BoardCard::new("coffee", "Coffee", coffee).put_away(),
        BoardCard::new("plants", "Plants", free::pots()).put_away(),
        BoardCard::new("sky", "Sky tonight", free::night(21 * 60 + 10)).put_away(),
    ]
}

/// What the app knows and what a person can press.
pub struct Home {
    pub board: Shared<GlanceBoard>,
    words: Shared<Text>,
    arrange: Shared<Button>,
    undo: Shared<IconButton>,
    redo: Shared<IconButton>,
    steps: Shared<Pages>,
    keep: Box<dyn FnMut(&str)>,
}
impl Home {
    /// Begins as `saved` tells, and hands every new arrangement to `keep` as text.
    pub fn new(saved: Option<&str>, keep: impl FnMut(&str) + 'static) -> Self {
        let mut board = GlanceBoard::new(cards());
        if let Some(saved) = saved {
            let places: Vec<_> = saved.lines().filter_map(|l| l.parse().ok()).collect();
            board.arrange(&places);
        }
        let undo = shared(IconButton::new(IconName::Undo, "Undo"));
        let redo = shared(IconButton::new(IconName::Redo, "Redo"));
        // Two buttons that only show while the board is arranged.
        let both = Row::new().push(undo.clone()).push(redo.clone());
        let steps = Pages::new()
            .push("rest", Space::fixed(0., 0.))
            .push("arrange", both);
        let home = Self {
            board: shared(board),
            words: shared(Text::new("")),
            arrange: shared(Button::new("")),
            undo,
            redo,
            steps: shared(steps),
            keep: Box::new(keep),
        };
        home.show();
        home
    }
    /// The line above the cards.
    pub fn title(&self) -> Column {
        Column::new()
            .with_gap(Theme::default_dark().spacing.s1)
            .push(SectionTitle::new("Today"))
            .push(self.words.clone())
    }
    /// The main button, in reach of a thumb at the lower edge of a phone.
    pub fn bar(&self) -> Row {
        Row::new()
            .with_align(Alignment::Center)
            .push_sized(self.steps.clone(), Sizing::shrink())
            .push_sized(
                Space::fixed(0., 0.),
                Sizing::shrink().with_width(Length::Fill),
            )
            .push_sized(self.arrange.clone(), Sizing::shrink())
    }
    /// Asks the widgets what happened. Runs after each event.
    pub fn react(&mut self) {
        {
            let mut board = self.board.borrow_mut();
            if self.arrange.borrow_mut().was_clicked() {
                let editing = board.is_editing();
                board.set_editing(!editing);
            }
            if self.undo.borrow_mut().was_clicked() {
                board.undo();
            }
            if self.redo.borrow_mut().was_clicked() {
                board.redo();
            }
            let mut changed = false;
            while board.take_change().is_some() {
                changed = true;
            }
            if changed {
                let places = board.arrangement();
                let lines: Vec<_> = places.iter().map(ToString::to_string).collect();
                (self.keep)(&lines.join("\n"));
            }
        }
        self.show();
    }
    /// The board can also begin by itself, when a finger holds a card, and end with Escape.
    fn show(&self) {
        let board = self.board.borrow();
        let editing = board.is_editing();
        let (words, name, look, steps) = if editing {
            let words = "Pull a card, or its corner.";
            (words, "Done", ButtonVariant::Primary, "arrange")
        } else {
            let words = "Your day on one page.";
            (words, "Arrange", ButtonVariant::Secondary, "rest")
        };
        self.words.borrow_mut().set_text(words);
        let mut arrange = self.arrange.borrow_mut();
        arrange.set_label(name);
        arrange.set_variant(look);
        self.steps.borrow_mut().show(steps);
        self.undo.borrow_mut().set_disabled(!board.can_undo());
        self.redo.borrow_mut().set_disabled(!board.can_redo());
    }
}

/// The same inside a page that scrolls already, as in the gallery.
pub struct Sample {
    home: Home,
    view: Column,
}
#[allow(dead_code)]
impl Sample {
    pub fn new() -> Self {
        let home = Home::new(None, |_| ());
        let across = Sizing::shrink().with_width(Length::Fill);
        let view = Column::new()
            .with_gap(Theme::default_dark().spacing.s4)
            .push_sized(home.title(), across)
            .push_sized(home.bar(), across)
            .push_sized(home.board.clone(), across);
        Self { home, view }
    }
}
impl Widget for Sample {
    fn id(&self) -> WidgetId {
        self.view.id()
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        self.view.measure(c, ctx)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.view.layout(r, ctx)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        self.view.paint(c, ctx);
    }
    fn wants_tick(&self) -> bool {
        self.view.wants_tick()
    }
    fn tick_interval_ms(&self) -> Option<f32> {
        self.view.tick_interval_ms()
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let response = self.view.handle_event(e, ctx);
        self.home.react();
        response
    }
    fn handle_accessibility_action(
        &mut self,
        id: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        let response = self.view.handle_accessibility_action(id, action, ctx);
        self.home.react();
        response
    }
}
