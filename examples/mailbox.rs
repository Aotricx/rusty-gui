//! Group selection and message reading. Pass --compact for a phone layout.
use rusty_gui::{platform::headless::HeadlessHost, prelude::*};

fn mailbox() -> WindowRoot<Column> {
    let mut selection = GroupSelection::default();
    selection.sync([
        GroupRow::group(0, true),
        GroupRow::leaf(1).at_depth(1),
        GroupRow::leaf(2).at_depth(1),
    ]);
    let choices =
        ["All messages", "Ada Lovelace", "Grace Hopper"].map(|name| shared(Checkbox::new(name)));
    let summary = shared(Text::new("No messages selected"));
    let mut page = Column::new().push(SectionTitle::new("Survey notes"));
    for choice in &choices {
        page = page.push(choice.clone());
    }
    page = page.push(summary.clone());
    WindowRoot::new(page).on_event(move |_, _| {
        let count = selection.selected_leaves().count();
        let all = choices[0].borrow().is_checked();
        if all != (count == 2) {
            selection.clear();
            if all {
                selection.select(&0, Modifiers::default());
            }
        } else if let Some(key) =
            (1..=2).find(|&i| choices[i].borrow().is_checked() != selection.is_selected(&i))
        {
            if selection.is_explicit(&0) {
                selection.select(&(3 - key), Modifiers::default());
            } else {
                selection.select(
                    &key,
                    Modifiers {
                        ctrl: true,
                        meta: true,
                        ..Default::default()
                    },
                );
            }
        } else {
            return;
        }
        for (i, c) in choices.iter().enumerate().skip(1) {
            c.borrow_mut().set_checked(selection.is_selected(&i));
        }
        let n = selection.selected_leaves().count();
        choices[0].borrow_mut().set_checked(n == 2);
        choices[0].borrow_mut().set_indeterminate(n == 1);
        summary.borrow_mut().set_text(match n {
            1 => "One message selected",
            2 => "Both messages selected",
            _ => "No messages selected",
        });
    })
}

fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args().collect();
    let has = |flag: &str| args.iter().any(|s| s == flag);
    let compact = has("--compact");
    let theme = if has("--light") {
        Theme::default_light()
    } else {
        Theme::default_dark()
    };
    let width = if compact { 320 } else { 580 };
    let height = 320;
    if let Some(i) = args.iter().position(|s| s == "--snapshot") {
        let file = args.get(i + 1).ok_or("Missing path")?;
        let mut host = HeadlessHost::new(mailbox(), theme, width, height, 2., compact);
        host.click_on("Ada Lovelace")?;
        let issues = host.audit();
        assert!(issues.is_empty(), "{issues:?}");
        return host
            .render_to_png(file)
            .map(|_| ())
            .map_err(|e| e.to_string());
    }
    run_window(
        WindowConfig::desktop("Mailbox", width, height, theme),
        mailbox(),
    )
}

#[test]
fn group_checkbox_accepts_touch_keyboard_and_assistive_presses() {
    use rusty_gui::input::{PointerInfo, PointerKind};
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for (compact, width) in [(false, 580), (true, 320), (true, 390)] {
            let mut host = HeadlessHost::new(mailbox(), theme.clone(), width, 600, 2., compact);
            let tree = host.accessibility_tree();
            let all = tree.find_by_name("All messages").unwrap();
            let pos = all.bounds.center();
            let button = MouseButton::Left;
            let modifiers = Modifiers::default();
            for ev in [
                Event::PointerDown {
                    pos,
                    button,
                    modifiers,
                },
                Event::PointerUp {
                    pos,
                    button,
                    modifiers,
                },
            ] {
                host.dispatch_pointer(&ev, PointerInfo::new(1, PointerKind::Touch));
            }
            assert!(
                host.accessibility_tree()
                    .find_by_name("Both messages selected")
                    .is_some()
            );
            host.press_key(Key::Character(' '));
            assert!(
                host.accessibility_tree()
                    .find_by_name("No messages selected")
                    .is_some()
            );
            host.click_on("Ada Lovelace").unwrap();
            host.perform_accessibility_action(all.id, &rusty_gui::AccessAction::Press);
            assert!(
                host.accessibility_tree()
                    .find_by_name("Both messages selected")
                    .is_some()
            );
            assert!(host.audit().is_empty());
        }
    }
}
