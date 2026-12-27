//! Shared, local sample content for the workspace pages.
use super::*;

pub(super) const NAMES: [&str; 4] = ["coast.png", "survey.md", "depths.csv", "tides.rs"];
fn coast(t: &Theme) -> Image {
    Image::new(coastline(t).into()).with_alt("Sun over a coastal inlet")
}

/// A coastline, rolling headlands and reflected sun.
fn coastline(t: &Theme) -> scene::ImageData {
    let (w, h) = (720, 320);
    let p = &t.palette;
    let mut pixels = Vec::with_capacity(w * h * 4);
    let (sky, water, sand, land) = (
        data_color(t, 3),
        data_color(t, 0),
        data_color(t, 2),
        data_color(t, 5),
    );
    let sun = p.text.mix(sand, 0.6);
    let (near, front, beach) = (
        land.mix(p.bg, 0.34),
        land.mix(p.bg, 0.68),
        sand.mix(p.bg, 0.37),
    );
    // Where the three shores begin depends on the column.
    let columns: Vec<(f32, [f32; 3])> = (0..w)
        .map(|i| {
            let x = i as f32 / w as f32;
            let shores = [
                0.31 + x * 0.43 + (x * 14.).sin() * 0.055,
                0.57 + x * 0.42 + (x * 9.).cos() * 0.07,
                0.67 + (1. - x) * 0.96 + (x * 17.).sin() * 0.038,
            ];
            (x, shores)
        })
        .collect();
    for j in 0..h {
        let y = j as f32 / h as f32;
        let row = if y > 0.52 {
            water.mix(p.bg, (y - 0.5) * 1.3)
        } else {
            sky.mix(sand, y * 1.7)
        };
        for &(x, shores) in &columns {
            let mut color = row;
            if y <= 0.52 && ((x - 0.68) * 2.25).powi(2) + (y - 0.37).powi(2) < 0.009 {
                color = sun
            }
            if y > shores[0] && y < 0.65 - x * 0.14 {
                color = near
            }
            if y > shores[1] {
                color = front
            }
            if y > shores[2] {
                color = beach
            }
            pixels.extend_from_slice(&[color.r, color.g, color.b, color.a]);
        }
    }
    scene::ImageData::new(w as u32, h as u32, pixels)
        .unwrap_or_else(|| scene::ImageData::from_solid(1, 1, water))
}

pub(super) fn cards(t: &Theme) -> [ArtifactCard; 4] {
    let s = t.spacing;
    [
        ArtifactCard::image(NAMES[0],coast(t)),
        ArtifactCard::markdown(NAMES[1],"## Field notes\n\nCollected **84 observations** along the north shore.\n\n- Check tide windows\n- Share the final map"),
        ArtifactCard::table(NAMES[2],vec![TableColumn::new("site","Station"),TableColumn::new("depth","Depth").with_align(ColumnAlign::End)],["North pier","Inlet","Lagoon"].into_iter().zip(["4.2 m","8.5 m","2.6 m"]).map(|(name,depth)|TableRow::new(name,vec![name.into(),depth.into()])).collect()),
        ArtifactCard::code(NAMES[3],markdown::Language::Rust,"fn main() {\n    let m = 4.2;\n    println!(\"{m} m\");\n}"),
    ].map(|v|v.with_preview_height(s.s8*6.))
}

