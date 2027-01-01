//! Interactive gallery. Run with --section and a name of `gallery/sections.rs` (themes, controls, data, agents…), --light and/or --snapshot FILE.
use rusty_gui::{platform::headless::HeadlessHost, *};
use std::{cell::RefCell, rc::Rc};

#[path = "agent_pointer.rs"]
mod agent_pointer;
#[path = "agent_runs.rs"]
mod agent_runs;
#[path = "change_review.rs"]
mod change_review;
#[path = "gallery/conflict_choices.rs"]
mod conflict_choices;
#[path = "gallery/file_collection.rs"]
mod file_collection;
#[path = "gallery/form_modal.rs"]
mod form_modal;
#[path = "gallery/log_view.rs"]
mod log_view;
#[path = "gallery/matrix_view.rs"]
mod matrix_view;
#[path = "common/plate.rs"]
mod plate;
#[path = "common/responsive.rs"]
mod responsive;
fn scene_sample() -> Box<dyn Widget> {
    Box::new(plate::sample(false))
}
const SCENE_SAMPLE: &[Sample] = &[("scene3d", scene_sample)];
#[path = "gallery/theme_tile.rs"]
mod theme_tile;
#[path = "thread_sidebar.rs"]
mod thread_sidebar;

const WIDTH: u32 = 1200;
const HEIGHT: u32 = 840;
#[path = "gallery/schedule.rs"]
mod schedule;
#[path = "gallery/sections.rs"]
pub(crate) mod sections;
#[cfg(target_arch = "wasm32")]
#[path = "gallery/web.rs"]
mod web;
use glance::holds;
pub(crate) use sections::SECTIONS;
// These are shared with the examples of the same names.
#[path = "gallery/agents.rs"]
pub(crate) mod agents;
#[path = "gallery/charts.rs"]
pub(crate) mod charts;
#[path = "gallery/craft.rs"]
pub(crate) mod craft;
#[path = "gallery/day.rs"]
pub(crate) mod day;
#[path = "gallery/desks.rs"]
pub(crate) mod desks;
#[path = "gallery/document.rs"]
mod document;
#[path = "gallery/fields.rs"]
pub(crate) mod fields;
#[path = "gallery/figures.rs"]
pub(crate) mod figures;
#[path = "gallery/glance.rs"]
pub(crate) mod glance;
#[path = "gallery/guides.rs"]
pub(crate) mod guides;
#[path = "gallery/messages.rs"]
mod messages;
#[path = "gallery/parts.rs"]
pub(crate) mod parts;
#[path = "gallery/scenes.rs"]
pub(crate) mod scenes;
#[path = "gallery/sound.rs"]
mod sound;
#[path = "gallery/stage.rs"]
mod stage;
#[path = "studio.rs"]
pub(crate) mod studio;
#[path = "gallery/voice.rs"]
pub(crate) mod voice;

type Layers = Rc<RefCell<LayerStack>>;
/// A widget to show, and its name.
type Sample = (&'static str, fn() -> Box<dyn Widget>);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Navigation {
    Sideways,
    Full,
    Short(usize),
}

impl Navigation {
    fn fit(width: f32, ctx: &UiContext<'_>) -> Self {
        let t = ctx.theme;
        let s = t.spacing;
        if ctx.compact {
            return Self::Sideways;
        }
        let (size, gap) = (t.type_scale.copy, s.s1);
        // Account for both Tabs and Caption insets. A wider system font may
        // require shorter captions but still have room for one row.
        let measure = |text: &str| {
            font::measure_text(text, size, FontWeight::Medium).width + 2. * (s.s1 + s.s0_5)
        };
        let slot = |columns: usize, margin: f32| (width - 2. * margin + gap) / columns as f32 - gap;
        let single = slot(SECTIONS.len(), s.s8);
        // Tabs shares spare width with long names when the entire set fits.
        let all: f32 = SECTIONS
            .iter()
            .map(|&(_, full, _)| {
                (font::measure_text(full, size, FontWeight::Medium).width + 2. * s.s3)
                    .max(ctx.control_height())
                    + gap
            })
            .sum();
        if all - gap <= width - 2. * s.s8
            || SECTIONS.iter().all(|&(_, full, _)| measure(full) <= single)
        {
            return Self::Full;
        }
        let narrow = SECTIONS
            .iter()
            .map(|&(_, _, short)| measure(short))
            .fold(0., f32::max);
        let fit = ((width - 2. * s.s3 + gap) / (narrow + gap)) as usize;
        let two_rows = SECTIONS.len().div_ceil(2);
        if narrow <= single {
            Self::Short(SECTIONS.len())
        } else if fit >= two_rows {
            Self::Short(two_rows)
        } else {
            Self::Sideways
        }
    }

    fn columns(self) -> usize {
        match self {
            Self::Full | Self::Sideways => SECTIONS.len(),
            Self::Short(columns) => columns,
        }
    }

    fn tabs(self, section: &str) -> Tabs {
        let tabs = Tabs::new(
            SECTIONS
                .iter()
                .map(|&(id, full, short)| {
                    TabItem::new(
                        id,
                        if matches!(self, Self::Short(_)) {
                            short
                        } else {
                            full
                        },
                    )
                })
                .collect(),
        )
        .with_columns(self.columns())
        .with_selected(section)
        .with_label("Gallery sections");
        if self == Self::Sideways {
            tabs.with_sideways_scroll()
        } else {
            tabs
        }
    }
}

fn primary(name: &str) -> Button {
    Button::new(name).with_variant(ButtonVariant::Primary)
}
fn mode_button(mode: ThemeMode) -> Button {
    Button::new(if mode == ThemeMode::Dark {
        "Light mode"
    } else {
        "Dark mode"
    })
}

fn project_table() -> Table {
    let mut table = Table::new(
        vec![
            TableColumn::new("name", "Project")
                .with_sortable(true)
                .with_width_fraction(1.4),
            TableColumn::new("stage", "Stage").with_sortable(true),
            TableColumn::new("count", "Files")
                .with_align(ColumnAlign::End)
                .with_sortable(true),
        ],
        [
            ("Tide charts", "Review", "32"),
            ("Atlas", "Draft", "18"),
            ("Field notes", "Ready", "64"),
            ("Reef maps", "Draft", "24"),
            ("Habitats", "Review", "12"),
        ]
        .into_iter()
        .map(|(name, stage, count)| {
            TableRow::new(name, vec![name.into(), stage.into(), count.into()])
        })
        .collect(),
    )
    .with_label("Projects");
    table.set_cell_hint("Atlas", "count", "18 drafts", Tone::Neutral);
    table
}

fn rail(running: bool) -> ActivityRail {
    use ActivityState::*;
    ActivityRail::new(vec![
        ActivityStep::new(1, "Read", "coast.csv", Done)
            .with_fold_key("files")
            .with_detail("84 observations"),
        ActivityStep::new(2, "Read", "islands.csv", Done)
            .with_fold_key("files")
            .with_detail("16 observations"),
        ActivityStep::new(3, "Check", "coordinates", Done)
            .with_detail("All points are within the survey area."),
        ActivityStep::new(
            4,
            if running { "Draw" } else { "Stopped" },
            "contours",
            if running { Working } else { Idle },
        )
        .with_detail("Rendering elevation bands."),
    ])
    .with_footer("1m 24s", 3240, "$0.08")
    .with_active(running)
}
fn agent(running: bool) -> AgentCard {
    AgentCard::new(
        "Map builder",
        if running {
            ActivityState::Working
        } else {
            ActivityState::Idle
        },
    )
    .with_activity(if running {
        "Tracing the shoreline"
    } else {
        "Select to restart"
    })
    .with_progress(68)
    .with_elapsed("1m 24s")
}
fn parts(t: &Theme) -> Meter {
    Meter::new(1.)
        .with_label("Storage")
        .with_value("84 GB")
        .with_parts(
            [0.4, 0.28, 0.16]
                .into_iter()
                .enumerate()
                .map(|(i, fraction)| MeterPart {
                    fraction,
                    color: data_color(t, i),
                })
                .collect(),
        )
}

