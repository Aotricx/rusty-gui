//! A home screen of cards that a person arranges, and that looks the same at the next start.
//!
//!   cargo run --release --example home_screen
//!   cargo run --example home_screen -- --snapshot home.png --light --compact --arrange
//!
//! Press Arrange, or hold a card with a finger. Pull a card to another place, or its corner to
//! make it small, medium or large. Its button takes it off, and the cards below come in with a
//! press. The keyboard does the same: arrow keys, Space, plus, minus and Delete.
use rusty_gui::{
    platform::{headless::HeadlessHost, saved},
    prelude::*,
};

#[allow(dead_code)] // The gallery shows more of these cards.
#[path = "gallery/glance.rs"]
mod glance;
use glance::board::Home;

/// The page scrolls, the bar below it stays.
fn window(home: Home) -> WindowRoot<Column> {
    let s = Theme::default_dark().spacing;
    let across = Sizing::shrink().with_width(Length::Fill);
    let page = Column::new()
        .with_gap(s.s5)
        .push_sized(home.title(), across)
        .push_sized(home.board.clone(), across);
    let widest = s.s8 * 34.;
    let page = Container::new(page)
        .with_padding(Insets::all(s.s4))
        .with_max_width(widest);
    let bar = Container::new(home.bar())
        .with_padding(Insets::symmetric(s.s4, s.s3))
        .with_max_width(widest)
        .with_fill();
    let view = Column::new()
        .with_gap(0.)
        .push_sized(Scrollable::new(page), Sizing::fill())
        .push_sized(Rule::horizontal(), across)
        .push_sized(bar, across);
    let mut home = home;
    WindowRoot::new(view)
        .with_margin(s.s0_5)
        .on_event(move |_, _| home.react())
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().collect();
    let has = |name: &str| args.iter().any(|arg| arg == name);
    let theme = if has("--light") {
        Theme::default_light()
    } else {
        Theme::default_dark()
    };
    let Some(at) = args.iter().position(|arg| arg == "--snapshot") else {
        let before = saved::read("home-screen", "cards");
        let home = Home::new(before.as_deref(), |cards| {
            if let Err(error) = saved::write("home-screen", "cards", cards) {
                eprintln!("The cards could not be saved: {error}");
            }
        });
        return run_window(
            WindowConfig::desktop("Home screen", 800, 820, theme),
            window(home),
        );
    };
    let file = args.get(at + 1).ok_or("--snapshot needs a file name")?;
    let home = Home::new(None, |_| ());
    home.board.borrow_mut().set_editing(has("--arrange"));
    let compact = has("--compact");
    let (wide, high) = if compact { (390, 844) } else { (800, 820) };
    let mut host = HeadlessHost::new(window(home), theme, wide, high, 2., compact);
    host.dispatch(&Event::Wake);
    for _ in 0..80 {
        host.step_tick(16.);
    }
    let findings = host.audit();
    assert!(findings.is_empty(), "{findings:#?}");
    let saved = host.render_to_png(file);
    saved.map(|_| ()).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell, rc::Rc};

    type Kept = Rc<RefCell<Option<String>>>;
    /// Starts the app with what was kept before, as on another day.
    fn start(kept: &Kept, compact: bool, theme: Theme) -> HeadlessHost<WindowRoot<Column>> {
        let before = kept.borrow().clone();
        let kept = kept.clone();
        let home = Home::new(before.as_deref(), move |cards| {
            *kept.borrow_mut() = Some(cards.into());
        });
        let (wide, high) = if compact { (390, 844) } else { (800, 820) };
        HeadlessHost::new(window(home), theme, wide, high, 1., compact)
    }
    fn shows(host: &mut HeadlessHost<WindowRoot<Column>>, name: &str) -> bool {
        host.layout();
        host.accessibility_tree().find_by_name(name).is_some()
    }

    #[test]
    fn a_card_is_added_moved_removed_and_stays_so_at_the_next_start() {
        for compact in [false, true] {
            let kept = Kept::default();
            let mut host = start(&kept, compact, Theme::default_light());
            assert!(!shows(&mut host, "Add Compass"));
            host.click_on("Arrange").unwrap();
            assert!(shows(&mut host, "Undo"));
            host.click_on("Remove Weather").unwrap();
            let lines = kept.borrow().clone().expect("kept");
            assert!(lines.starts_with("small alarm\nsmall lamp\nlarge way"));

            // Another day.
            let mut host = start(&kept, compact, Theme::default_light());
            host.click_on("Arrange").unwrap();
            assert!(shows(&mut host, "Add Weather"));
            assert!(!shows(&mut host, "Remove Weather"));
            host.click_on("Remove Alarm").unwrap();
            host.click_on("Undo").unwrap();
            assert_eq!(kept.borrow().as_deref(), Some(lines.as_str()));
            host.click_on("Redo").unwrap();
            assert!(
                !kept
                    .borrow()
                    .as_deref()
                    .unwrap_or_default()
                    .contains("alarm")
            );
            host.click_on("Done").unwrap();
            assert!(!shows(&mut host, "Undo") && shows(&mut host, "Arrange"));
        }
    }

    #[test]
    fn it_passes_the_audit_in_both_themes_and_sizes() {
        for theme in [Theme::default_dark(), Theme::default_light()] {
            for compact in [false, true] {
                let mut host = start(&Kept::default(), compact, theme.clone());
                let found = host.audit();
                assert!(found.is_empty(), "{found:#?}");
                host.click_on("Arrange").unwrap();
                let found = host.audit();
                assert!(found.is_empty(), "{found:#?}");
            }
        }
    }
}