pub(super) fn mail() -> EmailView {
    EmailView::html("North shore survey","Ada Pierce  <ada@example.com>",r#"
    <p>Hi team,</p>
    <p>The new map is ready for <strong>Thursday’s field review</strong>. Please check the inlet depths before we head out.</p>
    <ul><li>Meet at the north pier at 09:30.</li><li>Bring last week’s notes and a tide chart.</li></ul>
    <p><a href="https://example.com/survey">Read the survey brief</a></p>
    <p>Thanks,<br>Ada</p>"#)
    .with_sent_at("Jun 17, 08:40").with_recipients("Field team","Kai").with_quote("Kai wrote — Can we include the new depth readings?").with_attachment(NAMES[0]).with_attachment(NAMES[2])
}
pub(super) fn meetings(day: SimpleDate) -> Vec<Meeting> {
    [
        ("one", "Field review", 0, 570, 630, "Teams meeting"),
        ("two", "Mapping check-in", 0, 615, 645, "Map room"),
        ("three", "Tide window", 0, 840, 900, "North pier"),
        ("four", "Weekly planning", -3, 540, 570, "Teams meeting"),
        ("five", "Share survey results", 1, 780, 840, "Teams meeting"),
    ]
    .into_iter()
    .filter_map(|(id, title, offset, start, end, location)| {
        let event = Meeting::new(id, title, day.add_days(offset), start, end)?
            .with_location(location)
            .with_attendees(["Ada Pierce", "Kai Lee", "Morgan Reed"]);
        Some(if location == "Teams meeting" {
            event.online()
        } else {
            event
        })
    })
    .collect()
}
pub(super) fn permission() -> Confirmation {
    Confirmation::new(
        "Share field notes?",
        "Allow the survey team to read the attached files.",
    )
    .with_tool("Field notes")
    .with_always_allowed(false)
}

pub(super) fn models() -> ModelPicker {
    let mut picker = ModelPicker::new(vec![
        ModelRoute::new("atlas", "Atlas", "pro", "Atlas Pro")
            .effort("low", "Low", "Quick answers")
            .effort("medium", "Medium", "Everyday tasks")
            .effort("high", "High", "Detailed analysis")
            .default_effort("medium"),
        ModelRoute::new("atlas", "Atlas", "mini", "Atlas Mini"),
        ModelRoute::new("lumen", "Lumen", "pro", "Lumen Pro")
            .effort("standard", "Standard", "Routine work")
            .effort("deep", "Deep", "Complex problems"),
        ModelRoute::new("lumen", "Lumen", "flash", "Lumen Flash"),
        ModelRoute::new("local", "On device", "swift", "Swift"),
    ]);
    picker.set_selection("atlas", "pro", "medium");
    picker
}

pub(super) fn composers() -> Page {
    [
        vec![
            panel(
                "Formatting",
                vec![single(
                    rusty_gui::FormatBar::new([
                        rusty_gui::FormatCommand::Toggle(rusty_gui::richtext::Mark::Bold),
                        rusty_gui::FormatCommand::Toggle(rusty_gui::richtext::Mark::Italic),
                        rusty_gui::FormatCommand::Block(rusty_gui::richtext::BlockKind::Quote),
                        rusty_gui::FormatCommand::Clear(rusty_gui::richtext::ClearScope::All),
                    ])
                    .with_editor(
                        rusty_gui::RichTextEditor::new()
                            .with_markdown("Select a **word** and choose a style."),
                    ),
                )],
            ),
            panel(
                "",
                vec![
                    single(SectionTitle::new("Workspace")),
                    full(linked!(drafts[0])),
                ],
            ),
            panel(
                "",
                vec![
                    single(SectionTitle::new("Model and effort")),
                    flow(vec![linked!(model)]),
                ],
            ),
            panel(
                "",
                vec![
                    single(SectionTitle::new("Command")),
                    full(linked!(drafts[1])),
                ],
            ),
            panel(
                "",
                vec![
                    single(SectionTitle::new("Minimal")),
                    full(linked!(drafts[2])),
                ],
            ),
            panel("", vec![flow(vec![linked!(permission), linked!(feedback)])]),
        ],
        vec![],
    ]
}
pub(super) fn files() -> Page {
    [
        vec![
            panel("", vec![full(linked!(files[0]))]),
            panel("", vec![full(linked!(files[1]))]),
            panel("", vec![flow(vec![linked!(file_status)])]),
        ],
        vec![
            panel("", vec![full(linked!(files[2]))]),
            panel("", vec![full(linked!(files[3]))]),
        ],
    ]
}
pub(super) fn calendar() -> Page {
    [
        vec![
            panel(
                "",
                vec![
                    single(SectionTitle::new("Choose a date")),
                    full(linked!(month)),
                ],
            ),
            panel("", vec![flow(vec![linked!(today), linked!(sample_day)])]),
            panel("", vec![single(schedule::month())]),
            panel(
                "",
                vec![
                    single(SectionTitle::new("Find a time")),
                    single(schedule::time()),
                    single(schedule::guests()),
                    full(linked!(availability)),
                ],
            ),
        ],
        vec![panel(
            "",
            vec![
                single(SectionTitle::new("Schedule")),
                full(linked!(agenda)),
                single(schedule::grid()),
                flow(vec![linked!(meeting_status)]),
            ],
        )],
    ]
}
pub(super) fn email(theme: &Theme) -> Page {
    let preview = workbench::Live::new(document::sample(theme), |frame, _| {
        let mut changed = false;
        while let Some(input) = frame.take_input() {
            if matches!(
                input.event,
                Event::PointerDown { .. }
                    | Event::KeyDown {
                        key: Key::Escape | Key::Enter,
                        ..
                    }
            ) {
                frame.set_selection(None);
                changed = true;
            }
        }
        changed
    });
    [
        vec![
            panel(
                "",
                vec![full(linked!(mail)), flow(vec![linked!(mail_status)])],
            ),
            panel("", vec![full(linked!(drafts[3]))]),
            panel(
                "Folders",
                vec![single(NavigationTree::new([
                    NavigationNode::new("account", "Research").branch(true),
                    NavigationNode::new("inbox", "Inbox")
                        .at_depth(1)
                        .with_unread(3),
                    NavigationNode::new("archive", "Archive").at_depth(1),
                ]))],
            ),
            panel(
                "Recipients",
                vec![single(
                    MessageEnvelope::new("ada", "Ada Lovelace", "Field notes")
                        .with_avatar(Avatar::new("Ada Lovelace"))
                        .with_timestamp("10:30")
                        .with_origin("Research")
                        .with_unread(true)
                        .with_fields([DeliveryField::new("To", ["Grace Hopper", "Mary Jackson"])]),
                )],
            ),
            panel("Document preview", vec![single(preview)]),
        ],
        vec![],
    ]
}

// Keep one review per thread, including disclosure and completion state.
pub(super) fn reviews() -> [ChangeReview; 5] {
    use ReviewLine::{Added, Removed};
    let edit = |path: &str, old: &str, new: &str| {
        ReviewFile::new(path, vec![Removed(old.into()), Added(new.into())]).with_expanded(true)
    };
    [
        change_review::sample(),
        ChangeReview::new(vec![edit(
            "src/places.rs",
            "pins.sort();",
            "pins.sort_by_key(|pin| pin.title());",
        )]),
        ChangeReview::new(vec![]),
        ChangeReview::new(
            ["map", "pin", "trail", "route", "lake", "compass"]
                .into_iter()
                .enumerate()
                .map(|(i, icon)| {
                    ReviewFile::new(
                        format!("icons/{icon}.svg"),
                        vec![Added(format!("<title>{icon}</title>"))],
                    )
                    .with_expanded(i == 0)
                })
                .collect(),
        ),
        ChangeReview::new(vec![
            edit(
                "src/labels.rs",
                "let ink = theme.palette.muted;",
                "let ink = theme.palette.text;",
            ),
            edit(
                "tests/contrast.rs",
                "assert!(ratio >= 3.0);",
                "assert!(ratio >= 4.5);",
            ),
        ]),
    ]
}