// Controls with connections to other samples have typed storage. Standalone
// examples live directly in their row. Both keep their state across page changes.
pub(crate) struct Samples {
    /// The sample that takes the whole window.
    whole: Option<WidgetId>,
    threads: ThreadSidebar,
    reviews: [ChangeReview; 5],
    review_index: usize,
    pub(crate) selector: ThemeSelector,
    shelf: Tabs,
    pub(crate) picker: ColorPicker,
    drafts: [Composer; 4],
    model: ModelPicker,
    feedback: Badge,
    permission: AdaptivePanel<Confirmation>,
    files: [ArtifactCard; 4],
    file_status: Badge,
    next_file: usize,
    mail: EmailView,
    mail_status: Badge,
    month: Calendar,
    today: Button,
    sample_day: Button,
    agenda: Agenda,
    availability: Availability,
    meeting_status: Badge,
    preview: ProgressBar,
    advance: Button,
    restart: Button,
    slider: Slider,
    pub(crate) progress: ProgressBar,
    private: Radio,
    shared: Radio,
    docs: DocumentTabs,
    next_doc: usize,
    pick: PickList,
    teammate: ComboBox,
    date: DatePicker,
    editor: TextEditor,
    save: Button,
    restore: Button,
    select: Button,
    clear: Button,
    saved: String,
    add: IconButton,
    toolbar: Toolbar,
    pub(crate) table: Table,
    rail: ActivityRail,
    agent: AgentCard,
    parts: Meter,
    pub(crate) menu: MenuButton,
    hint: Button,
    tooltip: Tooltip,
    dirty: Checkbox,
    open_dialog: Button,
    open_sheet: Button,
    ask: Button,
    outcome: Badge,
    covered: Card,
    cover: Overlay,
    pub(crate) media: media::Media,
}
impl Samples {
    fn new(theme: &Theme, selection: ThemeSelection, layers: &Layers) -> Self {
        let seed = BUILTIN_PRESETS[selection.preset_index].accent_hex;
        let hint = Button::new("Hover for help").with_variant(ButtonVariant::Ghost);
        let saved="Collect the latest survey notes.\nMark each observation on the coastal map.\n\nNext step: review the draft.".to_owned();
        let mut date = DatePicker::new()
            .with_label("Due date")
            .with_layers(layers.clone());
        if let Some(d) = SimpleDate::new(2026, 6, 18) {
            date.set_date(d);
        }
        let day = date.date().unwrap_or_else(|| Calendar::new().date());
        let mut drafts = [
            ComposerStyle::Workspace,
            ComposerStyle::Command,
            ComposerStyle::Minimal,
            ComposerStyle::Minimal,
        ]
        .map(|style| Composer::new(style).with_layers(layers.clone()));
        drafts[1].set_generating(true);
        drafts[3] = Composer::new(ComposerStyle::Minimal)
            .with_placeholder("Write a reply")
            .with_layers(layers.clone())
            .with_audio(false)
            .with_footer(false);
        let meetings = workspace::meetings(day);
        Self {
            whole: None,
            threads: thread_sidebar::sample(),
            reviews: workspace::reviews(),
            review_index: 0,
            drafts,
            model: workspace::models().with_layers(layers.clone()),
            feedback: Badge::new("Local demo"),
            permission: AdaptivePanel::new("Review request", workspace::permission())
                .with_height_limit(theme.control_heights.touch)
                .with_layers(layers.clone()),
            files: workspace::cards(theme),
            file_status: Badge::new("Four local samples"),
            next_file: 0,
            mail: workspace::mail(),
            mail_status: Badge::new("Local preview"),
            month: Calendar::new()
                .with_date(day)
                .with_events(meetings.iter().map(Meeting::date)),
            today: Button::new("Today"),
            sample_day: Button::new("Sample day"),
            availability: Availability::new(day, &meetings),
            agenda: Agenda::new(day, meetings),
            meeting_status: Badge::new("Local time"),
            selector: ThemeSelector::new().with_selection(selection),
            shelf: if GLANCE {
                glance::choice(0, false)
            } else {
                // Nobody sees it without its cards, whose names it would bring along.
                Tabs::new(vec![TabItem::new("a", "A"), TabItem::new("b", "B")])
            },
            picker: ColorPicker::new(Color::from_hex(seed).unwrap_or(theme.palette.accent))
                .with_label("Accent color"),
            preview: ProgressBar::new(60., 100.).with_label("Preview progress"),
            advance: primary("Continue"),
            restart: Button::new("Start over"),
            slider: Slider::new(0., 100., 65.).with_label("Zoom"),
            progress: ProgressBar::new(65., 100.).with_label("Zoom level"),
            private: Radio::new("Private").with_selected(true),
            shared: Radio::new("Shared"),
            docs: DocumentTabs::new(vec![
                DocumentTab::new("index", "Index"),
                DocumentTab::new("map", "Map").with_dirty(true),
                DocumentTab::new("notes", "Notes"),
                DocumentTab::new("plan", "Plan"),
                DocumentTab::new("tasks", "Tasks"),
                DocumentTab::new("brief", "Brief"),
                DocumentTab::new("sketch", "Sketch"),
                DocumentTab::new("review", "Review"),
            ])
            .with_layers(layers.clone()),
            next_doc: 1,
            teammate: ComboBox::new([
                "Ada Lovelace",
                "Grace Hopper",
                "Katherine Johnson",
                "Margaret Hamilton",
                "Mary Jackson",
                "Annie Easley",
            ])
            .with_label("Teammate")
            .with_placeholder("Find a teammate")
            .with_layers(layers.clone()),
            pick: PickList::new(["Design", "Research", "Engineering"])
                .with_label("Team")
                .with_layers(layers.clone()),
            date,
            editor: TextEditor::new()
                .with_value(&saved)
                .with_label("Note")
                .with_placeholder("Write a note"),
            saved,
            save: primary("Save"),
            restore: Button::new("Revert"),
            select: Button::new("Select all").with_variant(ButtonVariant::Ghost),
            clear: Button::new("Clear").with_variant(ButtonVariant::Danger),
            add: IconButton::new(IconName::Plus, "New document"),
            toolbar: Toolbar::new(vec!["New".into(), "Select text".into(), "Revert".into()])
                .with_spacer(2)
                .with_label("Document actions"),
            table: project_table(),
            rail: rail(true),
            agent: agent(true),
            parts: parts(theme),
            menu: MenuButton::new(
                "Actions",
                [
                    MenuItem::action("dialog", "Open dialog"),
                    MenuItem::action("sheet", "Open sheet"),
                    MenuItem::action("prompt", "Request access"),
                ],
            )
            .with_layers(layers.clone()),
            tooltip: Tooltip::new("Use Escape to dismiss the top layer")
                .with_target(hint.id())
                .with_layers(layers.clone()),
            hint,
            dirty: Checkbox::new("Unsaved changes"),
            open_dialog: primary("Open dialog"),
            open_sheet: Button::new("Open sheet"),
            ask: Button::new("Request access"),
            covered: host_card(),
            outcome: Badge::new("No decision yet").with_live(LivePoliteness::Polite),
            cover: cover(theme, layers),
            media: media::Media::new(),
        }
    }
    fn controls(&mut self, focus: &mut Option<WidgetId>) {
        self.progress.set_value(self.slider.value());
        if self.private.is_selected() && self.shared.is_selected() {
            self.private.set_selected(*focus == Some(self.private.id()));
            self.shared.set_selected(!self.private.is_selected());
        }
        let action = self.toolbar.take_action();
        if self.save.was_clicked() {
            self.saved = self.editor.value().to_owned();
        }
        if self.restore.was_clicked() || action == Some(2) {
            self.editor.set_value(&self.saved);
        }
        if self.select.was_clicked() || action == Some(1) {
            self.editor.select_all();
            *focus = Some(self.editor.id());
        }
        if self.clear.was_clicked() {
            self.editor.set_value("");
        }
        if self.add.was_clicked() || self.docs.take_add_requested() || action == Some(0) {
            let title = format!("Note {}", self.next_doc);
            self.docs.open(DocumentTab::new(&title, &title));
            self.next_doc += 1;
        }
    }
    fn activity(&mut self) {
        let stop = self.rail.take_stop_requested();
        if stop || self.agent.take_open_requested() {
            self.rail = rail(!stop);
            self.agent = agent(!stop);
        }
    }
}
fn cover(theme: &Theme, layers: &Layers) -> Overlay {
    Overlay::new(OverlayTone::Scrim, theme.radii.xl, theme.border_width())
        .with_layers(layers.clone())
}

enum Item {
    Owned(Box<dyn Widget>),
    Browser(Box<FileBrowser>),
    // An ambient sample only consumes events while inside the scroll viewport.
    Ambient(Box<dyn Widget>, Rect),
    Linked(
        fn(&Samples) -> &dyn Widget,
        fn(&mut Samples) -> &mut dyn Widget,
    ),
}
macro_rules! linked {
    ($field:ident[$index:literal]) => {
        Item::Linked(|s| &s.$field[$index], |s| &mut s.$field[$index])
    };
    ($($field:ident).+) => {
        Item::Linked(|s| &s.$($field).+, |s| &mut s.$($field).+)
    };
}
#[path = "gallery/browser.rs"]
mod browser;
#[path = "gallery/characters.rs"]
pub(crate) mod characters;
#[path = "gallery/media.rs"]
pub(crate) mod media;
#[path = "gallery/workspace.rs"]
mod workspace;
// The whole file is shared with the `ai_workbench` example, which shows more states.
#[path = "gallery/workbench.rs"]
#[allow(dead_code)]
pub(crate) mod workbench;

fn sample(w: impl Widget + 'static) -> Item {
    Item::Owned(Box::new(w))
}
impl Item {
    fn get<'a>(&'a self, s: &'a Samples) -> &'a dyn Widget {
        match self {
            Self::Owned(w) | Self::Ambient(w, _) => w.as_ref(),
            Self::Browser(w) => w.as_ref(),
            Self::Linked(get, _) => get(s),
        }
    }
    fn get_mut<'a>(&'a mut self, s: &'a mut Samples) -> &'a mut dyn Widget {
        match self {
            Self::Owned(w) | Self::Ambient(w, _) => w.as_mut(),
            Self::Browser(w) => w.as_mut(),
            Self::Linked(_, get) => get(s),
        }
    }
}
struct Row {
    items: Vec<Item>,
    fill: bool,
}
fn full(item: Item) -> Row {
    Row {
        items: vec![item],
        fill: true,
    }
}
fn single(widget: impl Widget + 'static) -> Row {
    full(sample(widget))
}
fn flow(items: Vec<Item>) -> Row {
    Row { items, fill: false }
}
struct Panel {
    id: WidgetId,
    title: Option<SectionTitle>,
    title_text: Option<String>,
    rows: Vec<Row>,
    rect: Rect,
}
fn panel(title: &str, rows: Vec<Row>) -> Panel {
    Panel {
        id: WidgetId::next(),
        title: (!title.is_empty()).then(|| SectionTitle::new(title)),
        title_text: (!title.is_empty()).then(|| title.to_owned()),
        rows,
        rect: Rect::ZERO,
    }
}
type Page = [Vec<Panel>; 2];

fn themes() -> Page {
    [
        vec![
            panel("", vec![full(linked!(selector))]),
            panel(
                "Live preview",
                vec![
                    flow(vec![
                        linked!(advance),
                        linked!(restart),
                        sample(Switch::new("Auto-save").with_checked(true)),
                        sample(
                            Badge::new("In sync")
                                .with_dot(true)
                                .with_live(LivePoliteness::Polite)
                                .with_tone(Tone::Success),
                        ),
                    ]),
                    full(linked!(preview)),
                ],
            ),
        ],
        vec![
            panel("Accent color", vec![full(linked!(picker))]),
            panel(
                "Palette",
                vec![
                    single(Swatches::new("Neutral", 0)),
                    single(Swatches::new("Accent", 1)),
                    single(Swatches::new("Categorical", 2)),
                ],
            ),
        ],
    ]
}

fn controls() -> Page {
    [
        vec![
            panel(
                "Actions",
                vec![
                    flow(vec![
                        linked!(save),
                        linked!(restore),
                        linked!(select),
                        linked!(clear),
                        linked!(add),
                    ]),
                    flow(
                        [
                            IconName::Folder,
                            IconName::File,
                            IconName::Edit,
                            IconName::Copy,
                            IconName::Calendar,
                            IconName::Search,
                            IconName::Settings,
                            IconName::Palette,
                            IconName::Sun,
                            IconName::Moon,
                        ]
                        .into_iter()
                        .map(|n| sample(Icon::new(n)))
                        .collect(),
                    ),
                ],
            ),
            panel(
                "Text input",
                vec![
                    single(
                        SearchField::new()
                            .with_label("Search projects")
                            .with_placeholder("Search projects"),
                    ),
                    single(
                        TextBox::new()
                            .with_label("Title")
                            .with_value("Coastal survey"),
                    ),
                    single({
                        let mut field =
                            Completion::new(TextBox::new().with_label("Mention").with_value("@a"));
                        field.editor_mut().set_caret(2);
                        if let Some(token) = field.begin(0..2) {
                            field.supply(
                                token,
                                vec![CompletionItem::new("ada", "Ada Lovelace").with_text("@Ada ")],
                            );
                        }
                        field
                    }),
                    full(linked!(editor)),
                ],
            ),
            panel(
                "Selection",
                vec![
                    flow(vec![
                        sample(Checkbox::new("Alerts").with_checked(true)),
                        sample(Checkbox::new("All files").with_indeterminate(true)),
                        sample(Switch::new("Auto-sync").with_checked(true)),
                    ]),
                    flow(vec![
                        linked!(private),
                        linked!(shared),
                        sample(Checkbox::new("Locked").with_disabled(true)),
                    ]),
                ],
            ),
            panel(
                "Model selection",
                vec![single({
                    let mut picker = ModelSelector::new(vec![]);
                    picker.set_groups(vec![ModelGroup::new(
                        "local",
                        "On device",
                        vec![
                            ModelOption::new("swift", "Swift", "On device"),
                            ModelOption::new("swift-plus", "Swift Plus", "On device"),
                        ],
                    )]);
                    picker
                })],
            ),
            panel(
                "Suggestions",
                vec![single(
                    SuggestionList::new(vec![
                        Suggestion::new("field", "Field guide")
                            .with_icon(IconName::File)
                            .with_status("Draft"),
                        Suggestion::new("ada", "Ada Lovelace").with_avatar(
                            Avatar::new("Ada Lovelace").with_status(AvatarStatus::Online),
                        ),
                    ])
                    .with_own_focus(true),
                )],
            ),
        ],
        vec![
            panel(
                "Navigation",
                vec![
                    single(
                        SegmentedControl::new(
                            ["Day", "Week", "Month"]
                                .map(|v| SegmentOption::new(v, v))
                                .to_vec(),
                        )
                        .with_selected("Week"),
                    ),
                    single(
                        Tabs::new(
                            ["Overview", "Files", "Activity"]
                                .map(|v| TabItem::new(v, v))
                                .to_vec(),
                        )
                        .with_variant(TabsVariant::Pill)
                        .with_label("Detail views"),
                    ),
                    full(linked!(docs)),
                    full(linked!(toolbar)),
                ],
            ),
            panel("Zoom", vec![full(linked!(slider)), full(linked!(progress))]),
            panel(
                "Team and date",
                vec![
                    full(linked!(pick)),
                    full(linked!(teammate)),
                    full(linked!(date)),
                ],
            ),
        ],
    ]
}

