//! Shared photos and groups have one stable, descriptive identity.
use rusty_gui::{platform::headless::HeadlessHost, prelude::*, scene::ImageData};
use std::sync::Arc;

#[test]
fn late_photos_cannot_follow_a_reused_row() {
    let theme = Theme::default_dark();
    let image = Arc::new(ImageData::from_solid(120, 60, theme.palette.success));
    let mut host = HeadlessHost::new(
        Avatar::new("Ada Lovelace").with_image(image.clone()),
        theme,
        160,
        160,
        2.,
        false,
    );
    let before = host.layout().bounds;
    let old = host.widget.image_key();
    host.widget.set_identity("Grace Hopper");
    let initials = host.render().data;
    assert!(!host.widget.set_image_for(old, Some(image.clone())));
    assert_eq!(host.render().data, initials);
    host.widget.set_image(Some(Arc::new(ImageData::from_solid(
        0,
        0,
        host.theme.palette.bg,
    ))));
    assert_eq!(host.render().data, initials);
    let key = host.widget.image_key();
    assert!(host.widget.set_image_for(key, Some(image)));
    assert_eq!(host.layout().bounds, before);
    assert_ne!(host.render().data, initials);
}

#[test]
fn a_landscape_image_is_cropped_to_a_circle() {
    let theme = Theme::default_light();
    let mut rgba = Vec::new();
    for _ in 0..40 {
        for x in 0..120 {
            let color = if (40..80).contains(&x) {
                theme.palette.success
            } else {
                theme.palette.danger
            };
            rgba.extend([color.r, color.g, color.b, color.a]);
        }
    }
    let face = Avatar::new("").with_image(Arc::new(ImageData::new(120, 40, rgba).unwrap()));
    let mut h = HeadlessHost::new(face, theme, 160, 160, 2., false);
    let r = h.layout().bounds;
    let pixels = h.render();
    assert_eq!(
        pixels.pixel(((r.x + 4.) * 2.) as u32, (r.center().y * 2.) as u32),
        h.theme.palette.success
    );
    assert_eq!(
        pixels.pixel((r.x * 2.) as u32, (r.y * 2.) as u32),
        h.theme.palette.bg
    );
}

#[test]
fn status_and_overlapping_members_are_named_without_extra_stops() {
    for theme in [Theme::default_light(), Theme::default_dark()] {
        for (compact, width) in [(false, 480), (true, 320), (true, 390)] {
            let pair = AvatarPair::new(Avatar::new("Ada Lovelace"), Avatar::new("Grace Hopper"))
                .with_size(AvatarSize::Lg)
                .with_label("Survey team");
            let next = shared(Button::new("Continue"));
            let page = Column::new()
                .push(
                    Avatar::new("Ada")
                        .with_status(AvatarStatus::Busy)
                        .with_status_label("In a meeting"),
                )
                .push(pair)
                .push(next.clone());
            let mut host = HeadlessHost::new(page, theme.clone(), width, 300, 2., compact);
            let tree = host.accessibility_tree();
            let group = tree.find_by_name("Survey team").unwrap();
            assert!(group.children.is_empty() && !group.interactive);
            assert!(
                group.bounds.width > group.bounds.height
                    && group.bounds.width < 2. * group.bounds.height
            );
            assert!(tree.iter().any(|node| node.label.contains("In a meeting")));
            assert!(host.audit().is_empty());
            host.press_key(Key::Tab);
            host.press_key(Key::Enter);
            assert!(next.borrow_mut().was_clicked());
            assert!(host.accessibility_tree().find_by_name("Continue").is_some());
        }
    }
}

#[test]
fn a_face_opens_a_menu_beside_it_and_a_sheet_on_a_phone() {
    let button = shared(
        IconButton::new(IconName::Person, "Your account")
            .with_variant(IconButtonVariant::Ghost)
            .with_avatar(Avatar::new("Ada Lovelace").with_status(AvatarStatus::Busy)),
    );
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            let mut bar = Row::new();
            bar = bar.push(button.clone());
            let root = WindowRoot::new(Column::new().push(bar)).with_margin(8.);
            let (w, h) = if compact { (390, 700) } else { (900, 600) };
            let mut host = HeadlessHost::new(root, theme.clone(), w, h, 2., compact)
                .with_padding(Insets::ZERO);
            host.layout();
            host.click_on("Your account").unwrap();
            assert!(button.borrow_mut().was_clicked());
            assert!(
                host.accessibility_tree()
                    .iter()
                    .any(|n| n.label.contains("Busy"))
            );
            let face = button.borrow().bounds();
            let menu = Dialog::new("Ada Lovelace")
                .with_size(DialogSize::Sm)
                .with_content(List::new(vec![ListRowItem::new("help", "Help")]), None)
                .beside(face);
            host.widget.show("menu", menu);
            host.dispatch(&Event::Wake);
            for _ in 0..30 {
                host.step_tick(16.);
            }
            let tree = host.accessibility_tree();
            let dialog = tree
                .iter()
                .find(|n| n.access_role == AccessRole::Dialog)
                .unwrap();
            let r = dialog.bounds;
            if compact {
                assert_eq!((r.x, r.right(), r.bottom()), (0., 390., 700.));
            } else {
                assert!(r.x >= face.right() && r.x < face.right() + 16. && r.y < 16.);
            }
            assert!(host.audit().is_empty(), "{:#?}", host.audit());
        }
    }
}
