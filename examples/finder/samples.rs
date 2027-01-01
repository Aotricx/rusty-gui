//! Examples used for the preview, the picture and the code listing.
use super::Sample;
use crate::glance;
use rusty_gui::{prelude::*, *};

pub fn samples() -> Vec<Sample> {
    let mut list = Vec::new();
    macro_rules! sample {
        ($name:ident, $words:literal, $make:expr) => {
            list.push(Sample {
                name: stringify!($name),
                words: $words,
                code: stringify!($make),
                shelf: None,
                disabled: None,
                make: |_, _| Box::new($make),
            });
        };
    }
    macro_rules! control {
        ($name:ident, $words:literal, $make:expr) => {
            list.push(Sample {
                name: stringify!($name),
                words: $words,
                code: stringify!($make),
                shelf: None,
                disabled: Some(|| Box::new($make.with_disabled(true))),
                make: |_, _| Box::new($make),
            });
        };
    }
    // The live example has the gallery's readings and timers. Check that the shorter
    // expression on the page really constructs the named type.
    macro_rules! card {
        ($name:ident, $words:literal, $shelf:ident, $route:literal, $make:expr) => {
            let _: fn() -> $name = || $make;
            let make = glance::$shelf::SAMPLES
                .iter()
                .find(|(key, _)| *key == $route)
                .unwrap_or_else(|| panic!("Missing gallery sample for {}", stringify!($name)))
                .1;
            list.push(Sample {
                name: stringify!($name),
                words: $words,
                code: stringify!($make),
                shelf: Some(stringify!($shelf)),
                disabled: None,
                make,
            });
        };
    }
    control!(Button, "", Button::new("Save changes"));
    sample!(
        ActionStrip,
        "",
        ActionStrip::new()
            .action("edit", "Edit", None, false)
            .action("save", "Save", None, false)
    );
    sample!(
        RevealActions,
        "",
        RevealActions::new(Button::new("Open"), Button::new("Copy"))
    );
    control!(IconButton, "", IconButton::new(IconName::Plus, "Add"));
    control!(
        TextBox,
        "TextField text field single line input",
        TextBox::new().with_label("Name").with_placeholder("Ada")
    );
    control!(
        SecureInput,
        "password login secret pin",
        SecureInput::new("Key")
    );
    control!(PromptInput, "", PromptInput::new());
    control!(
        TextEditor,
        "textarea multiline",
        TextEditor::new()
            .with_label("Notes")
            .with_value("Field notes")
    );
    sample!(
        CodeEditor,
        "syntax highlighting",
        CodeEditor::new("fn main() {}", rusty_gui::syntax::Lang::Rust)
    );
    sample!(
        DiffView,
        "git changes compare files",
        DiffView::new(rusty_gui::diff::DiffModel::from_texts(
            "blue",
            "green",
            rusty_gui::diff::DiffOptions::default()
        ))
    );
    sample!(
        CommitGraph,
        "git branches history",
        CommitGraph::new(vec![rusty_gui::graph::Commit::new(
            "abc0123",
            &[],
            "Update guide"
        )])
    );
    sample!(
        SearchField,
        "magnifier find",
        SearchField::new().with_placeholder("Search files")
    );
    sample!(
        SuggestionList,
        "",
        SuggestionList::new(vec![Suggestion::new("coast", "Field guide")])
    );
    sample!(
        Completion,
        "",
        Completion::new(TextBox::new().with_label("Mention").with_value("@Ada"))
    );
    sample!(
        ComboBox,
        "autocomplete typeahead searchable options",
        ComboBox::new(["Orchid", "Rose"])
    );
    sample!(
        ModelSelector,
        "",
        ModelSelector::new(vec![ModelOption::new("swift", "Swift", "Atlas")])
    );
    sample!(
        ModelPicker,
        "",
        ModelPicker::new(vec![ModelRoute::new("atlas", "Atlas", "pro", "Atlas Pro")])
    );
    control!(
        PickList,
        "dropdown select drop down options",
        PickList::new(["Oak", "Ash", "Elm"]).with_placeholder("Choose a tree")
    );
    sample!(FormRow, "", FormRow::new("Name", TextBox::new()));
    sample!(DatePicker, "pick date calendar input", DatePicker::new());
    control!(
        Checkbox,
        "check box tick",
        Checkbox::new("Send alerts").with_checked(true)
    );
    control!(
        Radio,
        "radio button",
        Radio::new("Private").with_selected(true)
    );
    control!(
        Switch,
        "toggle on off",
        Switch::new("Auto-save").with_checked(true)
    );
    control!(
        Slider,
        "OrientedSlider volume knob",
        Slider::new(0., 100., 62.).with_label("Volume")
    );
    control!(
        VerticalSlider,
        "",
        VerticalSlider::new(0., 100., 62.).with_label("Volume")
    );
    sample!(
        ColorPicker,
        "colour palette swatch",
        ColorPicker::new(Color::BLACK)
    );
    sample!(ThemeSelector, "", ThemeSelector::new());
    sample!(
        ThemeTile,
        "",
        ThemeTile::new("ice", "Ice", Theme::default_light().palette)
    );
    sample!(
        SegmentedControl,
        "",
        SegmentedControl::new(vec![
            SegmentOption::new("yes", "Yes"),
            SegmentOption::new("no", "No"),
        ])
    );
    sample!(
        NavigationTree,
        "",
        NavigationTree::new([NavigationNode::new("archive", "Archive")])
    );
    sample!(
        NavStrip,
        "",
        NavStrip::new([NavItem::new("mail", "Inbox", IconName::Bell)])
    );
    sample!(
        Tabs,
        "tabbed navigation",
        Tabs::new(vec![
            TabItem::new("day", "Day"),
            TabItem::new("week", "Week")
        ])
    );
    sample!(Pages, "", Pages::new().push("start", Text::new("Home")));
    sample!(
        DocumentTabs,
        "",
        DocumentTabs::new(vec![DocumentTab::new("note", "Notes").with_dirty(true)])
    );
    sample!(
        MenuBar,
        "",
        MenuBar::new([("File", vec![MenuItem::action("open", "Open")])])
    );
    sample!(
        ContextMenu,
        "right click",
        ContextMenu::new(Button::new("File"), [MenuItem::action("open", "Open")])
    );
    sample!(
        MenuButton,
        "",
        MenuButton::new("Actions", [MenuItem::action("edit", "Edit")])
    );
    sample!(Scrollable, "", Scrollable::new(Text::new("Notes")));
    sample!(
        VirtualList,
        "infinite scrolling",
        VirtualList::new(3, |n| format!("Row {n}"))
    );
    sample!(
        WidgetList,
        "",
        WidgetList::new(1..4, |n| Text::new(format!("Row {n}")))
    );
    control!(
        DragList,
        "",
        DragList::new(vec![
            DragItem::new("a", "Apple"),
            DragItem::new("b", "Banana")
        ])
    );
    sample!(
        DragArea,
        "",
        DragArea::new(Button::new("Drag"), |_| vec!["item".into()], Vec::new)
    );
    sample!(
        FileBrowser,
        "file explorer folders",
        FileBrowser::new(
            "Project",
            vec![BrowserEntry::file(
                "notes.txt",
                "1 KB",
                FileContent::Unknown
            )]
        )
    );
    sample!(
        FileTree,
        "",
        FileTree::new(vec![FileNode::file("oak"), FileNode::file("ash")])
    );
    sample!(
        ThreadSidebar,
        "",
        ThreadSidebar::new(vec![ThreadGroup::new(
            "team",
            "Team",
            vec![ThreadEntry::new("map", "Maps", ActivityState::Working)]
        )])
    );
    sample!(
        ChangeReview,
        "",
        ChangeReview::new(vec![ReviewFile::new("main.rs", vec![])])
    );
    sample!(
        DesktopView,
        "",
        DesktopView::new("Desktop", AgentPointer::new("Agent"))
    );
    sample!(ControlBar, "", ControlBar::new());
    sample!(DropZone, "", DropZone::new("Import"));
    sample!(
        MediaPlayer,
        "",
        MediaPlayer::new(
            "Lagoon",
            rusty_gui::media::Player::open_address("lagoon.mp4")
        )
    );
    sample!(
        PdfView,
        "document reader",
        PdfView::new(rusty_gui::pdf::PdfReader::from_bytes(
            include_bytes!("../pdf_view/lagoon.pdf").to_vec()
        ))
    );
    sample!(DocumentFrame, "", DocumentFrame::new("Survey"));
    sample!(PaneGrid, "", PaneGrid::new(Text::new("Files")));
    sample!(
        SplitView,
        "",
        SplitView::new(vec![ListRowItem::new("map", "Map")])
    );
    sample!(
        WrapRow,
        "",
        WrapRow::new()
            .push(Button::new("One"))
            .push(Button::new("Two"))
    );
    sample!(
        Row,
        "",
        Row::new().push(Text::new("Total")).push(Text::new("42"))
    );
    sample!(
        Column,
        "",
        Column::new()
            .push(Text::new("North"))
            .push(Text::new("South"))
    );
    sample!(
        Container,
        "",
        Container::new(Text::new("Notes")).with_surface()
    );
    sample!(Stack, "", Stack::new().push(Button::new("Share")));
    sample!(
        Grid,
        "",
        Grid::new(2)
            .push(Button::new("Red"))
            .push(Button::new("Blue"))
    );
    sample!(
        Responsive,
        "",
        Responsive::new(Text::new("Hi"), Text::new("Good morning"))
    );
    sample!(Rule, "", Rule::horizontal());
    sample!(
        Space,
        "",
        Row::new()
            .push(Text::new("Size"))
            .push(Space::fixed(24., 24.))
            .push(Text::new("Small"))
    );
    sample!(
        WindowRoot,
        "",
        WindowRoot::new(Container::new(Button::new("Start")))
    );
    sample!(
        Themer,
        "",
        Themer::new(Button::new("Day"), Theme::default_light())
    );
    sample!(
        MouseArea,
        "PointerArea ",
        MouseArea::new(Button::new("Move"))
    );
    sample!(Hover, "", Hover::new(Button::new("Hover")));
    sample!(Opaque, "", Opaque::new(Text::new("Cover")));
    sample!(Fade, "", Fade::new(Button::new("Details")));
    sample!(
        Slide,
        "",
        Slide::new(Button::new("Open"), SlideDirection::Up)
    );
    sample!(Collapse, "", Collapse::new(Button::new("Details")));
    sample!(
        Crossfade,
        "",
        Crossfade::new(Text::new("First"), Text::new("Next"))
    );
    sample!(Transition, "", Transition::new(0.72));
    sample!(Kept, "", Kept::new(Button::new("Send")));
    sample!(
        FileCollection,
        "",
        FileCollection::new(vec![FileItem {
            name: "Notes".into(),
            folder: true,
            detail: "3 files".into(),
            modified: "Today".into(),
            thumbnail: None
        }])
    );
    sample!(
        AdaptivePanel,
        "",
        AdaptivePanel::new("Review", Button::new("Accept"))
    );
    sample!(
        BalancedGrid,
        "",
        BalancedGrid::new().with_cell("a", Box::new(Button::new("Copy")))
    );
    sample!(
        PageColumns,
        "",
        PageColumns::new().column(PageColumn::new("Inbox", Text::new("Welcome")))
    );
    sample!(
        TabBar,
        "",
        TabBar::new([TabBarItem::new("Chats", IconName::Chat)])
    );
    sample!(PageStack, "", PageStack::new(Text::new("Home")));
    sample!(
        Pager,
        "",
        Pager::new()
            .push("Day", Text::new("Today"))
            .push("Week", Text::new("This week"))
    );
    sample!(PullToRefresh, "", PullToRefresh::new(Text::new("Inbox")));
    sample!(
        SwipeActions,
        "",
        SwipeActions::new(Button::new("A message"))
    );
    sample!(KeyBar, "", KeyBar::terminal(Terminal::new()));
    sample!(Text, "", Text::new("Hello, world"));
    sample!(FormatBar, "", FormatBar::new([FormatCommand::Link]));
    sample!(
        FormattedEditor,
        "",
        FormatBar::new([FormatCommand::Link]).with_editor(RichTextEditor::new())
    );
    sample!(RichTextEditor, "", RichTextEditor::new());
    sample!(
        RichText,
        "",
        RichText::new([TextSpan::new("View guide").link(1)])
    );
    sample!(LiveNote, "", LiveNote::new(SourceBlocks::parse("# Notes")));
    sample!(
        MarkdownView,
        "md rich document",
        MarkdownView::new("A **new** idea")
    );
    sample!(
        EmailView,
        "",
        EmailView::html("Notes", "Ada", "<b>Welcome</b>")
    );
    sample!(
        CodeBlock,
        "",
        CodeBlock::new(rusty_gui::markdown::Language::Rust, "let total = 42;")
    );
    sample!(Terminal, "console shell command prompt", {
        let mut t = Terminal::new();
        t.feed_bytes(b"$ echo hello\r\nhello");
        t
    });
    sample!(
        Card,
        "",
        Card::new()
            .with_title("Project")
            .with_subtitle("Field notes")
    );
    sample!(Tile, "", Tile::new("This week"));
    sample!(
        TileStrip,
        "",
        TileStrip::new(vec![
            Tile::new("Week"),
            Tile::new("Month"),
            Tile::new("Year"),
        ])
    );
    sample!(
        List,
        "",
        List::new(vec![
            ListRowItem::new("a", "Apple"),
            ListRowItem::new("b", "Berry")
        ])
    );
    sample!(
        ActionList,
        "",
        List::new(vec![ListRowItem::new("a", "Apple")]).with_actions()
    );
    sample!(
        MessageEnvelope,
        "",
        MessageEnvelope::new("ada", "Ada Lovelace", "Survey")
    );
    sample!(
        Table,
        "sort sorts sortable columns spreadsheet",
        Table::new(
            vec![TableColumn::new("pages", "Pages").with_sortable(true)],
            vec![
                TableRow::new("a", vec!["304".into()]),
                TableRow::new("b", vec!["128".into()])
            ]
        )
    );
    sample!(Badge, "", Badge::new("Draft"));
    sample!(Dot, "", Dot::new(Tone::Danger));
    sample!(Chip, "", Chip::new("All"));
    sample!(Notice, "", Notice::new("Heads up", "Message"));
    sample!(
        EmptyState,
        "",
        EmptyState::new("No drafts", "Create your first draft.")
    );
    sample!(Avatar, "", Avatar::new("Ada"));
    sample!(
        AvatarPair,
        "",
        AvatarPair::new(Avatar::new("Ada"), Avatar::new("Grace"))
    );
    sample!(PageHeader, "", PageHeader::new("More"));
    sample!(SectionTitle, "", SectionTitle::new("More"));
    sample!(Eyebrow, "", Eyebrow::new("Summary"));
    sample!(Toolbar, "", Toolbar::new(vec!["Add".into(), "Edit".into()]));
    sample!(
        Details,
        "",
        Details::new(vec![KeyValue::new("Team", "Research")])
    );
    sample!(
        ImageViewport,
        "",
        ImageViewport::new(std::sync::Arc::new(
            rusty_gui::scene::ImageData::from_solid(
                160,
                120,
                Theme::default_light().palette.accent
            )
        ))
        .with_alt("Blue swatch")
    );
    sample!(
        FilePreview,
        "",
        FilePreview::new("Originals.zip", "4 MB · Monday", FileContent::Unknown)
    );
    sample!(PictureBlock, "", PictureBlock::new("photo", "Map"));
    sample!(
        Image,
        "picture photo bitmap",
        Image::new(std::sync::Arc::new(
            rusty_gui::scene::ImageData::from_solid(
                160,
                120,
                Theme::default_light().palette.accent
            )
        ))
    );
    sample!(
        Svg,
        "",
        Svg::new(
            rusty_gui::svg::SvgDocument::parse(
                r#"<svg viewBox="0 0 32 32"><circle cx="16" cy="16" r="12"/></svg>"#
            )
            .unwrap_or_else(|_| panic!("Invalid SVG"))
            .into(),
            "Circle"
        )
    );
    sample!(AnimatedImage, "", AnimatedImage::new(b"GIF89a\x01\0\x01\0\x80\0\0\x10\x80\x90\x70\xe0\xb0!\xff\x0bNETSCAPE2.0\x03\x01\0\0\0!\xf9\x04\0\x32\0\0\0,\0\0\0\0\x01\0\x01\0\0\x02\x02D\x01\0!\xf9\x04\0\x32\0\0\0,\0\0\0\0\x01\0\x01\0\0\x02\x02L\x01\0;".to_vec()).unwrap_or_else(|_| panic!("Invalid GIF")).with_alt("Colour cycle"));
    sample!(
        QrCode,
        "",
        QrCode::new("https://example.com").unwrap_or_else(|_| panic!("Invalid QR code"))
    );
    sample!(VectorCanvas, "", {
        struct Art;
        impl CanvasProgram<()> for Art {
            type State = ();
            fn draw(&self, _: &(), frame: &mut Frame, theme: &Theme, bounds: Rect) {
                frame.fill(
                    &PathBuilder::new().circle(bounds.center(), 32.).build(),
                    Fill::new(theme.palette.accent),
                );
            }
        }
        VectorCanvas::new(Art)
    });
    sample!(Icon, "", Icon::new(IconName::Link));
    sample!(
        ConflictChoices,
        "",
        ConflictChoices::new(vec![ConflictPart::clean("Notes")])
    );
    sample!(
        MatrixView,
        "",
        MatrixView::new((3, 3), |r, c| Some(format!("{r},{c}")))
    );
    sample!(
        Sparkline,
        "",
        Sparkline::new([1., 4., 2., 7., 6.].map(Some).to_vec())
    );
    sample!(StatTile, "", StatTile::new("Coverage", "84 km"));
    sample!(Bars, "", Bars::new(vec![0.4, 0.9]));
    sample!(ProgressBar, "", ProgressBar::new(62., 100.));
    sample!(Meter, "", Meter::new(0.62).with_label("Storage"));
    sample!(
        RingGauge,
        "pie chart donut percentage",
        RingGauge::new(0.72).with_readout("72%")
    );
    sample!(DualRing, "", DualRing::new(0.8, 0.53));
    sample!(
        ProgressRing,
        "loading spinner busy",
        ProgressRing::new(None)
    );
    sample!(
        Heatmap,
        "",
        Heatmap::new(vec![vec![Some(0.5), Some(1.), None]])
    );
    sample!(
        UptimeStrip,
        "",
        UptimeStrip::new(vec![UptimeStatus::Up, UptimeStatus::Down])
    );
    sample!(
        Timeline,
        "",
        Timeline::new(vec![TimelineEvent::new("Imported", ActivityState::Done)])
    );
    sample!(Skeleton, "", Skeleton::new());
    sample!(SkeletonText, "", SkeletonText::new(3));
    sample!(StatusDot, "", StatusDot::new(ActivityState::Working));
    sample!(StatusPill, "", StatusPill::new(ActivityState::Working));
    sample!(
        ActivityRail,
        "",
        ActivityRail::new(vec![ActivityStep::new(
            1,
            "Read",
            "Notes",
            ActivityState::Done
        )])
    );
    sample!(
        AgentCard,
        "",
        AgentCard::new("Import", ActivityState::Working)
    );
    sample!(LogView, "", {
        let mut log = LogView::new();
        log.append([LogRecord::new("a", "09:30", "Info", "Ready")]);
        log
    });
    sample!(Conversation, "chat messages", {
        let mut chat = Conversation::new();
        chat.push(Message::user("Hello"));
        chat
    });
    sample!(Message, "", Message::user("See you tomorrow"));
    sample!(MessageActions, "", {
        let mut actions = MessageActions::standard().with_copy_text("Notes");
        actions.set_revealed(true);
        actions
    });
    sample!(StreamingText, "", StreamingText::new("A new answer"));
    sample!(
        Composer,
        "send message chat input",
        Composer::new(ComposerStyle::Command)
    );
    sample!(Suggestions, "", Suggestions::new(["Review changes"]));
    sample!(ReasoningEffort, "", ReasoningEffort::standard());
    sample!(ContextUsage, "", ContextUsage::new(12_400, 200_000));
    sample!(
        InlineCitation,
        "",
        InlineCitation::new(1, Citation::new("Guide", "https://example.com", "Maps"))
    );
    sample!(
        Sources,
        "",
        Sources::new(vec![Citation::new("Guide", "https://example.com", "Maps")])
    );
    sample!(
        ArtifactCard,
        "",
        ArtifactCard::markdown("Notes", "New **ideas**")
    );
    sample!(
        Subagent,
        "",
        Subagent::new("Researcher", "Reads the docs", ActivityState::Working)
    );
    sample!(AgentAvatar, "", AgentAvatar::new("agent-1"));
    sample!(
        ActivityIndicator,
        "",
        ActivityIndicator::new(IndicatorStyle::Dots)
    );
    sample!(AgentPointer, "", AgentPointer::new("Nova"));
    sample!(
        TestResults,
        "",
        TestResults::new(vec![TestSuite::new(
            "Smoke",
            vec![TestCase::passed("Login", 1.), TestCase::skipped("Settings")],
        )])
    );
    sample!(
        StackTrace,
        "",
        StackTrace::new(
            "Error",
            "Missing file",
            vec![StackFrame::new("open", "main.rs", Some(5), None)]
        )
    );
    sample!(VoiceSession, "", VoiceSession::new());
    sample!(Calendar, "month dates", Calendar::new());
    sample!(
        EventMonth,
        "",
        EventMonth::new(SimpleDate {
            year: 2026,
            month: 5,
            day: 14
        })
    );
    sample!(
        TimeGrid,
        "",
        TimeGrid::new([SimpleDate {
            year: 2026,
            month: 5,
            day: 14
        }])
    );
    sample!(
        TimeField,
        "time picker",
        TimeField::new((*rusty_gui::locale::current()).clone())
    );
    sample!(BusyRows, "", BusyRows::new(0..1440));
    sample!(Companion, "", Companion::new("Juniper"));
    sample!(
        CompanionBubble,
        "",
        CompanionBubble::new(Companion::new("Ada")).with_text("Ready?")
    );
    sample!(
        CompanionCrew,
        "",
        CompanionCrew::new([CrewMember::new("a", "Ada"), CrewMember::new("b", "Ben")])
    );
    sample!(
        CompanionPeek,
        "",
        CompanionPeek::new("Wren", SecureInput::new("Password"))
    );
    sample!(ReactionPicker, "", ReactionPicker::new(Reaction::ALL));
    sample!(ReactionBurst, "", ReactionBurst::new(Button::new("Like")));
    sample!(Celebration, "", Celebration::new("Done"));
    sample!(MoodMeter, "", MoodMeter::new(MoodScale::Load, 0.4));
    sample!(
        Confirmation,
        "",
        Confirmation::new("Publish", "Share this page?")
    );
    sample!(
        ResponseCompare,
        "",
        ResponseCompare::new(vec![
            ComparedAnswer::new("a", "Atlas").with_text("Hello"),
            ComparedAnswer::new("b", "Swift").with_text("Hi")
        ])
    );
    sample!(
        TokenView,
        "",
        TokenView::new(vec![ScoredToken::new("Hello", 0.9)])
    );
    sample!(PromptTemplate, "", PromptTemplate::new("Welcome {{name}}"));
    sample!(
        MemoryList,
        "",
        MemoryList::new(vec![MemoryEntry::new("style", "Short answers")])
    );
    sample!(ImageGeneration, "", ImageGeneration::new("A cat"));
    sample!(EvalBoard, "", EvalBoard::new(["One"]));
    sample!(
        HandoffGraph,
        "",
        HandoffGraph::new(vec![HandoffAgent::new("a", "Planner")], vec![])
    );
    sample!(
        ComputerSteps,
        "",
        ComputerSteps::new(vec![ComputerStep::new(StepAction::Click("Orders".into()))])
    );
    sample!(Plan, "", Plan::new("Build a map"));
    sample!(
        ContextMap,
        "",
        ContextMap::new(2048, vec![ContextPart::new("Notes", 1250)])
    );
    sample!(
        ToolWaterfall,
        "",
        ToolWaterfall::new(vec![ToolSpan::new("Read", 0, 400, ToolState::Pending)])
    );
    sample!(HandoffCard, "", HandoffCard::new("Scout", "Pick a route"));
    sample!(
        UsageStream,
        "",
        UsageStream::new(vec![UsageTurn::new("Atlas", 24, 128, None)])
    );
    sample!(
        VoiceTurns,
        "",
        VoiceTurns::new(vec![VoiceTurn::agent(2345, 800, "Wait")])
    );
    sample!(
        RetrievalView,
        "",
        RetrievalView::new("map", vec![Passage::new("a", "Guide", "City map")])
    );
    sample!(QuotaWindow, "", QuotaWindow::new("Daily"));
    sample!(CostMeter, "", CostMeter::new("Spend", 0.));
    sample!(ToolCall, "", ToolCall::new("Share", ToolState::Pending));
    sample!(
        ToolCatalog,
        "",
        ToolCatalog::new(vec![CatalogTool::new("read", "Files", "Read file")])
    );
    sample!(Orb, "", Orb::new());
    sample!(
        Waveform,
        "sound audio",
        Waveform::new().with_past([0.2, 0.4, 0.8, 0.65, 0.44, 0.73, 0.31, 0.1])
    );
    sample!(
        SoundTrack,
        "",
        SoundTrack::new(vec![0.5; 100], std::time::Duration::from_secs(180))
    );
    sample!(RecordButton, "", RecordButton::new());
    sample!(
        LiveCaptions,
        "",
        LiveCaptions::new([CaptionWord::new("Welcome", 0, 1000)])
    );
    sample!(
        WeatherPanel,
        "weather forecast rain sunshine",
        WeatherPanel::new([Forecast::new("Bay", 9, 17, Sky::Clear)])
    );
    sample!(
        WorldClock,
        "",
        WorldClock::new([LocalClock::new(
            "London",
            &rusty_gui::civil::TimeZone::fixed(0),
            1800007800
        )])
    );
    sample!(
        DaylightPanel,
        "ScenePanel ",
        DaylightPanel::new([SunDay::new("Today", 360, 1080, 570)])
    );
    sample!(
        TideChart,
        "",
        TideChart::new([TideLeg::new("Gull Sound", 430, 42, 815, 326)])
    );
    sample!(
        HabitGarden,
        "",
        HabitGarden::new([HabitWeek::new("Read", [10; 7], 15).with_first_weekday(1)])
    );
    sample!(
        EpisodePlayer,
        "",
        SoundTrack::new(vec![0.5; 100], std::time::Duration::from_secs(180))
            .with_chapters("Maps", [Chapter::new(std::time::Duration::ZERO, "Intro")])
    );
    sample!(
        PhotoPicker,
        "",
        PhotoPicker::new(
            std::sync::Arc::new(rusty_gui::scene::ImageData::from_solid(
                160,
                120,
                Theme::default_light().palette.accent
            )),
            [PhotoEdit::new(
                "Night",
                std::sync::Arc::new(rusty_gui::scene::ImageData::from_solid(
                    120,
                    120,
                    Theme::default_dark().palette.bg
                ))
            )]
        )
    );
    sample!(
        SeatPicker,
        "",
        SeatPicker::new("Van", [["1", "2", "3", "4"]])
    );
    sample!(
        Scoreboard,
        "sports points match",
        Scoreboard::new([MatchScore::new("Final", "Harbor", 2, "Ridge", 1)])
    );
    sample!(
        SeriesChart,
        "",
        SeriesChart::trends("Visits", [("Mill", vec![6., 15., 9.])])
    );
    card!(
        Navigation,
        "directions gps route",
        travel,
        "navigation",
        Navigation::new(
            StreetMap::new([]),
            [Point::new(0., 0.), Point::new(200., 100.)]
        )
    );
    card!(SpeedTrip, "", travel, "speed", SpeedTrip::new(120.));
    card!(
        FlightCard,
        "",
        travel,
        "flight",
        FlightCard::new(("Fern Bay", "14:05"), ("North Tor", "17:40"))
    );
    card!(
        ArrivalCard,
        "",
        travel,
        "arrival",
        ArrivalCard::new(
            StreetMap::new([]),
            [Point::new(0., 0.), Point::new(200., 100.)]
        )
    );
    card!(CompassCard, "", travel, "compass", CompassCard::new(96.));
    card!(
        TrackCard,
        "",
        travel,
        "track",
        TrackCard::new([TrackPoint::new(0., 0., 10.), TrackPoint::new(40., 50., 15.)])
    );
    card!(
        WeatherCard,
        "",
        travel,
        "forecast",
        WeatherCard::new([Forecast::new("Bay", 9, 17, Sky::Clear)])
    );
    card!(
        DepartureCard,
        "",
        travel,
        "departure",
        DepartureCard::new(624., 6., [LineDeparture::new("7", "Harbor", 642)])
    );
    card!(
        TrainRide,
        "",
        travel,
        "train",
        TrainRide::new("One", [RideStop::new("Only")])
    );
    card!(
        MountainHike,
        "",
        travel,
        "hike",
        MountainHike::new("Hill", [(0., 100.), (5., 800.)])
    );
    card!(
        Thermostat,
        "heater temperature heating cooling air conditioning",
        home,
        "thermostat",
        Thermostat::new("Hall", 21.)
            .with_now(19.5)
            .with_activity(ClimateActivity::Heating)
    );
    card!(RoomLight, "", home, "light", RoomLight::new("Desk", 70.));
    card!(
        HomeEnergy,
        "",
        home,
        "energy",
        HomeEnergy::new("Home", EnergyReading::new(1.5))
    );
    card!(CarCharge, "", home, "car", CarCharge::new("Small car", 11.));
    card!(AirQuality, "", home, "air", AirQuality::new("Bedroom", 32.));
    card!(
        HomeAppliance,
        "",
        home,
        "washer",
        HomeAppliance::new(ApplianceKind::Oven, "Oven")
    );
    card!(
        EspressoShot,
        "",
        home,
        "espresso",
        EspressoShot::new("Kitchen", [ShotRecipe::new("Espresso", 36.)])
    );
    card!(
        RobotVacuum,
        "",
        home,
        "vacuum",
        RobotVacuum::new("Robot", [CleanRoom::new("Hall", Rect::new(0., 0., 5., 4.))])
            .with_stage(VacuumStage::Cleaning)
    );
    card!(
        DoorLock,
        "",
        home,
        "locked",
        DoorLock::new("Front door", LockState::Locked)
    );
    card!(
        NowPlaying,
        "music player track",
        home,
        "music",
        NowPlaying::new(PlayingTrack::new("Field notes", "Radio"))
    );
    card!(
        DeviceBatteries,
        "battery charge",
        home,
        "batteries",
        DeviceBatteries::new([DeviceBattery::new(DeviceShape::Laptop, "Laptop", 64.)])
    );
    card!(
        HeartRate,
        "bpm pulse heart beats heartbeat ekg",
        body,
        "heart-rate",
        HeartRate::new(72).with_beats([842., 868., 851., 816.])
    );
    card!(
        ActivityRings,
        "fitness exercise",
        body,
        "activity",
        ActivityRings::new([ActivityGoal::new("Move", 412., 520.)])
    );
    card!(
        SleepNight,
        "",
        body,
        "sleep",
        SleepNight::new(1380, [(SleepStage::Light, 40), (SleepStage::Deep, 55)])
    );
    card!(
        WorkoutCard,
        "",
        body,
        "workout",
        WorkoutCard::new("Evening run", 1476)
    );
    card!(
        IntervalTraining,
        "",
        body,
        "intervals",
        IntervalTraining::new(
            "Run",
            [IntervalPart::new(
                "Warm up",
                std::time::Duration::from_secs(180),
                Effort::Easy
            )]
        )
    );
    card!(RowingCard, "", body, "rowing", RowingCard::new());
    card!(
        BreathingGuide,
        "",
        body,
        "breathing",
        BreathingGuide::new([BreathPattern::new("Calm", [4., 0., 6., 0.])], 6)
    );
    card!(WaterDay, "", body, "water", WaterDay::new(1000.));
    card!(
        DosesToday,
        "",
        body,
        "medicines",
        DosesToday::new([MedicineDose::new(480, "Morning", "1 tablet")])
    );
    card!(
        VitalReading,
        "",
        body,
        "blood-oxygen",
        VitalReading::new("Blood oxygen", 97., "%")
    );
    card!(
        StepsToday,
        "daily steps pedometer",
        body,
        "steps",
        StepsToday::new(8000).with_hours(8, [367, 724, 923, 1423, 756, 400])
    );
    card!(
        TimerCard,
        "stopwatch egg timer",
        time,
        "timers",
        TimerCard::new([NamedTimer::new("Tea", std::time::Duration::from_secs(180))])
    );
    card!(
        AlarmCard,
        "",
        time,
        "alarm",
        AlarmCard::new(NextAlarm::new(420, std::time::Duration::from_secs(180)))
    );
    card!(
        WorldHours,
        "",
        time,
        "world-hours",
        WorldHours::new(
            0,
            [LocalClock::new(
                "London",
                &rusty_gui::civil::TimeZone::fixed(0),
                1800007800
            )]
        )
    );
    card!(
        NextMeeting,
        "",
        time,
        "meeting",
        NextMeeting::new(
            570,
            [Meeting::new(
                "a",
                "Design",
                SimpleDate {
                    year: 2026,
                    month: 5,
                    day: 14
                },
                600,
                630
            )
            .unwrap_or_else(|| panic!("Invalid meeting time"))]
        )
    );
    card!(Orrery, "", science, "orrery", Orrery::new(42));
    card!(FourStroke, "", science, "engine", FourStroke::new(170));
    card!(WindTurbine, "", science, "wind", WindTurbine::new(8));
    card!(
        Seismograph,
        "",
        science,
        "quake",
        Seismograph::new([1., 2.])
    );
    card!(Microscope, "", science, "focus", Microscope::new(50));
    card!(DiveTank, "", science, "dive", DiveTank::new(150));
    card!(Clockwork, "", science, "gears", Clockwork::new(45));
    card!(BridgeCrane, "", science, "crane", BridgeCrane::new(4));
    card!(ElectronShells, "", science, "atom", ElectronShells::new(2));
    card!(GlassPrism, "", science, "prism", GlassPrism::new(45));
    card!(
        PoolTable,
        "",
        play,
        "pool",
        PoolTable::new((0.2, 0.5), [(3, 0.7, 0.5)])
    );
    card!(DartBoard, "", play, "darts", DartBoard::new(128));
    card!(
        BowlingLane,
        "",
        play,
        "bowling",
        BowlingLane::new([true; 10])
    );
    card!(
        ClimbingWall,
        "",
        play,
        "climb",
        ClimbingWall::new([(0.1, 0.9), (0.8, 0.1)])
    );
    card!(
        RaceCircuit,
        "",
        play,
        "race",
        RaceCircuit::new([(3, 0.), (8, 0.5)])
    );
    card!(
        FootballPitch,
        "",
        play,
        "pitch",
        FootballPitch::new([(1, 0.1, 0.5), (8, 0.6, 0.3)])
    );
    card!(PrizeClaw, "", play, "claw", PrizeClaw::new(["Bear", "Cat"]));
    card!(FireworkShow, "", play, "sky", FireworkShow::new(3));
    card!(
        FishingLake,
        "",
        play,
        "lake",
        FishingLake::new([2., 6., 3.])
    );
    card!(
        WineCellar,
        "",
        play,
        "cellar",
        WineCellar::new([("Merlot", 2019, 4), ("Riesling", 2020, 2)])
    );
    card!(
        BedtimeDial,
        "",
        daily,
        "bedtime-dial",
        BedtimeDial::new("Weekdays", 1365, 420)
    );
    card!(
        PressureLog,
        "",
        daily,
        "pressure-log",
        PressureLog::new("Today", [PressureReading::new(122., 80., "Now")])
    );
    card!(
        CycleRing,
        "",
        daily,
        "cycle-ring",
        CycleRing::new("Cycle", 28, 10)
    );
    card!(MoodDay, "", daily, "mood-day", MoodDay::new("Plain"));
    card!(MuscleMap, "", daily, "muscle-map", MuscleMap::new("Week"));
    card!(
        CareDay,
        "",
        daily,
        "care-day",
        CareDay::new("Mia", [CareKind::new("Sleep", CareSign::Sleep, 6)])
    );
    card!(
        SpiritLevel,
        "",
        daily,
        "spirit-level",
        SpiritLevel::new("Shelf")
    );
    card!(
        PourOver,
        "",
        daily,
        "pour-over",
        PourOver::new("Coffee", 165., [PourStep::new("Bloom", 0., 12., 50.)])
    );
    card!(
        BarbellLoad,
        "weights gym",
        daily,
        "barbell-load",
        BarbellLoad::new("Squat", 122.5)
    );
    card!(
        RunSplits,
        "",
        daily,
        "run-splits",
        RunSplits::new("Run", 32., [RunSplit::new(116., 31.)])
    );
    card!(
        Metronome,
        "",
        daily,
        "metronome",
        Metronome::new("Beat", 96)
    );
    card!(PitchTuner, "", daily, "pitch-tuner", PitchTuner::new("Any"));
    sample!(
        GlanceBoard,
        "",
        GlanceBoard::new([BoardCard::new("a", "Steps", StepsToday::new(4200))])
    );
    card!(TickerCard, "", time, "ticker", TickerCard::new("New", 0.));
    card!(
        OrderBook,
        "",
        time,
        "order-book",
        OrderBook::new("No book", [PriceCandle::new(1., 1., 1., 1.)])
    );
    card!(BudgetCard, "", time, "budget", BudgetCard::new(500., 5));
    card!(
        CountdownCard,
        "",
        time,
        "countdown",
        CountdownCard::new(
            SimpleDate {
                year: 2026,
                month: 5,
                day: 14
            },
            [BigDay::new(
                "Today",
                SimpleDate {
                    year: 2026,
                    month: 5,
                    day: 14
                }
            )]
        )
    );
    card!(
        ScoreCard,
        "",
        time,
        "match",
        ScoreCard::new(MatchScore::new("Final", "Harbor", 2, "Ridge", 1))
    );
    card!(
        PlantCare,
        "",
        free,
        "plants",
        PlantCare::new([HousePlant::new("Fern", PlantKind::Fern, 50.,)])
    );
    card!(
        SkyTonight,
        "",
        free,
        "sky",
        SkyTonight::new(
            1060,
            400,
            [SkyObject::new(SkyKind::Moon(0.4), "Moon", 800, 1430)]
        )
    );
    card!(
        ParcelRoute,
        "",
        updates,
        "parcel",
        ParcelRoute::new(ParcelScan {
            stops: ["West End", "Grove", "Riverside", "Hill", "Market"]
                .map(String::from)
                .into(),
            position: 2.45,
            time: "3:40 PM".into(),
            stage: ParcelStage::Transit
        })
    );
    card!(
        TideSurf,
        "",
        updates,
        "tide",
        TideSurf::new(SurfReport {
            tide_m: vec![
                0.7, 1.1, 1.7, 2.1, 2.2, 1.9, 1.3, 0.7, 0.4, 0.3, 0.5, 1., 1.6
            ],
            now: 0.46,
            waves_m: 1.4,
            period_s: 11,
            wind: "NW 9 kn".into(),
            start_hour: 6,
            hours: 12,
            best: 2.0..4.0
        })
    );
    card!(
        GolfApproach,
        "",
        updates,
        "golf",
        GolfApproach::new(HoleReport {
            hole: 7,
            par: 4,
            yards: [94, 108, 123],
            wind: "NW 8 mph".into(),
            wind_from: 315.,
            shots: vec![(0.26, 0.42), (0.54, 0.55)]
        })
    );
    card!(
        Greenhouse,
        "",
        updates,
        "greenhouse",
        Greenhouse::new(GreenhouseReport {
            celsius: 24.6,
            humidity: 67,
            soil: 39,
            lux: 14500,
            vents: 70
        })
    );
    card!(
        KitchenScale,
        "",
        updates,
        "scale",
        KitchenScale::new(ScaleReading::new(
            168.,
            vec![
                ("Flour".into(), 250.),
                ("Milk".into(), 140.),
                ("Honey".into(), 20.)
            ],
            0
        ))
    );
    card!(
        PrinterFarm,
        "",
        updates,
        "farm",
        PrinterFarm::new(vec![
            PrintJob::new("North", 120)
                .with_stage(PrintStage::Printing)
                .with_layer(97)
                .with_color(0)
                .with_left(18),
            PrintJob::new("East", 150)
                .with_stage(PrintStage::Fault("Refill".into()))
                .with_shape(PrintShape::Pawn)
                .with_layer(65)
                .with_color(1),
            PrintJob::new("West", 80)
                .with_stage(PrintStage::Printing)
                .with_layer(64)
                .with_shape(PrintShape::Bowl)
                .with_color(2)
                .with_left(9)
        ])
    );
    card!(
        KiteWind,
        "",
        updates,
        "kite",
        KiteWind::new(WindReport {
            from: 315.,
            knots: 14.,
            gust: 19.,
            range: 10.0..=22.0
        })
    );
    card!(
        ChessGame,
        "",
        updates,
        "game",
        ChessGame::new(GameReport::new(
            ChessClock::new(["White", "Black"], std::time::Duration::from_secs(300))
                .with_position(
                    "r2q1rk1/pp3ppp/2pb1n2/3p4/3P4/2NB1N2/PP3PPP/R2Q1RK1 w",
                    Some("e7d6")
                )
                .with_running(true)
                .with_left(
                    std::time::Duration::from_secs(208),
                    std::time::Duration::from_secs(177)
                ),
            0.7
        ))
    );
    card!(PrintJob, "", free, "print", PrintJob::new("Bowl", 90));
    card!(
        DrumPads,
        "",
        free,
        "drums",
        DrumPads::new(
            "Kit",
            [
                DrumPad::new("Kick", 1).with_steps([0, 6, 8, 14]),
                DrumPad::new("Snare", 4).with_steps([4, 12])
            ]
        )
    );
    card!(PatchSynth, "", music, "patch", PatchSynth::new());
    card!(Turntable, "", music, "vinyl", Turntable::new());
    card!(LoopStation, "", music, "loop", LoopStation::new());
    card!(GraphicEq, "", music, "eq", GraphicEq::new());
    card!(TapeDeck, "", music, "tape", TapeDeck::new());
    card!(GuitarChords, "", music, "guitar", GuitarChords::new());
    card!(Theremin, "", music, "field", Theremin::new());
    card!(Kalimba, "", music, "kalimba", Kalimba::new());
    card!(AmpEnvelope, "", music, "envelope", AmpEnvelope::new());
    card!(FifthsWheel, "", music, "fifths", FifthsWheel::new());
    card!(
        SailingCard,
        "",
        free,
        "boat",
        SailingCard::new("Blue Heron", 0.)
    );
    card!(
        Aquarium,
        "",
        free,
        "aquarium",
        Aquarium::new("Tank", [(FishKind::Tetra, 5)])
    );
    card!(
        ChessClock,
        "",
        free,
        "chess",
        ChessClock::new(["Ada", "Lin"], std::time::Duration::from_secs(180))
    );
    card!(
        ReleaseLaunch,
        "",
        work,
        "release",
        ReleaseLaunch::new("Website", ["Build", "Review", "Publish"])
    );
    card!(
        ServerRack,
        "",
        work,
        "server-rack",
        ServerRack::new(
            "Studio",
            [RackUnit::new(RackKind::Server, "web").with_load(0.8)]
        )
    );
    card!(
        AuroraCard,
        "",
        watch,
        "aurora",
        AuroraCard::new(
            "North",
            [AuroraForecast {
                time: "23:00".into(),
                kp_tenths: 78,
                chance: 84,
                wind: 605
            }]
        )
    );
    card!(
        SkiArea,
        "",
        watch,
        "ski-area",
        SkiArea::new(
            "Lift wait",
            [SkiLift {
                name: "Summit".into(),
                snow: 138,
                wait: Some(8),
                position: 42
            }]
        )
    );
    card!(
        GolfHole,
        "",
        watch,
        "golf-hole",
        GolfHole::new(
            "Green",
            [Approach {
                hole: 2,
                par: 3,
                yards: [95, 120, 135],
            }],
        )
    );
    card!(
        BeeHive,
        "",
        watch,
        "bee-hive",
        BeeHive::new(
            "Colony",
            [HiveCheck {
                colony: "Hill".into(),
                honey: 5.,
                occupied: 3,
                frames: 4,
                traffic: 7,
            }],
        )
    );
    card!(
        FlightHorizon,
        "",
        watch,
        "flight-horizon",
        FlightHorizon::new(
            "Replay",
            [Attitude {
                time: "10:15".into(),
                bank: 0,
                pitch: 0,
                feet: 3900,
            }],
        )
    );
    card!(
        ExposureMeter,
        "",
        watch,
        "exposure-meter",
        ExposureMeter::new(
            "Lens",
            [2.8, 4., 5.6, 8.].map(|aperture| Exposure {
                aperture,
                thirds: 0,
                iso: 200,
                shutter: "1/125".into(),
            }),
        )
    );
    card!(
        RadioDial,
        "",
        watch,
        "radio-dial",
        RadioDial::new(
            "FM",
            [
                Station {
                    tenths_mhz: 967,
                    name: "News".into(),
                    signal: 89
                },
                Station {
                    tenths_mhz: 998,
                    name: "Weather".into(),
                    signal: 67
                }
            ]
        )
    );
    card!(
        WeatherRadar,
        "",
        watch,
        "weather-radar",
        WeatherRadar::new(
            "Bay",
            ["15:00", "15:10"].map(|time| RadarScan {
                time: time.into(),
                cells: vec![],
            }),
        )
    );
    card!(
        ElevatorCard,
        "",
        watch,
        "elevator",
        ElevatorCard::new(
            "Lift",
            [LiftCar {
                name: "A".into(),
                floor: 8,
                next: Some(12),
                opening: 0
            }]
        )
    );
    card!(
        ParcelLocker,
        "",
        watch,
        "parcel-locker",
        ParcelLocker::new(
            "Parcel",
            [LockerPickup {
                bank: "Hall".into(),
                column: 1,
                row: 2,
                until: "Today".into(),
            }],
        )
    );
    card!(
        PinballBoard,
        "",
        watch,
        "pinball",
        PinballBoard::new(
            "Scores",
            [PinballScore {
                player: "Ada".into(),
                points: 1200,
                ball: 2,
                lit: [true, false, true]
            }]
        )
    );
    card!(
        DiceTable,
        "",
        watch,
        "dice-table",
        DiceTable::new(
            "Table",
            [[1, 3], [6, 5]].map(|dice| DiceThrow {
                player: "Jo".into(),
                round: 1,
                dice,
            }),
        )
    );
    card!(
        SwimSession,
        "",
        field,
        "swim-session",
        SwimSession::new(
            "Swim",
            [SwimSet {
                stroke: "Freestyle".into(),
                lengths: 16,
                split_seconds: 28,
                strokes: 17,
                completed: 10,
                lap_percent: 62,
                style: 0,
                lane: 4,
                pool_metres: 25
            }]
        )
    );
    card!(
        IrrigationPlan,
        "",
        field,
        "irrigation-plan",
        IrrigationPlan::new(
            "Garden",
            [WateringZone {
                zone: "Herbs".into(),
                start: "06:20".into(),
                minutes: 12,
                elapsed: 8,
                wetness: 68,
                running: true,
                outline: vec![Point::new(0., 0.), Point::new(1., 0.), Point::new(1., 1.)],
                label: Point::new(0.6, 0.4)
            }]
        )
    );
    card!(
        KilnCurve,
        "",
        field,
        "kiln-curve",
        KilnCurve::new(
            "Glaze",
            [
                KilnSample {
                    minute: 0,
                    target: 20,
                    actual: Some(20),
                    phase: "Start".into()
                },
                KilnSample {
                    minute: 60,
                    target: 180,
                    actual: Some(172),
                    phase: "Heat".into()
                },
                KilnSample {
                    minute: 120,
                    target: 350,
                    actual: None,
                    phase: "Hold".into()
                },
            ]
        )
    );
    card!(
        KnitGuide,
        "",
        field,
        "knit-guide",
        KnitGuide::new(
            "Scarf",
            [KnitRow {
                worked: 1,
                repeat: Some(6),
                contrast: vec![true, false, true]
            }]
        )
    );
    card!(
        DailyWord,
        "",
        field,
        "daily-word",
        DailyWord::new(
            "Italian",
            [StudyWord {
                word: "mare".into(),
                sound: "ma.re".into(),
                day: "Fri".into(),
                meaning: "sea".into(),
                example: "Il mare".into(),
                streak: 3
            }]
        )
    );
    card!(
        ParkingSession,
        "",
        field,
        "parking-session",
        ParkingSession::new(
            "River",
            [ParkingSpot {
                bay: "B 24".into(),
                until: "17:45".into(),
                minutes_left: 42,
                metres: 280,
                bearing: 58,
                landmark: "Lift".into(),
                duration: 90,
                price: None,
                plan: None
            }]
        )
    );
    card!(
        StarterRise,
        "WorldLog ",
        worlds,
        "starter-rise",
        StarterRise::new(
            60,
            [(
                0,
                StarterSample {
                    height: 12,
                    temperature: 22
                }
            )]
        )
    );
    card!(
        Hearth,
        "",
        worlds,
        "hearth",
        Hearth::new(
            20,
            [(0, 60), (10, 175), (20, 125)].map(|(at, temperature)| {
                (
                    at,
                    HearthSample {
                        temperature,
                        flame_cm: 20,
                    },
                )
            }),
        )
    );
    card!(
        NestBox,
        "",
        worlds,
        "nest-box",
        NestBox::new(0, [(0, NestCheck { chicks: 3, eggs: 2 })])
    );
    card!(
        Fireflies,
        "",
        worlds,
        "fireflies",
        Fireflies::new(
            0,
            [(
                0,
                FlashCount {
                    flashes: 8,
                    temperature: 20
                }
            )]
        )
    );
    card!(
        Volcano,
        "",
        worlds,
        "volcano",
        Volcano::new(
            80,
            [
                (0, 240, 1),
                (10, 320, 3),
                (20, 470, 3),
                (30, 280, 2),
                (40, 390, 4),
                (50, 710, 8),
                (60, 590, 5),
                (70, 920, 10),
                (80, 840, 7),
            ]
            .map(|(at, metres, tremors)| (at, PlumeCheck { metres, tremors })),
        )
    );
    card!(
        ButterflyHouse,
        "",
        worlds,
        "butterfly-house",
        ButterflyHouse::new(
            0,
            [(
                0,
                ButterflyCount {
                    adults: 12,
                    pupae: 10,
                },
            )],
        )
    );
    sample!(AnimatedNumber, "", AnimatedNumber::new(124.));
    sample!(
        BarChart,
        "bar graph histogram",
        BarChart::new([("May", 40), ("June", 72)])
    );
    sample!(
        ActivityCalendar,
        "",
        ActivityCalendar::new(
            SimpleDate {
                year: 2026,
                month: 5,
                day: 14
            },
            [3, 1, 2]
        )
    );
    sample!(Gauge, "", Gauge::new(0., 100., 62.));
    sample!(GlowFrame, "", GlowFrame::new(Button::new("Go")));
    sample!(Scene3d, "3D viewport mesh orbit section", {
        let mut view = Scene3d::new("Pyramid");
        let a = [-1., -1., 0.];
        let b = [1., -1., 0.];
        let c = [0., 1., 0.];
        let tip = [0., 0., 1.5];
        let mesh = Mesh3d::new(
            vec![a, b, c, tip],
            vec![[-1., -1., 0.], [1., -1., 0.], [0., 1., 0.], [0., 0., 1.]],
            vec![[0, 2, 1], [0, 1, 3], [1, 2, 3], [2, 0, 3]],
            vec![0, 1, 2, 3],
            vec![
                Line3d::new(0, a, b),
                Line3d::new(1, b, c),
                Line3d::new(2, c, a),
                Line3d::new(3, a, tip),
                Line3d::new(4, b, tip),
                Line3d::new(5, c, tip),
            ],
        );
        if let Ok(mesh) = mesh {
            view.set_mesh(1, mesh);
        }
        view
    });
    sample!(
        MapView,
        "geography location gps",
        MapView::new(MapPlace::new(51., 0.), 12.)
    );
    sample!(
        PullUpSheet,
        "",
        PullUpSheet::new(Text::new("The map"), Scrollable::new(Text::new("The list")))
    );
    sample!(Shelf, "", Shelf::new("Lamps"));
    sample!(PictureCard, "", PictureCard::new("Pier House"));
    sample!(
        SlotPicker,
        "",
        SlotPicker::new([SlotDay::new(
            SimpleDate {
                year: 2026,
                month: 5,
                day: 14
            },
            [SlotTime::new(9, 30)]
        )])
    );
    sample!(
        VariantPicker,
        "",
        VariantPicker::new([VariantGroup::new(
            "Size",
            [VariantChoice::new("Small"), VariantChoice::new("Large")]
        )])
    );
    sample!(
        Basket,
        "",
        Basket::new([BasketItem::new("mug", "Enamel mug", 1200)])
    );
    sample!(PaymentField, "", PaymentField::new());
    sample!(
        SyncedLyrics,
        "",
        SyncedLyrics::new(LyricLine::from_lrc("[00:01.00]Morning light"))
    );
    sample!(
        HouseModel,
        "",
        HouseModel::new([HouseFloor::new(
            "Ground",
            [HouseRoom::new("a", "Living room", (0., 0., 5., 4.))]
        )])
    );
    sample!(TearTicket, "", TearTicket::new("Evening at the mill"));
    sample!(
        VideoTimeline,
        "",
        VideoTimeline::new([TimelineTrack::new(
            "Film",
            TrackKind::Picture,
            [TimelineClip::new("a", "Intro", 0., 3.)]
        )])
    );
    sample!(
        MixerDesk,
        "",
        MixerDesk::new(["Voice", "Piano"].map(MixerChannel::new))
    );
    sample!(
        PianoRoll,
        "",
        PianoRoll::new([RollNote::new(60, 0., 1.), RollNote::new(64, 1., 1.)])
    );
    sample!(
        PhotoStage,
        "",
        PhotoStage::new(std::sync::Arc::new(
            rusty_gui::scene::ImageData::from_solid(
                160,
                120,
                Theme::default_light().palette.accent
            )
        ))
    );
    sample!(
        AdjustStrip,
        "",
        AdjustStrip::new([Adjustment::new("Bass"), Adjustment::new("Treble")])
    );
    sample!(
        ToneHistogram,
        "",
        ToneHistogram::new(&std::sync::Arc::new(
            rusty_gui::scene::ImageData::from_solid(
                160,
                120,
                Theme::default_light().palette.accent
            )
        ))
    );
    sample!(GradingWheels, "", GradingWheels::new(Grade::default()));
    sample!(
        CurveEditor,
        "",
        CurveEditor::new(
            6.,
            [CurveTrack::new(
                "Size",
                [CurveKey::new(0., 20.), CurveKey::new(6., 90.)]
            )]
        )
    );
    sample!(
        NodeFlow,
        "",
        NodeFlow::new([FlowNode::new("a", "Start", Point::new(40., 40.))])
    );
    sample!(SketchPad, "", SketchPad::new(400., 300.));
    sample!(StickerMaker, "", StickerMaker::new(Sticker::default()));
    sample!(
        PotteryWheel,
        "",
        PotteryWheel::new(Pot::new(PotStart::Clay))
    );
    sample!(TagInput, "", TagInput::new(["Mary"]));
    sample!(CodeInput, "otp verification code", CodeInput::new(4));
    control!(NumberField, "numeric stepper", NumberField::new(0., 9., 0.));
    control!(StarRating, "", StarRating::new(0.));
    sample!(ShortcutRecorder, "", ShortcutRecorder::new("Save", None));
    sample!(
        PermissionMatrix,
        "",
        PermissionMatrix::new(["Reader"], ["Open"])
    );
    sample!(
        QueryBuilder,
        "",
        QueryBuilder::new([QueryField::new("city", "City", QueryKind::Text)])
    );
    sample!(
        DataGrid,
        "Edit large grouped tables with frozen columns",
        DataGrid::new(
            ["Order", "Stage"],
            [["PO-120", "Ready"], ["PO-121", "Sent"]]
        )
    );
    sample!(
        GanttPlanner,
        "Move dependent project tasks",
        GanttPlanner::new([
            PlanTask::new("Draft", 0, 2),
            PlanTask::new("Review", 2, 1).after(0)
        ])
        .unwrap_or_else(|_| unreachable!())
    );
    sample!(
        JsonInspector,
        "Inspect nested JSON and search folded values",
        JsonInspector::parse(r#"{"order":42,"items":["Pen","Ink"]}"#)
            .unwrap_or_else(|_| unreachable!())
    );
    sample!(
        FormulaSheet,
        "Calculate cells and ranges",
        FormulaSheet::new([["8", "4", "=A1*B1"]])
    );
    sample!(
        ShiftBoard,
        "Reassign shifts across people and days",
        ShiftBoard::new(["Ada", "Jo"], ["Mon", "Tue"], [["Desk", ""], ["", "Shop"]])
    );
    sample!(
        PivotTable,
        "Compare totals across two dimensions",
        PivotTable::new([("Art", "East", 8.), ("Ops", "West", 3.)])
    );
    sample!(RepeatEditor, "", RepeatEditor::new());
    sample!(
        Availability,
        "",
        Availability::new(
            SimpleDate {
                year: 2026,
                month: 5,
                day: 14
            },
            &[]
        )
    );
    control!(RangeSlider, "", RangeSlider::new(0., 100., 20., 75.));
    control!(PathSlider, "", PathSlider::new(0., 220., 130.));
    control!(PullLever, "", PullLever::new("Publish"));
    sample!(DateRangePicker, "start end dates", DateRangePicker::new());
    sample!(
        CommandDial,
        "",
        CommandDial::new(
            Button::new("Actions"),
            [DialItem::new("copy", "Copy", IconName::Copy)]
        )
    );
    sample!(
        MessageBubble,
        "speech bubble",
        MessageBubble::new(
            BubbleSide::Outgoing,
            Text::new("Yes, see you there at ten."),
        )
    );
    sample!(
        AttachmentTray,
        "",
        AttachmentTray::new([AttachmentItem::new("a", "notes.txt")])
    );
    sample!(
        SymbolGrid,
        "",
        SymbolGrid::new([SymbolItem::new("a", "★", "Star", "Favorites")])
    );
    sample!(
        ReactionStrip,
        "",
        ReactionStrip::new([ReactionItem::new("a", "★", 3, true)])
    );
    sample!(OperationRow, "", OperationRow::new("batch", "Import"));
    sample!(
        ToastStack,
        "notification snackbar",
        ToastStack::new(Button::new("Inbox"))
    );
    sample!(
        GuidedTour,
        "",
        GuidedTour::new(
            Button::new("Export"),
            [
                TourStep::new("Welcome", "Two things to know before you start."),
                TourStep::new("Take it with you", "This saves the page as a file.").at("Export"),
            ]
        )
    );
    control!(
        Stepper,
        "",
        Stepper::new(["Name", "Code", "Team"].map(Step::new))
    );
    sample!(
        KanbanBoard,
        "",
        KanbanBoard::new([KanbanColumn::new("todo", "To do")])
    );
    control!(
        CompareSlider,
        "",
        CompareSlider::new(
            std::sync::Arc::new(rusty_gui::scene::ImageData::from_solid(
                160,
                120,
                Theme::default_light().palette.accent
            )),
            std::sync::Arc::new(rusty_gui::scene::ImageData::from_solid(
                160,
                120,
                Theme::default_light().palette.accent
            ))
        )
    );
    sample!(
        TitleBar,
        "",
        TitleBar::new("Notes", WindowChrome::custom(44.), WindowHandle::new())
    );
    sample!(
        Popover,
        "",
        Popover::new(Button::new("More"), Button::new("Copy"))
    );
    sample!(Dialog, "modal popup", {
        let mut d = Dialog::new("Edit");
        d.open();
        d
    });
    sample!(Sheet, "drawer bottom sheet", {
        let mut d = Sheet::new("Share", SheetSide::Bottom);
        d.open();
        d
    });
    sample!(PromptCard, "", {
        let mut d = PromptCard::new("Save", "Keep changes?");
        d.open();
        d
    });
    sample!(Overlay, "", Overlay::new(OverlayTone::Scrim, 20., 2.));
    sample!(Tooltip, "hint hover", Tooltip::new("Hint"));
    sample!(
        TaskList,
        "",
        TaskList::new(vec![TaskItem::new("Review", ActivityState::Working)])
    );
    sample!(Checkpoint, "", Checkpoint::new("After the lock"));
    sample!(
        Queue,
        "backlog pending work",
        Queue::new(vec![QueueSection::new(
            "Next",
            vec![QueueItem::new("a", "Read notes")]
        )])
    );
    sample!(
        Menu,
        "dropdown actions",
        Menu::new(
            "Actions",
            [
                MenuItem::action("1", "First"),
                MenuItem::action("2", "Second"),
            ],
        )
    );
    sample!(DiagramEditor, "excalidraw drawing", DiagramEditor::new());
    sample!(ThinkingState, "", ThinkingState::new(ThinkingKind::Writing));
    sample!(
        Agenda,
        "",
        Agenda::new(
            SimpleDate {
                year: 2026,
                month: 5,
                day: 14
            },
            vec![
                Meeting::new(
                    "a",
                    "Design",
                    SimpleDate {
                        year: 2026,
                        month: 5,
                        day: 14
                    },
                    600,
                    630
                )
                .unwrap_or_else(|| panic!("Invalid meeting time"))
            ]
        )
    );
    sample!(Shared, "", shared(Button::new("Edit")));
    sample!(
        ChainOfThought,
        "",
        ChainOfThought::new(vec![ChainStep::new("Read", ActivityState::Done)])
    );
    sample!(Following, "", follow(Text::new("Ready"), |_| {}));
    sample!(ApplicationHost, "", {
        struct Demo;
        impl ReactiveApp for Demo {
            type Message = ();
            fn new() -> (Self, Task<()>) {
                (Self, Task::none())
            }
            fn update(&mut self, _: ()) -> Task<()> {
                Task::none()
            }
        }
        impl Application for Demo {
            fn title(&self, _: WindowId) -> String {
                "Demo".into()
            }
            fn view(&self, _: WindowId) -> Element<'_, ()> {
                Transition::element(0.6, rusty_gui::animation::Pace::Slow)
            }
        }
        ApplicationHost::<Demo>::new(WindowId(1))
    });
    sample!(
        AgentRuns,
        "agents tasks jobs",
        AgentRuns::new(vec![AgentRun::new("a", "Review")])
    );
    sample!(
        Reasoning,
        "",
        Reasoning::new().with_text("Checking the notes")
    );
    sample!(
        TextResponse,
        "ai streaming reply",
        TextResponse::new("A new answer")
    );
    list
}