fn surfaces() -> Page {
    let projects = || {
        vec![
            ListRowItem::new("atlas", "Atlas")
                .with_description("Illustrated field guide")
                .with_meta("18 files"),
            ListRowItem::new("tides", "Tide charts")
                .with_description("June observations")
                .with_meta("32 files"),
            ListRowItem::new("reef", "Reef maps")
                .with_description("Depth and habitat")
                .with_meta("24 files"),
        ]
    };
    [
        vec![
            panel(
                "",
                vec![single(
                    Card::new()
                        .with_title("Coastal survey")
                        .with_subtitle("Marine research  /  Summer collection")
                        .with_aside_badge("Active")
                        .with_footer_text("Last updated by Ada Lovelace"),
                )],
            ),
            panel(
                "Field notes",
                vec![single(LiveNote::new(SourceBlocks::parse(
                    "## North shore\n\nClick a paragraph to edit it.\n\n- [ ] Count the nests",
                )))],
            ),
            panel(
                "Picture",
                vec![single(PictureBlock::new("map", "Map of the shoreline"))],
            ),
            panel(
                "Collections",
                vec![
                    single(TileStrip::new(
                        ["Maps", "Charts", "Guides"]
                            .map(Tile::new)
                            .into_iter()
                            .collect(),
                    )),
                    single({
                        let mut list = List::new(projects())
                            .with_label("Collections")
                            .with_variant(ListVariant::Inset)
                            .with_multiple(true)
                            .with_actions();
                        list.set_unread("atlas", true);
                        list.set_row_actions(
                            "atlas",
                            [ListAction::new("star", "Star", IconName::Star)],
                        );
                        list
                    }),
                ],
            ),
            panel(
                "Contributors",
                vec![
                    flow(
                        ["Ada Lovelace", "Sam Lee", "Robin Park", "Kai Wu"]
                            .into_iter()
                            .zip([
                                AvatarStatus::Online,
                                AvatarStatus::Idle,
                                AvatarStatus::Busy,
                                AvatarStatus::Offline,
                            ])
                            .map(|(name, status)| {
                                sample(
                                    Avatar::new(name)
                                        .with_status(status)
                                        .with_size(AvatarSize::Lg),
                                )
                            })
                            .collect(),
                    ),
                    flow(vec![
                        sample(
                            AvatarPair::new(
                                Avatar::new("Ada Lovelace"),
                                Avatar::new("Grace Hopper"),
                            )
                            .with_label("Survey team"),
                        ),
                        sample(Text::new("Survey team")),
                    ]),
                    single(Details::new(vec![
                        KeyValue::new("Lead", "Ada Lovelace"),
                        KeyValue::new("Team", "Research"),
                        KeyValue::new("Access", "Shared"),
                    ])),
                ],
            ),
            panel(
                "Field checklist",
                vec![single(
                    WidgetList::new(["Bring maps", "Pack samples"], |name| Checkbox::new(*name))
                        .with_label("Field checklist"),
                )],
            ),
            panel(
                "Card styles",
                vec![
                    single(
                        Card::new()
                            .with_title("Dense")
                            .with_variant(CardVariant::Dense),
                    ),
                    single(
                        Card::new()
                            .with_title("Flush")
                            .with_variant(CardVariant::Flush),
                    ),
                    single(
                        Card::new()
                            .with_title("Sunken")
                            .with_variant(CardVariant::Sunken),
                    ),
                ],
            ),
        ],
        vec![
            panel(
                "Projects",
                vec![single(Eyebrow::new("Sort by column")), full(linked!(table))],
            ),
            panel(
                "Labels and feedback",
                vec![
                    flow(vec![
                        sample(Dot::new(Tone::Success)),
                        sample(Badge::new("Published").with_tone(Tone::Success)),
                        sample(Badge::new("Draft")),
                        sample(Chip::new("Maps").with_count(8).with_selected(true)),
                        sample(Chip::new("Notes").with_count(3)),
                    ]),
                    single(
                        Notice::new("Review requested", "Two maps are waiting for approval.")
                            .with_tone(Tone::Info),
                    ),
                    single(EmptyState::new(
                        "No archived projects",
                        "Archived collections will appear here.",
                    )),
                ],
            ),
            panel(
                "Project browser",
                vec![single(
                    SplitView::new(projects()).with_label("Project browser"),
                )],
            ),
        ],
    ]
}

fn data() -> Page {
    use ActivityState::*;
    let series = vec![
        12., 18., 16., 24., 20., 28., 36., 34., 42., 38., 41., 50., 48., 56., 52., 64., 72., 68.,
        82., 84.,
    ];
    let heat = (0..6)
        .map(|y| {
            (0..32)
                .map(|x| Some(((x * x + y * 7 + 3 * x * y) % 17) as f32 / 16.))
                .collect()
        })
        .collect();
    let uptime = (0..56)
        .map(|i| match i {
            12 | 13 | 34 => UptimeStatus::Degraded,
            27 => UptimeStatus::Down,
            _ => UptimeStatus::Up,
        })
        .collect();
    let states = [Idle, Queued, Working, NeedsInput, Done, Failed];
    [
        vec![
            panel(
                "",
                vec![single(
                    StatTile::new("Survey coverage  /  Last 20 days", "84 km")
                        .with_delta(16.4)
                        .with_sparkline(
                            Sparkline::new(series.iter().copied().map(Some).collect())
                                .with_label("Survey coverage trend")
                                .with_goal(60.),
                        ),
                )],
            ),
            panel(
                "Resource usage",
                vec![
                    single(
                        Meter::new(0.62)
                            .with_label("Compute")
                            .with_value("62%")
                            .with_marker(0.8),
                    ),
                    single(
                        Meter::new(0.75)
                            .with_label("Workers")
                            .with_segments(16)
                            .with_value("12 of 16"),
                    ),
                    full(linked!(parts)),
                    flow(vec![
                        sample(
                            RingGauge::new(0.72)
                                .with_label("Storage quota")
                                .with_readout("72%"),
                        ),
                        sample(
                            DualRing::new(0.88, 0.54)
                                .with_label("Read and write load")
                                .with_readout("88 / 54"),
                        ),
                        sample(ProgressRing::new(Some(68)).with_label("Export progress")),
                    ]),
                ],
            ),
            panel(
                "Traffic",
                vec![single(
                    Bars::new(series.into_iter().map(|n| n / 90.).collect())
                        .with_label("Weekly traffic"),
                )],
            ),
            panel(
                "Observation density",
                vec![single(Heatmap::new(heat).with_label("Observation density"))],
            ),
            panel(
                "Loading",
                vec![
                    full(Item::Ambient(Box::new(Skeleton::new()), Rect::ZERO)),
                    full(Item::Ambient(Box::new(SkeletonText::new(3)), Rect::ZERO)),
                ],
            ),
        ],
        vec![
            panel("", vec![full(linked!(agent))]),
            panel("Agent activity", vec![full(linked!(rail))]),
            panel(
                "States",
                vec![
                    flow(
                        states
                            .map(|s| sample(StatusDot::new(s)))
                            .into_iter()
                            .collect(),
                    ),
                    flow(
                        states[..3]
                            .iter()
                            .map(|&s| sample(StatusPill::new(s)))
                            .collect(),
                    ),
                    flow(
                        states[3..]
                            .iter()
                            .map(|&s| sample(StatusPill::new(s)))
                            .collect(),
                    ),
                ],
            ),
            panel(
                "Service uptime",
                vec![single(
                    UptimeStrip::new(uptime).with_label("Service uptime"),
                )],
            ),
            panel(
                "Recent events",
                vec![single(
                    Timeline::new(vec![
                        TimelineEvent::new("Survey imported", Done),
                        TimelineEvent::new("Contours in progress", Working),
                        TimelineEvent::new("Publish atlas", Queued),
                    ])
                    .with_now(2),
                )],
            ),
        ],
    ]
}

fn overlays() -> Page {
    [
        vec![
            panel(
                "Menus and hints",
                vec![
                    flow(vec![linked!(menu), linked!(hint)]),
                    single(Details::new(vec![
                        KeyValue::new("Navigate", "Up / Down"),
                        KeyValue::new("Choose", "Enter"),
                        KeyValue::new("Dismiss", "Escape"),
                    ])),
                ],
            ),
            panel(
                "Modal dialog",
                vec![
                    single(Notice::new(
                        "Protect a draft",
                        "Enable the guard, then press Escape in the dialog.",
                    )),
                    flow(vec![linked!(open_dialog), linked!(dirty)]),
                ],
            ),
            panel(
                "Side sheet",
                vec![
                    single(
                        Card::new()
                            .with_variant(CardVariant::Sunken)
                            .with_title("Project inspector")
                            .with_subtitle("View survey details alongside the workspace."),
                    ),
                    flow(vec![linked!(open_sheet)]),
                ],
            ),
        ],
        vec![
            panel(
                "Permission prompt",
                vec![
                    single(
                        Notice::new("Map access", "Try the non-modal permission prompt.")
                            .with_tone(Tone::Info),
                    ),
                    flow(vec![linked!(ask), linked!(outcome)]),
                ],
            ),
            panel(
                "Rounded overlay",
                vec![
                    single(Eyebrow::new("Original")),
                    single(host_card()),
                    single(Eyebrow::new("With scrim")),
                    full(linked!(covered)),
                ],
            ),
        ],
    ]
}
fn host_card() -> Card {
    Card::new()
        .with_title("Coastal survey")
        .with_subtitle("Field notes and illustrations")
        .with_aside_badge("Shared")
        .with_footer_text("Updated today")
}

struct Swatches {
    id: WidgetId,
    label: &'static str,
    scale: usize,
    rect: Rect,
}
impl Swatches {
    fn new(label: &'static str, scale: usize) -> Self {
        Self {
            id: WidgetId::next(),
            label,
            scale,
            rect: Rect::ZERO,
        }
    }
}
impl Widget for Swatches {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let t = ctx.theme;
        c.constrain(Size::new(
            c.max_width,
            font::line_height(t.type_scale.copy) + t.spacing.s2 + t.control_heights.lg,
        ))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.rect = r;
        LayoutNode::new(self.id, self.label, WidgetRole::Surface, r).with_contrast(
            ctx.theme.palette.muted,
            ctx.theme.palette.surface,
            false,
        )
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = t.palette;
        let r = self.rect;
        c.draw_text(
            self.label,
            Point::new(r.x, r.y),
            t.type_scale.copy,
            FontWeight::Medium,
            p.muted,
        );
        let n = if self.scale == 2 {
            DATA_PALETTE_LEN
        } else {
            12
        };
        let gap = t.spacing.s1;
        let pitch = (r.width + gap) / n as f32;
        let h = t.control_heights.lg;
        for i in 0..n {
            let color = match self.scale {
                0 => p.neutral_scale.0[i],
                1 => p.accent_scale.0[i],
                _ => data_color(t, i),
            };
            let cell = Rect::new(r.x + i as f32 * pitch, r.bottom() - h, pitch - gap, h);
            let radii = CornerRadii::all(t.radii.sm);
            c.fill_rounded_rect(cell, radii, color);
            if color.contrast_ratio(p.surface) < 1.2 {
                c.stroke_rounded_rect(cell, radii, t.border_width(), p.border);
            }
        }
    }
    fn handle_event(&mut self, _: &Event, _: &UiContext<'_>) -> EventResponse {
        EventResponse::IGNORED
    }
}

fn limits(width: f32) -> Constraints {
    Constraints {
        min_width: width,
        max_width: width,
        min_height: 0.,
        max_height: f32::INFINITY,
    }
}

fn focusable(node: &LayoutNode) -> bool {
    node.interactive || node.children.iter().any(focusable)
}

impl Panel {
    fn layout(
        &mut self,
        origin: Point,
        width: f32,
        viewport_height: f32,
        samples: &mut Samples,
        ctx: &UiContext<'_>,
        stops: &mut Vec<(WidgetId, Rect)>,
    ) -> LayoutNode {
        let t = ctx.theme;
        let s = t.spacing;
        let pad = if self.title.is_some() { s.s5 } else { 0. };
        let x = origin.x + pad;
        let w = width - 2. * pad;
        let mut y = origin.y + pad;
        let mut nodes = Vec::new();
        if let Some(title) = &mut self.title {
            let h = title.measure(limits(w), ctx).height;
            nodes.push(title.layout(Rect::new(x, y, w, h), ctx));
            y += h + s.s4;
        }
        let gap = s.s3.max(s.touch_gap);
        for (i, row) in self.rows.iter_mut().enumerate() {
            if i > 0 {
                y += s.s4;
            }
            let constraints = if row.fill {
                limits(w)
            } else {
                Constraints::loose(Size::new(w, f32::INFINITY))
            };
            let sizes = row
                .items
                .iter()
                .map(|item| {
                    let widget = item.get(samples);
                    let mut c = constraints;
                    // The selector has its own roving Tab stops and scrolls the
                    // active group into view when the complete grid cannot fit.
                    // A finger scrolls the whole page. Keep the bounded viewport
                    // for keyboard traversal, including the final Reset stop.
                    if widget.id() == samples.selector.id()
                        && (!ctx.compact || (ctx.focus_visible && ctx.focused.is_some()))
                    {
                        c.max_height = (viewport_height - 2. * s.s5).max(ctx.control_height());
                    }
                    if samples.whole == Some(widget.id()) {
                        // An app takes the window, so that only its own pages scroll.
                        let edge = 2. * s.s5 + overlay::safe_area().bottom;
                        c.max_height = (viewport_height - edge).max(s.s8 * 14.);
                    }
                    if matches!(item, Item::Browser(_)) || widget.id() == samples.media.paper.id() {
                        // The browser scrolls its own content. Keep the footer on screen
                        // whenever the toolbar and a usable preview will both fit.
                        let available = viewport_height - 2. * s.s5;
                        let minimum = t.control_heights.touch * 12.;
                        // On shorter phones the header already has to scroll.
                        // Give the file grid room to move with the page.
                        if !ctx.compact
                            || available + s.s5 >= minimum
                            || !matches!(item, Item::Browser(_))
                        {
                            c.max_height = available.max(minimum);
                        }
                    }
                    widget.measure(c, ctx)
                })
                .collect::<Vec<_>>();
            // Wrap groups of controls as units and center each line on its tallest sample.
            let mut sizes = sizes.as_slice();
            let mut items = row.items.as_mut_slice();
            while !items.is_empty() {
                let mut line = 0;
                let mut used = 0.;
                let mut h = 0_f32;
                for size in sizes {
                    if line > 0 && used + size.width > w {
                        break;
                    }
                    used += size.width + gap;
                    h = h.max(size.height);
                    line += 1;
                }
                let mut left = x;
                for (item, size) in items[..line].iter_mut().zip(sizes) {
                    let r = Rect::new(left, y + (h - size.height) * 0.5, size.width, size.height);
                    if let Item::Ambient(_, bounds) = item {
                        *bounds = r;
                    }
                    let widget = item.get_mut(samples);
                    let node = widget.layout(r, ctx);
                    if focusable(&node)
                        || matches!(
                            node.label.as_str(),
                            "ActivityRail" | "AgentCard" | "Heatmap" | "ColorPicker"
                        )
                    {
                        stops.push((widget.id(), r));
                    }
                    nodes.push(node);
                    left += size.width + gap;
                }
                y += h;
                items = &mut items[line..];
                sizes = &sizes[line..];
                if !items.is_empty() {
                    y += gap;
                }
            }
        }
        self.rect = Rect::new(origin.x, origin.y, width, y + pad - origin.y);
        let node = LayoutNode::new(self.id, "Panel", WidgetRole::Surface, self.rect)
            .with_padding(Insets::all(pad));
        let node = match &self.title_text {
            Some(title) => node.with_semantics(Semantics::new(AccessRole::Group).named(title)),
            None => node,
        };
        node.with_children(nodes)
    }
    fn paint(
        &self,
        c: &mut Canvas<'_>,
        ctx: &UiContext<'_>,
        samples: &Samples,
        popup: Option<WidgetId>,
    ) {
        let t = ctx.theme;
        if let Some(title) = &self.title {
            let radius = CornerRadii::all(t.radii.xl);
            c.fill_rounded_rect(self.rect, radius, t.palette.surface);
            c.stroke_rounded_rect(self.rect, radius, t.border_width(), t.palette.border);
            title.paint(c, ctx);
        }
        for item in self.rows.iter().flat_map(|row| &row.items) {
            let widget = item.get(samples);
            if Some(widget.id()) != popup {
                widget.paint(c, ctx);
            }
        }
    }
}

pub(crate) struct GalleryApp {
    id: WidgetId,
    body_id: WidgetId,
    pub(crate) active_theme: Theme,
    text_scale: f32,
    window: Rect,
    pub(crate) samples: Samples,
    entrance: Animated<f32>,
    pages: [Page; SECTIONS.len()],
    /// The glance cards of each shelf. The one that is shown stands in `pages`.
    shelves: [Vec<Panel>; glance::SHELVES.len()],
    shelf: Option<usize>,
    header: PageHeader,
    top_id: WidgetId,
    inline: bool,
    /// Only as much as a phone shows at once, for a page that scrolls by itself.
    fit: bool,
    content: f32,
    one_shelf: bool,
    badge: Badge,
    badge_shown: bool,
    mode: Button,
    tabs: Tabs,
    navigation: Navigation,
    #[cfg(target_arch = "wasm32")]
    web: web::NavigationState,
    focus: Option<WidgetId>,
    stops: Vec<(WidgetId, Rect)>,
    body: Rect,
    scroll: f32,
    max_scroll: f32,
    layers: Layers,
    pub(crate) dialog: Dialog,
    pub(crate) sheet: Sheet,
    prompt: PromptCard,
}
/// Which parts this program holds.
const BASE: bool = holds("base");
const CARDS: bool = holds("cards");
/// Shelves of the glance section, which `cards` holds the others of.
const FEEDS: bool = holds("feeds");
const GLANCE: bool = CARDS || FEEDS;
const TOOLS: bool = holds("tools");
const WORK: bool = holds("work");
const SHOWS: bool = holds("shows");

impl GalleryApp {
    /// Samples up to this height stand in the page of a guide on a phone.
    const FIT: f32 = 900.;

    pub(crate) fn new(section: &str, mode: ThemeMode) -> Self {
        Self::open(section, mode)
    }

    /// Opens a route such as `controls` or `controls@ember`: a section, then an optional preset.
    /// `glance-body` opens one shelf of a section.
    ///
    /// A page that embeds the gallery uses the preset to match its own theme. A missing or
    /// unknown section opens the controls, and an unknown preset keeps the default.
    pub(crate) fn open(route: &str, mode: ThemeMode) -> Self {
        // The docs frame already has its own navigation and appearance controls.
        // On a phone it shows the first samples and takes the height they need.
        let fit = route.starts_with("fit/");
        let inline = fit || route.starts_with("inline/");
        let route = route.split_once('/').map_or(route, |(_, route)| route);
        let (section, preset) = route.split_once('@').unwrap_or((route, ""));
        let shelf = if GLANCE { glance::shelf(section) } else { None };
        let desk = if holds("desks") {
            section
                .strip_prefix("desks-")
                .and_then(|key| desks::SAMPLES.iter().find(|(name, _)| *name == key))
        } else {
            None
        };
        let section = if desk.is_some() {
            "desks"
        } else if shelf.is_some() {
            "glance"
        } else {
            section
        };
        let section = SECTIONS
            .iter()
            .find(|(id, _, _)| *id == section)
            .map_or("controls", |(id, _, _)| *id);
        let preset_index = BUILTIN_PRESETS
            .iter()
            .position(|candidate| candidate.id == preset)
            .unwrap_or(0);
        let selection = ThemeSelection {
            preset_index,
            mode,
            corners: BUILTIN_PRESETS[preset_index].default_corners,
            ..Default::default()
        };
        let mut app = Self::themed(section, selection);
        if let Some((_, make)) = desk {
            let page = app.page();
            let sample = Item::Ambient(make(), Rect::ZERO);
            app.pages[page][0].push(panel("", vec![full(sample)]));
        }
        app.inline = inline;
        app.fit = fit;
        if GLANCE && section == "glance" {
            app.samples.shelf = glance::choice(shelf.unwrap_or_default(), inline);
        }
        // A guide about one shelf shows that one alone.
        app.one_shelf = app.inline && shelf.is_some();
        app
    }

    pub(crate) fn launch(section: &str, mode: ThemeMode, circle: bool, lively: bool) -> Self {
        let mut selection = ThemeSelection {
            mode,
            lively_motion: lively,
            ..Default::default()
        };
        if circle {
            selection.corners = CornerStyle::Circle;
        }
        Self::themed(section, selection)
    }

    fn themed(section: &str, selection: ThemeSelection) -> Self {
        // Resolve startup options before constructing samples. The scrim
        // stores the host card's radius and border when it is created.
        let mode = selection.mode;
        let preset = BUILTIN_PRESETS[selection.preset_index];
        let active_theme = selection.build_theme();
        let layers = Layers::default();
        // A program for one part does not hold these.
        let base = |page: fn(&Theme) -> Page| {
            if BASE {
                page(&active_theme)
            } else {
                [vec![], vec![]]
            }
        };
        Self {
            id: WidgetId::next(),
            body_id: WidgetId::next(),
            samples: Samples::new(&active_theme, selection, &layers),
            entrance: Animated::new(1., Pace::Normal, Easing::EaseOutCubic),
            pages: [
                base(|_| themes()),
                base(|_| controls()),
                base(|_| surfaces()),
                base(|_| data()),
                base(|_| overlays()),
                base(|_| workspace::composers()),
                base(|_| workspace::files()),
                base(|_| workspace::calendar()),
                base(workspace::email),
                base(|_| {
                    [
                        vec![panel(
                            "",
                            vec![single(agent_runs::AgentRunsShowcase::new())],
                        )],
                        vec![],
                    ]
                }),
                base(|_| {
                    [
                        vec![panel("", vec![single(agent_pointer::ComputerDemo::new())])],
                        vec![],
                    ]
                }),
                base(|_| {
                    [
                        vec![panel(
                            "",
                            vec![
                                single(SectionTitle::new("Project threads")),
                                full(linked!(threads)),
                            ],
                        )],
                        vec![panel(
                            "",
                            vec![
                                single(SectionTitle::new("File changes")),
                                full(Item::Linked(
                                    |s| &s.reviews[s.review_index],
                                    |s| &mut s.reviews[s.review_index],
                                )),
                            ],
                        )],
                    ]
                }),
                [vec![], vec![]],
                if SHOWS {
                    characters::page()
                } else {
                    [vec![], vec![]]
                },
                [vec![], vec![]],
                [vec![], vec![]],
                [vec![], vec![]],
                [vec![], vec![]],
                [vec![], vec![]],
                [vec![], vec![]],
                [vec![], vec![]],
                [vec![], vec![]],
                [vec![], vec![]],
                [vec![], vec![]],
                [vec![], vec![]],
                [vec![], vec![]],
                [vec![], vec![]],
                [vec![], vec![]],
                [vec![], vec![]],
                [vec![], vec![]],
                [vec![], vec![]],
                [vec![], vec![]],
            ],
            shelves: Default::default(),
            shelf: None,
            active_theme,
            text_scale: 1.,
            window: Rect::ZERO,
            header: PageHeader::new("rusty-gui Gallery"),
            top_id: WidgetId::next(),
            inline: false,
            fit: false,
            content: 0.,
            one_shelf: false,
            badge_shown: true,
            badge: Badge::new(preset.name)
                .with_dot(true)
                .with_tone(Tone::Accent),
            mode: mode_button(mode),
            tabs: Navigation::Full.tabs(section),
            navigation: Navigation::Full,
            #[cfg(target_arch = "wasm32")]
            web: web::NavigationState::default(),
            focus: None,
            stops: Vec::new(),
            body: Rect::ZERO,
            scroll: 0.,
            max_scroll: 0.,
            dialog: Dialog::new("Survey draft")
                .with_description("Review your changes before saving.")
                .with_body("The new map includes 16 islands.")
                .with_layers(layers.clone()),
            sheet: Sheet::new("Project inspector", SheetSide::Right)
                .with_body("Coastal survey   /   84 observations")
                .with_layers(layers.clone()),
            prompt: PromptCard::new("Allow map access?", "Let the atlas read your field notes.")
                .with_layers(layers.clone()),
            layers,
        }
    }
    fn page(&self) -> usize {
        SECTIONS
            .iter()
            .position(|&(id, _, _)| Some(id) == self.tabs.selected())
            .unwrap_or_default()
    }
    /// The sample with the keyboard, and all that Tab visits with the place they are at.
    #[allow(dead_code)]
    pub(crate) fn stops(&self) -> (Option<WidgetId>, &[(WidgetId, Rect)]) {
        (self.focus, &self.stops)
    }
    fn focused(&self) -> Option<WidgetId> {
        if self.dialog.is_open() {
            Some(self.dialog.id())
        } else if self.sheet.is_open() {
            Some(self.sheet.id())
        } else {
            self.focus
        }
    }
    fn popup(&self) -> Option<&dyn Widget> {
        let s = &self.samples;
        if s.menu.is_open() {
            Some(&s.menu)
        } else if s.docs.is_open() {
            Some(&s.docs)
        } else if s.teammate.is_open() {
            Some(&s.teammate)
        } else if s.pick.is_open() {
            Some(&s.pick)
        } else if s.date.is_open() {
            Some(&s.date)
        } else if s.model.is_open() {
            Some(&s.model)
        } else if s.permission.is_open() {
            Some(&s.permission)
        } else {
            s.drafts
                .iter()
                .find(|w| w.is_open())
                .map(|w| w as &dyn Widget)
                .or_else(|| {
                    let open = stage::raised()?;
                    self.seen(self.page()).find(|w| w.id() == open)
                })
        }
    }
    /// The samples of a page that are on the screen.
    fn seen(&self, page: usize) -> impl Iterator<Item = &dyn Widget> {
        let items = self.pages[page].iter().flatten().flat_map(|p| &p.rows);
        items.flat_map(|r| &r.items).filter_map(|item| match item {
            Item::Ambient(w, r) => r.intersection(&self.body).map(|_| w.as_ref()),
            _ => None,
        })
    }
    /// The film while it has the whole window.
    fn film(&mut self) -> Option<&mut MediaPlayer> {
        let media = &mut self.samples.media;
        media.whole.then_some(&mut media.player)
    }
    fn film_context<'a>(&'a self, host: &UiContext<'a>) -> UiContext<'a> {
        UiContext {
            theme: &self.active_theme,
            focused: host.focused.map(|_| self.samples.media.player.id()),
            ..*host
        }
    }
    /// Puts the chosen glance cards on the page. Each shelf is built when it is first seen and
    /// keeps what was done with its cards.
    fn show_shelf(&mut self, page: usize) {
        let chosen = self.samples.shelf.selected();
        let at = glance::SHELVES
            .iter()
            .position(|(id, ..)| Some(*id) == chosen)
            .unwrap_or_default();
        if self.shelf == Some(at) {
            return;
        }
        let [choice, cards] = &mut self.pages[page];
        if choice.is_empty() && !self.one_shelf {
            choice.push(panel("", vec![full(linked!(shelf))]));
        }
        if let Some(old) = self.shelf.replace(at) {
            self.shelves[old] = std::mem::take(cards);
        }
        *cards = std::mem::take(&mut self.shelves[at]);
        if cards.is_empty() {
            let board = |&(_, make): &(&str, glance::Make)| {
                let board = Item::Ambient(glance::Board::of(make), Rect::ZERO);
                panel("", vec![full(board)])
            };
            cards.extend(glance::SHELVES[at].2.iter().map(board));
            if CARDS && cards.is_empty() {
                let own = Item::Ambient(Box::new(glance::board::Sample::new()), Rect::ZERO);
                cards.push(panel("", vec![full(own)]));
            }
        }
    }
    fn sync_motion(&mut self, host: &UiContext<'_>) {
        self.active_theme.motion.reduced =
            host.theme.motion.reduced || self.samples.selector.selection().reduced_motion;
    }
    fn sync_theme(&mut self) {
        let s = &mut self.samples;
        let switched = self.mode.was_clicked();
        let picked = s.picker.take_changed();
        if !s.selector.take_changed() && !switched && !picked {
            return;
        }
        let mut selection = s.selector.selection().clone();
        if switched {
            selection.mode = match selection.mode {
                ThemeMode::Dark => ThemeMode::Light,
                ThemeMode::Light => ThemeMode::Dark,
            };
        }
        if picked {
            selection.custom_accent = Some(s.picker.hex());
        }
        if switched || picked {
            s.selector = std::mem::take(&mut s.selector).with_selection(selection.clone());
        }
        // Keep HSB drag capture (including hue on greys) when the picker is the source.
        let preset = BUILTIN_PRESETS[selection.preset_index];
        if !picked {
            if let Some(seed) = Color::from_hex(
                selection
                    .custom_accent
                    .as_deref()
                    .unwrap_or(preset.accent_hex),
            ) {
                s.picker.set_value(seed);
                s.picker.take_changed();
            }
        }
        if self.active_theme.mode != selection.mode && switched {
            self.focus = Some(self.mode.id());
        }
        self.restyle(selection);
        #[cfg(target_arch = "wasm32")]
        {
            self.web.changed = true;
        }
    }
    /// Follows the settings of the phone around it.
    #[allow(dead_code)]
    pub(crate) fn follow(&mut self, mode: ThemeMode, text_scale: f32) -> Theme {
        self.text_scale = text_scale;
        let mut selection = self.samples.selector.selection().clone();
        selection.mode = mode;
        self.samples.selector =
            std::mem::take(&mut self.samples.selector).with_selection(selection.clone());
        self.restyle(selection);
        self.active_theme.clone()
    }
    fn restyle(&mut self, selection: ThemeSelection) {
        let s = &mut self.samples;
        let preset = BUILTIN_PRESETS[selection.preset_index];
        if self.active_theme.mode != selection.mode {
            self.mode = mode_button(selection.mode);
        }
        self.active_theme = selection.build_theme().with_text_scale(self.text_scale);
        self.badge = Badge::new(selection.custom_accent.as_deref().unwrap_or(preset.name))
            .with_dot(true)
            .with_tone(Tone::Accent);
        s.parts = parts(&self.active_theme);
        s.cover = cover(&self.active_theme, &self.layers);
    }
    fn leave_page(&mut self) {
        self.scroll = 0.;
        self.prompt.close();
        self.samples.menu.close();
        self.samples.pick.close();
        self.samples.docs.close_search();
        self.samples.teammate.close();
        self.samples.date.close();
        self.samples.model.close();
        self.samples.permission.close();
        for composer in &mut self.samples.drafts {
            composer.close();
        }
    }
    fn actions(&mut self, host: &UiContext<'_>) -> EventResponse {
        #[cfg(target_arch = "wasm32")]
        self.request_page();
        if self.tabs.take_changed() {
            self.leave_page();
        }
        self.sync_theme();
        self.sync_motion(host);
        let ctx = UiContext {
            theme: &self.active_theme,
            focused: self.focus,
            ..*host
        };
        let mut extra = EventResponse::IGNORED;
        let page = self.page();
        let s = &mut self.samples;
        match page {
            0 => {
                let mut changed = false;
                if s.advance.was_clicked() {
                    s.preview.set_value(if s.preview.value() >= 100. {
                        0.
                    } else {
                        s.preview.value() + 20.
                    });
                    changed = true;
                }
                if s.restart.was_clicked() {
                    s.preview.set_value(0.);
                    changed = true;
                }
                if changed {
                    extra = extra.merge(s.preview.handle_event(&Event::Tick { dt_ms: 0. }, &ctx));
                }
            }
            1 => s.controls(&mut self.focus),
            3 => s.activity(),
            4 => {
                let action = s.menu.take_activated();
                if s.open_dialog.was_clicked() || action.as_deref() == Some("dialog") {
                    self.dialog.set_dirty(s.dirty.is_checked());
                    extra = extra.merge(self.dialog.open_animated(&ctx));
                }
                if s.open_sheet.was_clicked() || action.as_deref() == Some("sheet") {
                    extra = extra.merge(self.sheet.open_animated(&ctx));
                }
                if s.ask.was_clicked() || action.as_deref() == Some("prompt") {
                    extra = extra.merge(self.prompt.open_animated(&ctx));
                    self.focus = Some(self.prompt.id());
                }
                if let Some(allowed) = self.prompt.take_response() {
                    s.outcome = if allowed {
                        Badge::new("Allowed")
                            .with_live(LivePoliteness::Polite)
                            .with_tone(Tone::Success)
                    } else {
                        Badge::new("Declined").with_live(LivePoliteness::Polite)
                    };
                    self.focus = Some(s.ask.id());
                }
            }
            5 | 8 => {
                let mut preview = None;
                let mut reply = false;
                if page == 8 {
                    if let Some(action) = s.mail.take_action() {
                        let status = match action {
                            EmailAction::Attachment(i) => {
                                preview =
                                    Some([workspace::NAMES[0], workspace::NAMES[2]][i].to_owned());
                                "Preview"
                            }
                            EmailAction::Link(url) => {
                                s.mail_status = Badge::new(url);
                                return EventResponse::HANDLED_REPAINT;
                            }
                            EmailAction::Reply => {
                                reply = true;
                                "Reply to Ada"
                            }
                            EmailAction::ReplyAll => {
                                reply = true;
                                "Reply to everyone"
                            }
                            EmailAction::Forward => {
                                reply = true;
                                "Forward message"
                            }
                        };
                        s.mail_status = Badge::new(status);
                    }
                }
                if reply {
                    self.focus = Some(s.drafts[3].id());
                    self.scroll = self.max_scroll;
                }
                if let Some(decision) = s.permission.content_mut().take_decision() {
                    s.feedback = Badge::new(match decision {
                        Decision::Approve => "Approved",
                        Decision::Deny => "Denied",
                        Decision::AlwaysAllow => "Always allowed",
                    })
                    .with_live(LivePoliteness::Polite);
                    s.permission.close();
                    *s.permission.content_mut() = workspace::permission();
                }
                for (i, draft) in s.drafts.iter_mut().enumerate() {
                    let Some(action) = draft.take_action() else {
                        continue;
                    };
                    let status = match action {
                        ComposerAction::Attach => {
                            let name = workspace::NAMES[s.next_file % workspace::NAMES.len()];
                            s.next_file += 1;
                            draft.add_attachment(name);
                            "File attached"
                        }
                        ComposerAction::Preview(name) => {
                            preview = Some(name);
                            "Preview"
                        }
                        ComposerAction::Send(_) => {
                            draft.set_generating(true);
                            "Simulating response"
                        }
                        ComposerAction::Queue(_) => "Queued locally",
                        ComposerAction::Stop => {
                            draft.set_generating(false);
                            "Stopped"
                        }
                        ComposerAction::Voice => "Voice chat requested",
                        ComposerAction::Dictate => "Dictation requested",
                    };
                    let badge = Badge::new(status).with_live(LivePoliteness::Polite);
                    if i == 3 {
                        s.mail_status = badge
                    } else {
                        s.feedback = badge
                    }
                }
                if let Some(name) = preview {
                    if let Some(index) = s.files.iter().position(|f| f.title() == name) {
                        s.files.swap(0, index);
                        s.files[0].set_preview_height(ctx.theme.spacing.s8 * 10.);
                        self.tabs = self.navigation.tabs("files");
                        self.focus = Some(s.files[0].id());
                        self.scroll = 0.;
                        extra = EventResponse::HANDLED_REPAINT;
                    }
                }
            }
            6 => {
                for f in &mut s.files {
                    for action in f.take_actions() {
                        let status = match action {
                            ArtifactAction::Open => {
                                let unit = ctx.theme.spacing.s8;
                                let expand = f.preview_bounds().height < unit * 8.;
                                f.set_preview_height(if expand { unit * 10. } else { unit * 6. });
                                if expand { "Expanded" } else { "Compact" }
                            }
                            ArtifactAction::Copy => "Copy requested",
                            ArtifactAction::Download => "Download requested",
                        };
                        s.file_status = Badge::new(format!("{}   ·   {}", f.title(), status));
                    }
                }
            }
            7 => {
                if s.today.was_clicked() {
                    s.month.set_date(Calendar::new().date())
                }
                if s.sample_day.was_clicked() {
                    if let Some(day) = SimpleDate::new(2026, 6, 18) {
                        s.month.set_date(day)
                    }
                }
                let day = s.month.date();
                let action = s.agenda.take_action();
                if day != s.agenda.date() || action.is_some() {
                    s.agenda.set_date(day);
                    s.availability.update(day, s.agenda.meetings());
                    s.meeting_status = Badge::new("Local time");
                }
                if let Some(slot) = s.availability.take_selection() {
                    s.meeting_status = Badge::new(format!(
                        "Proposed   {:02}:{:02} – {:02}:{:02}",
                        slot.start / 60,
                        slot.start % 60,
                        slot.end / 60,
                        slot.end % 60
                    ));
                }
                if let Some(action) = action {
                    s.meeting_status = Badge::new(match action {
                        AgendaAction::Join(_) => "Join requested".to_owned(),
                        AgendaAction::Respond(_, answer) => format!("{answer:?} locally"),
                    })
                    .with_live(LivePoliteness::Polite);
                }
            }
            11 => {
                if let Some(id) = s.threads.take_opened() {
                    s.review_index = match id.as_str() {
                        "pins" => 1,
                        "offline" => 2,
                        "icons" => 3,
                        "contrast" => 4,
                        _ => 0,
                    };
                }
                s.threads.take_toggled();
                while s.reviews[s.review_index].take_event().is_some() {}
            }
            15 => extra.request_tick |= s.media.go_on(),
            _ => {}
        }
        extra
    }
}

impl Widget for GalleryApp {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        if self.fit && !c.max_height.is_finite() {
            return Size::new(c.max_width, self.content);
        }
        c.constrain(Size::new(WIDTH as f32, HEIGHT as f32))
    }
    // The film and the document begin their work when their page is opened, without an event.
    fn wants_tick(&self) -> bool {
        match self.page() {
            15 => self.samples.media.wants_tick(),
            page @ 16.. => self.seen(page).any(Widget::wants_tick),
            _ => false,
        }
    }
    fn layout(&mut self, r: Rect, host: &UiContext<'_>) -> LayoutNode {
        self.sync_motion(host);
        if let Some(film) = self.film() {
            return film.layout(r.inflate(r.x.min(r.y)), host);
        }
        if GLANCE && SECTIONS[self.page()].0 == "glance" {
            self.show_shelf(self.page());
        }
        // The native widget host insets its root on all sides. Own the full
        // window, including that gutter, so sheets and scrims reach the edges.
        let screen = r.inflate(r.x.min(r.y));
        // The lower edge stays, since the page scrolls out from under what the system draws there.
        let safe = overlay::safe_area();
        let window = screen.inset(Insets { bottom: 0., ..safe });
        let ctx = &UiContext {
            theme: &self.active_theme,
            focused: self.focused(),
            ..*host
        };
        let t = ctx.theme;
        let s = t.spacing;
        let single = ctx.compact
            || window.width < 900.
            || matches!(
                SECTIONS[self.page()].0,
                "scenes" | "scene3d" | "booking" | "craft" | "film" | "day" | "desks"
            );
        let navigation = Navigation::fit(window.width, ctx);
        let tight = navigation == Navigation::Sideways || navigation.columns() < SECTIONS.len();
        if navigation != self.navigation {
            let tabs = navigation.tabs(self.tabs.selected().unwrap_or("themes"));
            if self.focus == Some(self.tabs.id()) {
                self.focus = Some(tabs.id());
            }
            self.tabs = tabs;
            self.header = PageHeader::new(if tight {
                "Gallery"
            } else {
                "rusty-gui Gallery"
            });
            self.navigation = navigation;
        }
        let margin = if tight { s.s3 } else { s.s8 };
        let x = window.x + margin;
        let width = window.width - 2. * margin;
        let h = ctx
            .control_height()
            .max(font::line_height(t.type_scale.display));
        // On a phone the page takes its header along.
        let gone = if ctx.compact { self.scroll } else { 0. };
        let y = window.y + if ctx.compact { s.s2 } else { s.s4 } - gone;
        let loose = Constraints::loose(Size::new(width, h));
        let button = self.mode.measure(loose, ctx);
        let mode = Rect::new(x + width - button.width, y, button.width, h);
        let mut size = self.badge.measure(loose, ctx);
        let words = font::measure_text("Gallery", t.type_scale.display, FontWeight::Medium);
        let room = mode.x - s.s3 - size.width - s.s2 - x;
        if room < words.width {
            // The name of the page comes before that of the theme.
            size = Size::ZERO;
        }
        let badge = Rect::new(
            mode.x - size.width - s.s3,
            y + (h - size.height) * 0.5,
            size.width,
            size.height,
        );
        let title = Rect::new(x, y, badge.x - x - s.s2, h);
        let nav = Rect::new(
            x,
            y + h + if ctx.compact { s.touch_gap } else { s.s3 },
            width,
            if tight {
                self.tabs.measure(limits(width), ctx).height
            } else {
                ctx.control_height().max(t.control_heights.lg)
            },
        );
        let mut root = LayoutNode::new(self.id, "Gallery", WidgetRole::Container, screen)
            .with_children(vec![
                self.header.layout(title, ctx),
                self.mode.layout(mode, ctx),
                self.tabs.layout(nav, ctx),
            ]);
        let theme = self.badge.layout(badge, ctx);
        self.badge_shown = !badge.is_empty();
        if self.badge_shown {
            root.children.insert(1, theme);
        }
        self.stops = vec![(self.tabs.id(), nav), (self.mode.id(), mode)];
        let under = if self.inline {
            root.children.clear();
            self.stops.clear();
            window.y - gone
        } else {
            nav.bottom() + s.s1
        };
        if ctx.compact {
            // It leaves over the upper edge.
            let place = Rect::new(window.x, window.y, window.width, (under - window.y).max(0.));
            let parts = std::mem::take(&mut root.children);
            let seen = |n: &LayoutNode| n.bounds.bottom() > window.y;
            root.children = vec![
                LayoutNode::new(self.top_id, "Top", WidgetRole::Container, place)
                    .with_clip_policy(ClipPolicy::ScrollViewport)
                    .with_children(parts.into_iter().filter(seen).collect()),
            ];
        }
        let top = under.max(window.y);
        let previous = (self.body.bottom(), self.body.width);
        self.window = window;
        self.body = Rect::new(window.x, top, window.width, (window.bottom() - top).max(0.));
        let page = self.page();
        // Build thumbnails only on the first visit. Keep the user's place on later visits.
        if BASE && page == 12 && self.pages[page][0].is_empty() {
            self.pages[page][0].push(panel(
                "",
                vec![full(Item::Browser(Box::new(browser::sample(t))))],
            ));
        }
        // The samples of a page, and how many of them stand in its first column.
        let half = |samples: &'static [Sample]| Some((samples, samples.len().div_ceil(2)));
        let samples = match SECTIONS[page].0 {
            "workbench" if WORK => Some((&workbench::SAMPLES[..], 6)),
            "voice" if WORK => Some((&voice::SAMPLES[..], 2)),
            "figures" if SHOWS => Some((&figures::SAMPLES[..], 3)),
            "fields" if SHOWS => Some((&fields::SAMPLES[..], 4)),
            "guides" if WORK => Some((&guides::SAMPLES[..], 3)),
            "desks" if holds("desks") => half(desks::SAMPLES),
            "studio" if SHOWS => half(studio::SAMPLES),
            "agents" if WORK => half(&agents::SAMPLES),
            "charts" if SHOWS => half(charts::SAMPLES),
            "scenes" if SHOWS => half(scenes::SAMPLES),
            "scene3d" if SHOWS => half(SCENE_SAMPLE),
            "parts" if SHOWS => Some((&parts::SAMPLES[..parts::MAIN], 5)),
            "booking" if SHOWS => half(&parts::APP),
            "craft" if TOOLS => half(&craft::SAMPLES[..craft::MAIN]),
            "film" if TOOLS => half(&craft::APP),
            "day" if CARDS => half(&day::APP),
            _ => None,
        };
        if let Some((samples, first)) = samples.filter(|_| self.pages[page][0].is_empty()) {
            let extra = if WORK && page == 19 {
                messages::SAMPLES
            } else {
                &[]
            };
            for (i, (_, make)) in samples.iter().chain(extra).enumerate() {
                let sample = make();
                if matches!(SECTIONS[page].0, "booking" | "film" | "day" | "scene3d") {
                    self.samples.whole = Some(sample.id());
                }
                let sample = Item::Ambient(sample, Rect::ZERO);
                self.pages[page][usize::from(i >= first)].push(panel("", vec![full(sample)]));
            }
        }
        let glance = SECTIONS[page].0 == "glance";
        if BASE && page == 15 && self.pages[page][0].is_empty() {
            self.samples.media.begin();
            self.pages[page] = media::page();
        }
        let centered = matches!(page, 5 | 8 | 9 | 10) || SECTIONS[page].0 == "agents";
        let single = single || centered || glance || page == 12;
        let available = width;
        let width = if centered {
            width.min(s.s8 * 25.)
        } else {
            width
        };
        let x = x + (available - width) * 0.5;
        for w in &mut self.samples.drafts {
            w.set_viewport(self.body)
        }
        self.samples.model.set_viewport(self.body);
        self.samples.permission.set_viewport(self.body);
        let gap = if single { s.s4 } else { s.s6 };
        let column = if single { width } else { (width - gap) * 0.5 };
        self.samples.menu.set_viewport(self.body);
        self.samples.date.set_viewport(self.body);
        self.samples.pick.set_viewport(self.body);
        self.samples.teammate.set_viewport(self.body);
        self.samples.docs.set_viewport(self.body);
        self.samples.tooltip.set_viewport(self.body);
        let mut body = LayoutNode::new(self.body_id, "Examples", WidgetRole::Container, self.body)
            .with_clip_policy(ClipPolicy::ScrollViewport);
        let start = under + if ctx.compact { s.s2 } else { s.s5 } + gone - self.scroll;
        let mut y = start;
        let mut bottom = start;
        // What fills the window has a height of its own here, as the window follows the samples.
        let room = if self.fit {
            Self::FIT * 0.7
        } else {
            // The header leaves on a phone, and nothing may grow because of that.
            (window.bottom() - under - gone).max(0.)
        };
        let mut shown = 0;
        'page: for (i, panels) in self.pages[page].iter_mut().enumerate() {
            let left = if single {
                x
            } else {
                y = start;
                x + i as f32 * (column + gap)
            };
            for panel in panels {
                let stops = self.stops.len();
                let node = panel.layout(
                    Point::new(left, y),
                    column,
                    room,
                    &mut self.samples,
                    ctx,
                    &mut self.stops,
                );
                // Whole samples only. The chooser of the glance cards does not count as one.
                if self.fit && shown > 0 && node.bounds.bottom() - start > Self::FIT {
                    self.stops.truncate(stops);
                    break 'page;
                }
                shown += usize::from(node.bounds.height > s.s8 * 3.);
                if page == 4 {
                    for child in &node.children {
                        if child.id == self.samples.hint.id() {
                            body.children
                                .push(self.samples.tooltip.layout(child.bounds, ctx));
                        }
                        if child.id == self.samples.covered.id() {
                            body.children
                                .push(self.samples.cover.layout(child.bounds, ctx));
                        }
                    }
                }
                y = node.bounds.bottom() + gap;
                bottom = bottom.max(y);
                body.children.push(node);
            }
        }
        self.max_scroll = (bottom + self.scroll + safe.bottom - window.bottom()).max(0.);
        if self.fit {
            self.content = (bottom - gap + s.s2 - window.y).max(0.).ceil();
            self.max_scroll = 0.;
        }
        // The on-screen keyboard may shrink the viewport after the user taps
        // an editor. Reveal it once per resize, without fighting manual scroll.
        let smaller = self.body.bottom() < previous.0 || self.body.width != previous.1;
        if smaller && self.body.height > 0. {
            if let Some((_, field)) = self
                .stops
                .iter()
                .skip(2)
                .find(|(id, _)| Some(*id) == self.focus)
            {
                let mut target = field.inflate(s.s2);
                if target.height > self.body.height {
                    target = self.ime_cursor_rect(host).unwrap_or(*field).inflate(s.s2);
                }
                let delta = (target.y - self.body.y).min(0.)
                    + (target.bottom() - self.body.bottom()).max(0.);
                let next = (self.scroll + delta).clamp(0., self.max_scroll);
                if (next - self.scroll).abs() > 0.01 {
                    self.scroll = next;
                    return self.layout(r, host);
                }
            }
        }
        if self.scroll > self.max_scroll + 0.01 {
            self.scroll = self.max_scroll;
            return self.layout(r, host);
        }
        root.children.push(body);
        if self.prompt.is_open() {
            root.children.push(self.prompt.layout(screen, ctx));
        }
        if self.dialog.is_open() {
            root.children.push(self.dialog.layout(screen, ctx));
        }
        if self.sheet.is_open() {
            root.children.push(self.sheet.layout(screen, ctx));
        }
        root
    }
    fn paint(&self, c: &mut Canvas<'_>, host: &UiContext<'_>) {
        let ctx = &UiContext {
            theme: &self.active_theme,
            focused: self.focused(),
            ..*host
        };
        if self.samples.media.whole {
            return self.samples.media.player.paint(c, &self.film_context(host));
        }
        let t = ctx.theme;
        // Fill rather than clear so a recorded gallery stays capturable as a reusable fragment.
        c.fill_rect(c.current_clip(), t.palette.bg);
        if !self.inline {
            c.push_clip(self.window);
            self.header.paint(c, ctx);
            if self.badge_shown {
                self.badge.paint(c, ctx);
            }
            self.mode.paint(c, ctx);
            self.tabs.paint(c, ctx);
            c.pop_clip();
        }
        let b = self.body;
        c.fill_rect(
            Rect::new(b.x, b.y, b.width, t.border_width()),
            t.palette.border_subtle,
        );
        let popup = self.popup();
        c.push_clip(b);
        for p in self.pages[self.page()].iter().flatten() {
            if b.intersection(&p.rect).is_some() {
                p.paint(c, ctx, &self.samples, popup.map(Widget::id));
            }
        }
        if self.page() == 4 {
            self.samples.cover.paint(c, ctx);
            self.samples.tooltip.paint(c, ctx);
        }
        if let Some(w) = popup {
            w.paint(c, ctx);
        }
        if t.motion.is_lively() && self.entrance.active() {
            c.fill_rect(
                b,
                t.palette.bg.with_alpha((1. - self.entrance.value()) * 0.45),
            );
        }
        c.pop_clip();
        if self.max_scroll > 0. {
            let h = b.height * b.height / (b.height + self.max_scroll);
            let s = t.spacing;
            let r = Rect::new(
                b.right() - s.s2,
                b.y + (b.height - h) * self.scroll / self.max_scroll,
                s.s1,
                h,
            );
            c.fill_rounded_rect(r, CornerRadii::all(t.radii.pill), t.palette.border_strong);
        }
        self.prompt.paint(c, ctx);
        self.dialog.paint(c, ctx);
        self.sheet.paint(c, ctx);
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        host: &UiContext<'_>,
    ) -> EventResponse {
        self.sync_motion(host);
        let page = self.page();
        let film = self.film_context(host).focused;
        if let Some(player) = self.film() {
            let sub = UiContext {
                focused: film,
                ..*host
            };
            let response = player.handle_accessibility_action(target, action, &sub);
            self.samples.media.go_on();
            return response.merge(EventResponse::HANDLED_REPAINT);
        }
        let ctx = &UiContext {
            theme: &self.active_theme,
            ..*host
        };
        let mut hit: Option<(WidgetId, EventResponse)> = None;
        let mut try_widget = |w: &mut dyn Widget| {
            if hit.is_none() {
                let r = w.handle_accessibility_action(target, action, ctx);
                if r.handled || r.needs_repaint || r.request_focus {
                    hit = Some((w.id(), r));
                }
            }
        };
        try_widget(&mut self.dialog);
        try_widget(&mut self.sheet);
        try_widget(&mut self.prompt);
        try_widget(&mut self.tabs);
        try_widget(&mut self.mode);
        for item in self.pages[page]
            .iter_mut()
            .flatten()
            .flat_map(|p| &mut p.rows)
            .flat_map(|r| &mut r.items)
        {
            try_widget(item.get_mut(&mut self.samples));
        }
        match hit {
            Some((id, response)) => {
                if response.request_focus {
                    self.focus = Some(id);
                }
                response.merge(self.actions(host))
            }
            None => EventResponse::IGNORED,
        }
    }
    fn ime_cursor_rect(&self, host: &UiContext<'_>) -> Option<Rect> {
        let ctx = UiContext {
            theme: &self.active_theme,
            focused: self.focused(),
            ..*host
        };
        self.pages[self.page()]
            .iter()
            .flatten()
            .flat_map(|p| &p.rows)
            .flat_map(|r| &r.items)
            .map(|i| i.get(&self.samples))
            .find(|w| ctx.is_focused(w.id()))
            .and_then(|w| w.ime_cursor_rect(&ctx))
    }
    fn handle_event(&mut self, e: &Event, host: &UiContext<'_>) -> EventResponse {
        self.sync_motion(host);
        let page = self.page();
        let ctx = &UiContext {
            theme: &self.active_theme,
            focused: self.focused(),
            ..*host
        };
        if self.samples.media.whole {
            let film = UiContext {
                focused: host.focused.map(|_| self.samples.media.player.id()),
                ..*ctx
            };
            let mut response = self.samples.media.player.handle_event(e, &film);
            response.request_tick |= self.samples.media.go_on();
            response.needs_repaint |= !self.samples.media.whole;
            return response;
        }
        if self.dialog.is_open() || self.sheet.is_open() {
            let response = if self.dialog.is_open() {
                self.dialog.handle_event(e, ctx)
            } else {
                self.sheet.handle_event(e, ctx)
            };
            // The host focuses the gallery. Keep the opener as the internal
            // focus target while the modal temporarily owns keyboard input.
            return EventResponse {
                release_focus: false,
                request_focus: true,
                ..response
            };
        }
        let popup = self.popup().map(Widget::id);
        // In an embedded guide, leave a vertical wheel to the surrounding
        // page. The standalone view and regular gallery keep cursor zoom.
        if self.fit
            && SECTIONS[page].0 == "scene3d"
            && popup.is_none()
            && matches!(e, Event::Scroll { delta_x: 0., .. })
        {
            return EventResponse::IGNORED;
        }
        let tab = matches!(e, Event::KeyDown { key: Key::Tab, .. });
        // A sample that Tab leaves lets go of the keyboard. The next stop is counted from it.
        let left = self.focus;
        let mut response = EventResponse::IGNORED;
        let mut target = None;
        if self.prompt.is_open() {
            response = self.prompt.handle_event(e, ctx);
            if response.request_focus {
                target = Some(self.prompt.id());
            }
        }
        let mut deliver = |w: &mut dyn Widget, ev: &Event| {
            let result = w.handle_event(ev, ctx);
            if result.request_focus {
                target = Some(w.id());
            }
            result
        };
        if !response.handled {
            let mut items = self.pages[page].iter_mut().flatten();
            if let Some(w) = items
                .by_ref()
                .flat_map(|p| &mut p.rows)
                .flat_map(|r| &mut r.items)
                .find_map(|item| match item {
                    Item::Ambient(w, _) if Some(w.id()) == popup => Some(w),
                    _ => None,
                })
            {
                response = deliver(w.as_mut(), e).merge(EventResponse {
                    handled: !matches!(e, Event::Tick { .. }),
                    ..EventResponse::IGNORED
                });
            } else if let Some(id) = popup {
                let s = &mut self.samples;
                let w: &mut dyn Widget = if id == s.menu.id() {
                    &mut s.menu
                } else if id == s.docs.id() {
                    &mut s.docs
                } else if id == s.teammate.id() {
                    &mut s.teammate
                } else if id == s.date.id() {
                    &mut s.date
                } else if id == s.model.id() {
                    &mut s.model
                } else if id == s.permission.id() {
                    &mut s.permission
                } else if let Some(d) = s.drafts.iter_mut().find(|d| d.id() == id) {
                    d
                } else {
                    &mut s.pick
                };
                response = response.merge(deliver(w, e));
            }
        }
        if !response.handled {
            if !self.inline {
                response = response
                    .merge(deliver(&mut self.tabs, e))
                    .merge(deliver(&mut self.mode, e));
            }
            // A scrolled-off control must never receive a press in the header.
            // Moves and releases still cancel captured presses on leaving the body.
            let outside = Point::new(self.body.x - self.active_theme.spacing.s8, self.body.y);
            let routed = match *e {
                Event::PointerMove(pos) if !self.body.contains(pos) => Event::PointerMove(outside),
                Event::PointerUp {
                    pos,
                    button,
                    modifiers,
                } if !self.body.contains(pos) => Event::PointerUp {
                    pos: outside,
                    button,
                    modifiers,
                },
                Event::PointerDown { pos, .. } | Event::MultiClick { pos, .. }
                    if !self.body.contains(pos) =>
                {
                    Event::FocusLost
                }
                _ => e.clone(),
            };
            for item in self.pages[page]
                .iter_mut()
                .flatten()
                .flat_map(|p| &mut p.rows)
                .flat_map(|r| &mut r.items)
            {
                if let Item::Ambient(_, bounds) = item {
                    if bounds.intersection(&self.body).is_none() {
                        continue;
                    }
                }
                let w = item.get_mut(&mut self.samples);
                // Tab belongs to the control with the keyboard. Where none has it, the first
                // stop of the page is chosen below.
                if tab && !ctx.is_focused(w.id()) {
                    continue;
                }
                if Some(w.id()) != popup {
                    response = response.merge(deliver(w, &routed));
                }
            }
            if page == 4 {
                response = response.merge(deliver(&mut self.samples.tooltip, &routed));
            }
        }
        if target.is_some()
            || response.release_focus
            || matches!(e, Event::PointerDown { .. } | Event::FocusLost)
        {
            self.focus = target;
        }
        if !response.handled && popup.is_none() {
            let delta = match *e {
                Event::Scroll { pos, delta_y, .. } if self.body.contains(pos) || host.compact => {
                    delta_y
                }
                Event::KeyDown {
                    key: Key::PageDown, ..
                } => self.body.height * 0.85,
                Event::KeyDown {
                    key: Key::PageUp, ..
                } => -self.body.height * 0.85,
                _ => 0.,
            };
            let next = (self.scroll + delta).clamp(0., self.max_scroll);
            if next != self.scroll {
                self.scroll = next;
                response = EventResponse::HANDLED_REPAINT;
            }
        }
        if let Event::KeyDown {
            key: Key::Tab,
            modifiers,
            ..
        } = e
        {
            if !response.handled {
                if self.inline && left.is_some() {
                    self.focus = None;
                    return EventResponse {
                        release_focus: true,
                        needs_repaint: true,
                        ..EventResponse::IGNORED
                    };
                }
                let n = self.stops.len();
                let i = self.stops.iter().position(|&(id, _)| Some(id) == left);
                let next = if modifiers.shift {
                    (i.unwrap_or_default() + n - 1) % n
                } else {
                    i.map_or(0, |i| (i + 1) % n)
                };
                let (id, r) = self.stops[next];
                self.focus = Some(id);
                if self.inline || next >= 2 {
                    let r = r.inflate(self.active_theme.spacing.s2);
                    let dy = if r.height > self.body.height {
                        r.y - self.body.y
                    } else {
                        (r.y - self.body.y).min(0.) + (r.bottom() - self.body.bottom()).max(0.)
                    };
                    self.scroll = (self.scroll + dy).clamp(0., self.max_scroll);
                } else if host.compact {
                    // The header is at the start of the page.
                    self.scroll = 0.;
                }
                let next_ctx = UiContext {
                    theme: &self.active_theme,
                    focused: Some(id),
                    ..*host
                };
                stage::enter(modifiers.shift);
                let mut gained = EventResponse::IGNORED;
                for item in self.pages[page]
                    .iter_mut()
                    .flatten()
                    .flat_map(|p| &mut p.rows)
                    .flat_map(|r| &mut r.items)
                {
                    let w = item.get_mut(&mut self.samples);
                    if w.id() == id {
                        gained = w.handle_event(&Event::FocusGained, &next_ctx);
                        break;
                    }
                }
                response = EventResponse::HANDLED_REPAINT.merge(gained);
            }
        }
        response = response.merge(self.actions(host));
        // A scroll or resize can bring an idle loading sample into view. Check
        // once after layout so newly visible indicators can request frames.
        if self.active_theme.motion.is_lively()
            && self.page() == 3
            && matches!(
                e,
                Event::Scroll { .. }
                    | Event::KeyDown {
                        key: Key::PageDown | Key::PageUp,
                        ..
                    }
                    | Event::Resize(_)
            )
        {
            response.request_tick = true;
        }
        let motion = &self.active_theme.motion;
        if !motion.is_lively() || matches!(e, Event::KeyDown { .. } | Event::FocusLost) {
            self.entrance.snap_to(1.)
        } else if self.page() != page {
            self.entrance.snap_to(0.);
            self.entrance.set_target(1., motion);
        }
        if self.entrance.active() {
            if let Event::Tick { dt_ms } = e {
                self.entrance.advance(*dt_ms, motion);
            }
            response.needs_repaint = true;
            response.request_tick |= self.entrance.active();
        }
        EventResponse {
            request_focus: self.focus.is_some() && host.focused != Some(self.id),
            release_focus: self.focus.is_none() && host.focused == Some(self.id),
            ..response
        }
    }
}

/// Waits until the document on the media page is there, at most five seconds.
pub(crate) fn settle(host: &mut HeadlessHost<GalleryApp>) {
    host.layout();
    let start = std::time::Instant::now();
    while host.widget.samples.media.is_reading() && start.elapsed().as_secs() < 5 {
        std::thread::sleep(std::time::Duration::from_millis(4));
        host.dispatch(&Event::Tick { dt_ms: 100. });
        host.layout();
    }
}

/// Run the desktop gallery or save an audited two-times snapshot.
pub fn main() -> Result<(), Box<dyn std::error::Error>> {
    run("themes")
}
/// Start at the requested page, allowing the command line to override it.
pub fn run(default: &str) -> Result<(), Box<dyn std::error::Error>> {
    if let Some(route) = std::env::args().skip_while(|arg| arg != "--section").nth(1) {
        if let Some(show) = standalone(&route) {
            return show();
        }
    }
    let mut args = std::env::args().skip(1);
    let mut section = default.to_owned();
    let mut mode = ThemeMode::Dark;
    let mut snapshot = None;
    let mut compact = false;
    let mut circle = false;
    let mut lively = false;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--snapshot" => snapshot = Some(args.next().ok_or("Missing PNG path")?),
            "--light" => mode = ThemeMode::Light,
            "--compact" => compact = true,
            "--circle" => circle = true,
            "--lively" => lively = true,
            "--section" => {
                section = args
                    .next()
                    .filter(|name| {
                        SECTIONS.iter().any(|&(id, _, _)| id == name)
                            || glance::shelf(name).is_some()
                    })
                    .ok_or("Unknown gallery section")?
            }
            _ => return Err(format!("Unknown argument {arg}").into()),
        }
    }
    let mut gallery = if circle || lively {
        GalleryApp::launch(&section, mode, circle, lively)
    } else {
        GalleryApp::new(&section, mode)
    };
    let width = if compact { 390 } else { WIDTH };
    let theme = gallery.active_theme.clone();
    if let Some(path) = snapshot {
        let mut host = HeadlessHost::new(gallery, theme, width, HEIGHT, 2., compact)
            .with_padding(Insets::all(0.));
        let findings = host.audit();
        assert!(findings.is_empty(), "{findings:#?}");
        settle(&mut host);
        host.render_to_png(path)?;
    } else {
        gallery.samples.media.plays = true;
        run_window(
            WindowConfig::desktop("rusty-gui Gallery", width, HEIGHT, theme),
            gallery,
        )?;
    }
    Ok(())
}

// Full-window examples have their own navigation and scrolling.
type Example = fn() -> Result<(), Box<dyn std::error::Error>>;
fn standalone(route: &str) -> Option<Example> {
    match route {
        "conflict_choices" => Some(conflict_choices::main),
        "file_collection" => Some(file_collection::main),
        "form_modal" => Some(form_modal::main),
        "log_view" => Some(log_view::main),
        "matrix_view" => Some(matrix_view::main),
        "theme_tile" => Some(theme_tile::main),
        _ => None,
    }
}
