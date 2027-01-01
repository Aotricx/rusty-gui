//! # rusty-gui
//!
//! A calm, accessible, zero-dependency UI library written in pure Rust.
//!
//! ## Core Principles
//! - **Zero third-party dependencies**: built entirely on Rust `std` and thin OS system FFI.
//! - **Perceptual OKLCH themes**: 12-step neutral & accent scales with WCAG 2.2 AA contrast verification.
//! - **Owned geometry**: nested corner radii, 4px spacing rhythm, 24px desktop / 44px touch targets.
//! - **Automated visual & layout probes**: every widget is audited for overlap, clipping, padding,
//!   target size, and contrast before it ships.

pub mod accessibility;
pub mod animation;
#[cfg(test)]
mod broken_input;
mod cff;
pub mod civil;
pub mod clipboard;
pub mod code;
pub mod collections;
pub mod color;
#[cfg(any(target_os = "linux", test))]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod color_font;
pub mod core;
pub mod crypto;
pub mod devtools;
pub mod diagram;
pub mod diff;
pub mod error;
pub mod event;
pub mod files;
pub mod font;
mod font_fallback;
pub mod geometry;
pub mod graph;
pub mod graphics;
pub mod image;
pub mod input;
pub mod ipc;
pub mod layout;
pub mod layout_engine;
pub mod locale;
pub mod markdown;
pub mod media;
pub mod net;
pub mod offscreen;
pub mod overlay;
pub mod paint;
mod pairs;
pub mod pdf;
pub mod platform;
pub mod png;
pub mod prelude;
pub mod probe;
pub mod renderer;
pub mod richtext;
pub mod runtime;
pub mod scene;
mod shaping;
pub mod spelling;
pub mod svg;
pub mod syntax;
pub mod terminal;
pub mod text;
pub mod theme;
pub mod theme_presets;
pub mod tree;
pub mod ttf;
pub mod untrusted;
mod variation;
pub mod widget;
pub mod widgets;
pub mod window;

pub use accessibility::{
    AccessAction, AccessActionKind, AccessRole, AccessSort, AccessStates, AccessValue,
    AccessibilityChange, BackPhase, LivePoliteness, NameIssue, NodeChange, Semantics, Toggled,
    diff_trees, keyboard_equivalent, looks_like_format_hint, name_issue,
};
pub use animation::{
    Animated, AnimationTimeline, Easing, Interpolate, Keyframe, Pace, Spring, SpringlessTransition,
    stagger_delay,
};
pub use collections::{
    Bias, Cursor, Dimension, Item, Rope, SumTree, Summary, TextPoint, TextSummary,
};
pub use color::{Color, Oklab, Oklch};
pub use core::{ClipId, ElementKey, Invalidation, LayerId, RedrawRequest, TransformId, WindowId};
pub use error::{ClipboardError, Error, LayoutError, ReconcileError, RenderError, WindowError};
pub use event::{
    DialogOutcome, DialogRequestId, DragPhase, DropPayload, Event, EventResponse, FileDialogEvent,
    ImeEvent, Key, Modifiers, MouseButton, ScrollPhase, TouchPhase, UserEvent,
};
pub use font::{
    FontWeight, GlyphCacheStats, ShapedGlyph, ShapedRun, glyph_cache_stats, set_glyph_cache_budget,
    shape_run,
};
pub use geometry::{Constraints, CornerRadii, Insets, Point, Rect, Size};
pub use graphics::Transform2D;
pub use image::{
    GifDecoder, GifFrame, ImageError, decode as decode_image, decode_bmp, decode_gif, decode_jpeg,
    decode_png, decode_ppm,
};
pub use input::{
    PointerInfo, PointerKind, RouteItem, Router, Swipe, SwipeDirection, SwipeEvent, TextKind,
    pointer_info, with_pointer_info,
};
pub use layout::{ClipPolicy, ContrastSample, FocusPolicy, LayoutNode, OverlapPolicy, WidgetRole};
pub use markdown::{
    BlockEdit, FormatEdit, FormatStyle, SourceBlock, SourceBlocks, SourceEdit, SourceKind,
};
pub use offscreen::{render_to_pixmap, render_widget};
pub use paint::{Canvas, Pixmap, TextAlign, VerticalAlign, WrappedText, measure_wrapped};
pub use platform::dialogs::{
    CLOSE_REQUESTED, DialogKind, FileDialog, FileFilter, MenuRole, NativeMenu, NativeMenuBar,
    NativeMenuItem, QUIT_REQUESTED, TrayMenuConfig, install_dock_menu, install_menu_bar,
    install_tray, remove_tray, show_context_menu,
};
pub use platform::{
    ControlsSide, ControlsStyle, Haptic, Waker, WindowChrome, WindowConfig, WindowControl,
    WindowHandle, WindowUpdates, haptic, open_address, prepare_window, run_window,
};
pub use probe::{FindingKind, ProbeFinding, audit_tree};
pub use runtime::{Application, ApplicationHost, TaskSender};
pub use svg::{SvgDocument, SvgError, SvgLabels, SvgRasterLayer};
pub use theme::{
    ContrastViolation, ControlHeights, CornerStyle, Density, Motion, Palette, Radii, Scale,
    Spacing, Theme, ThemeMode, TypeScale,
};
pub use theme_presets::{
    BUILTIN_PRESETS, DATA_PALETTE_LEN, ThemePreset, ThemeSelection, data_color,
};
pub use widget::{
    Following, LayerEntry, LayerKind, LayerStack, Shared, UiContext, Widget, WidgetId, follow,
    shared,
};
pub use widgets::FileTarget;
pub use widgets::MatrixView;
pub use widgets::agent::quota_window::{QuotaWindow, ResetState};
pub use widgets::agent::workbench::{
    AnswerState, AnswerVote, CatalogTool, CompareEvent, ComparedAnswer, ComputerStep,
    ComputerSteps, ComputerStepsEvent, ContextMap, ContextPart, CostEvent, CostMeter, CostOutlook,
    EvalBoard, EvalCase, EvalEvent, EvalScore, Handoff, HandoffAgent, HandoffCard, HandoffGraph,
    HandoffRequest, HandoffState, ImageGeneration, ImageGenerationEvent, ImageGenerationState,
    MemoryEntry, MemoryEvent, MemoryList, Passage, PassageUse, PromptTemplate, PromptVariable,
    ResponseCompare, RetrievalEvent, RetrievalView, ScoreChange, ScoredToken, StepAction,
    TokenEvent, TokenView, ToolCatalog, ToolCatalogEvent, ToolEffect, ToolPermission, ToolSpan,
    ToolWaterfall, UsageStream, UsageTurn, VariableKind, VoiceTurn, VoiceTurns,
};
pub use widgets::avatar::AvatarPair;
pub use widgets::busy_rows::{BusyRow, BusyRows, BusyStatus};
pub use widgets::craft::*;
pub use widgets::data_panel::DataPanel;
pub use widgets::day_segments::{DaySegment, Lane, SegmentError, SegmentState, arrange_day};
pub use widgets::desks::*;
pub use widgets::document_frame::{DocumentFrame, DocumentInput};
pub use widgets::drag_area::DragArea;
pub use widgets::drag_targets::{DragTarget, DragTargets};
pub use widgets::event_month::{EventMonth, MonthAction};
pub use widgets::fields::{IdentityToken, recipient_tokens};
pub use widgets::format_bar::{FormatBar, FormatCommand, FormattedEditor};
pub use widgets::glance::*;
pub use widgets::group_selection::{GroupRow, GroupSelection};
pub use widgets::live_note::{LiveNote, NoteMode};
pub use widgets::message_envelope::{DeliveryField, EnvelopeEvent, MessageEnvelope};
pub use widgets::nav_strip::{NavIntent, NavItem, NavStrip};
pub use widgets::navigation_tree::{NavigationEvent, NavigationNode, NavigationTree};
pub use widgets::parts::*;
pub use widgets::picture_block::{ImageState, PictureAction, PictureBlock, PictureToken};
pub use widgets::reveal_actions::{ActionPlacement, RevealActions};
pub use widgets::scene3d::*;
pub use widgets::scenes::*;
pub use widgets::studio::*;
pub use widgets::textbox::EditError;
pub use widgets::time_field::TimeField;
pub use widgets::time_gesture::{ScheduleIntent, TimeGesture};
pub use widgets::time_grid::{GridHit, TimeGrid, TimeSlot};
pub use widgets::{
    AccountStep, ActionStrip, ActivityIndicator, ActivityRail, ActivityState, ActivityStep,
    AdaptivePanel, Agenda, AgendaAction, AgentAvatar, AgentCard, AgentPointer, AgentRun,
    AgentRunAction, AgentRunStatus, AgentRunStep, AgentRuns, AgentRunsDemo, AgentRunsVariant,
    AnimatedImage, ArtifactAction, ArtifactCard, ArtifactKind, Availability, Avatar, AvatarSize,
    AvatarStatus, Badge, BalancedGrid, BarKey, Bars, BrowserEntry, BrowserRequest, Button,
    ButtonSize, ButtonVariant, Calendar, Card, CardVariant, ChainOfThought, ChainStep,
    ChangeReview, ChangeReviewEvent, Checkbox, Checkpoint, Chip, Citation, CodeBlock, CodeEditor,
    Collapse, ColorPicker, Column, ColumnAlign, ComboBox, CommitGraph, Component, Composer,
    ComposerAction, ComposerSetting, ComposerStyle, Confirmation, ConfirmationState, Container,
    ContentFit, ContextMenu, ContextUsage, ControlAction, ControlBar, ControlState, Conversation,
    Crossfade, DataTooLong, DatePicker, Decision, DesktopView, Details, DiagramEditor, Dialog,
    DialogResult, DialogSize, DiffPosition, DiffView, DocumentTab, DocumentTabs, Dot, DragItem,
    DragList, DropZone, DualRing, EffortLevel, EmailAction, EmailView, EmptyState, ErrorCorrection,
    Eyebrow, Fade, FileBrowser, FileChange, FileCollection, FileContent, FileItem, FileLayout,
    FileNode, FilePreview, FileTree, FormRow, Grid, Heatmap, Highlight, HighlightKind, Hover, Icon,
    IconButton, IconButtonSize, IconButtonVariant, IconName, Image, IndicatorSize, IndicatorStyle,
    InlineCitation, Kept, KeyBar, KeyValue, KeyValueItem, Lazy, List, ListRow, ListRowItem,
    ListVariant, MarkdownView, MediaPlayer, MediaPlayerEvent, Meeting, Menu, MenuBar, MenuButton,
    MenuItem, Message, MessageAction, MessageActionEvent, MessageActions, MessageRole, Meter,
    MeterPart, ModelAccount, ModelOption, ModelPicker, ModelRoute, ModelSelection, ModelSelector,
    MouseAction, MouseArea, Notice, Observation, Opaque, Orb, OrbSize, OrbState, OrbStyle, OrbTint,
    Overlay, OverlayTone, PageColumn, PageColumns, PageHeader, PageStack, Pager, Pages, PaneGrid,
    PdfView, PdfViewEvent, PdfZoom, PickList, Plan, PlanStep, PointerStyle, Popover, ProgressBar,
    ProgressRing, ProgressTone, PromptCard, PromptInput, PullToRefresh, QrCode, Queue, QueueItem,
    QueueMove, QueueSection, Radio, Rating, Reasoning, ReasoningEffort, Responsive, ReviewFile,
    ReviewLine, RichText, RichTextEditor, RingGauge, RiskLevel, Row, Rsvp, Rule, Scrollable,
    SearchField, SectionTitle, SecureInput, SegmentOption, SegmentedControl, Sensor, Sheet,
    SheetSide, SimpleDate, Skeleton, SkeletonText, Slide, SlideDirection, Slider, SortDirection,
    Sources, Space, Sparkline, SplitView, Stack, StackFrame, StackTrace, StatTile, StatusDot,
    StatusFilter, StatusPill, StreamingText, Subagent, Submission, Suggestions, Svg, SvgTint,
    SwipeAction, SwipeActions, SwipeSide, SwipeTone, Switch, TabBar, TabBarItem, TabItem, Table,
    TableColumn, TableRow, TableSort, Tabs, TabsVariant, TalkMode, TaskItem, TaskList, Terminal,
    TerminalShell, TestCase, TestFailure, TestResults, TestStatus, TestSuite, Text, TextBox,
    TextEditor, TextResponse, TextSpan, ThemeSelector, Themer, ThinkingKind, ThinkingState,
    ThreadEntry, ThreadGroup, ThreadSidebar, Tile, TileStrip, Timeline, TimelineEvent, TitleBar,
    Tone, ToolCall, ToolState, Toolbar, Tooltip, Transition, UptimeStatus, UptimeStrip, UsageLevel,
    VerticalSlider, VirtualList, VoiceCaption, VoiceEvent, VoiceSession, WindowRoot, WrapRow,
};
pub use widgets::{ActionList, ListAction};
pub use widgets::{
    Completion, CompletionEditor, CompletionIntent, CompletionItem, RowAlign, RowAnchor,
    RowPositions,
};
pub use widgets::{ConflictChoices, ConflictPart, ConflictSide, ReadingPosition, WidgetList};
pub use widgets::{LogAction, LogRecord, LogView};
pub use widgets::{ModelChoice, ModelGroup};
pub use widgets::{Suggestion, SuggestionGroup, SuggestionList};
pub use widgets::{ThemeTile, ThemeTileAction};
// Sound made visible.
pub use widgets::{
    ActivityCalendar, AnimatedNumber, BarChart, BarDirection, Gauge, GaugeZone, GlowFrame,
    NumberSize, SeriesChart, SeriesState, ZoneTone,
};
pub use widgets::{AttachmentAction, AttachmentEvent, AttachmentItem, AttachmentTray, file_size};
pub use widgets::{BubbleGroup, BubbleSide, MessageBubble};
pub use widgets::{
    CaptionWord, LiveCaptions, RecordButton, RecordEvent, RecordMode, SoundTrack, SoundTrackEvent,
    Waveform, WaveformStyle,
};
pub use widgets::{
    CodeInput, CommandDial, DateRange, DateRangePicker, DialItem, NumberField, PathSlider,
    PullLever, RangeSlider, StarRating, TagInput,
};
pub use widgets::{
    CompareSlider, GuidedTour, KanbanBoard, KanbanCard, KanbanColumn, KanbanMove, Step, Stepper,
    Toast, ToastEvent, ToastPlace, ToastStack, TourEnd, TourStep,
};
pub use widgets::{
    ImageMode, ImageViewport, OperationRow, OperationState, PdfMark, PdfSearchHit,
    PdfSearchProgress, PdfSearchSession, PdfSelection, PdfVisibleHit,
};
pub use widgets::{ReactionItem, ReactionStrip};
pub use widgets::{SymbolGrid, SymbolItem};
// Characters and reactions.
pub use widgets::{
    Celebration, Companion, CompanionBubble, CompanionCrew, CompanionPeek, CompanionSize,
    CompanionState, CrewEvent, CrewMember, HandOff, MoodMeter, MoodReason, MoodScale, Reaction,
    ReactionBurst, ReactionChange, ReactionCount, ReactionPicker, Species,
};
pub use window::{AccessibilityNode, AccessibilityTree, Role, WindowAction, WindowCommandExecutor};

/// The examples of the guide pages, compiled and run with the documentation tests.
#[cfg(doctest)]
mod guide_pages {
    #[doc = include_str!("../README.md")]
    struct Readme;
    #[doc = include_str!("../docs/site/getting-started.md")]
    struct GettingStarted;
    #[doc = include_str!("../docs/site/everyday.md")]
    struct Everyday;
    #[doc = include_str!("../docs/site/concepts.md")]
    struct Concepts;
    #[doc = include_str!("../docs/site/themes.md")]
    struct Themes;
    #[doc = include_str!("../docs/AI-GUIDE.md")]
    struct BuildersGuide;
    #[doc = include_str!("../docs/SITES.md")]
    struct Sites;
    #[doc = include_str!("../docs/site/characters.md")]
    struct Characters;
    #[doc = include_str!("../docs/site/read-aloud.md")]
    struct ReadAloud;
    #[doc = include_str!("../docs/site/ai-widgets.md")]
    struct AiWidgets;
    #[doc = include_str!("../docs/site/agents.md")]
    struct Agents;
    #[doc = include_str!("../docs/site/files-and-media.md")]
    struct FilesAndMedia;
    #[doc = include_str!("../docs/site/voice.md")]
    struct Voice;
    #[doc = include_str!("../docs/site/figures.md")]
    struct Figures;
    #[doc = include_str!("../docs/site/scenes.md")]
    struct Scenes;
    #[doc = include_str!("../docs/site/glance.md")]
    struct Glance;
    #[doc = include_str!("../docs/site/glance-travel.md")]
    struct GlanceTravel;
    #[doc = include_str!("../docs/site/glance-home.md")]
    struct GlanceHome;
    #[doc = include_str!("../docs/site/glance-time.md")]
    struct GlanceTime;
    #[doc = include_str!("../docs/site/glance-free.md")]
    struct GlanceFree;
    #[doc = include_str!("../docs/site/glance-body.md")]
    struct GlanceBody;
    #[doc = include_str!("../docs/site/glance-work.md")]
    struct GlanceWork;
    #[doc = include_str!("../docs/site/glance-science.md")]
    struct GlanceScience;
    #[doc = include_str!("../docs/site/glance-field.md")]
    struct GlanceField;
    #[doc = include_str!("../docs/site/glance-worlds.md")]
    struct GlanceWorlds;
    #[doc = include_str!("../docs/site/glance-updates.md")]
    struct GlanceUpdates;
    #[doc = include_str!("../docs/site/glance-play.md")]
    struct GlancePlay;
    #[doc = include_str!("../docs/site/glance-daily.md")]
    struct GlanceDaily;
    #[doc = include_str!("../docs/site/glance-board.md")]
    struct GlanceBoardPage;
    #[doc = include_str!("../docs/site/fields.md")]
    struct Fields;
    #[doc = include_str!("../docs/site/guides.md")]
    struct Guides;
    #[doc = include_str!("../docs/site/parts.md")]
    struct Parts;
    #[doc = include_str!("../docs/site/creative.md")]
    struct Creative;
    #[doc = include_str!("../docs/site/studio.md")]
    struct Studio;
    #[doc = include_str!("../docs/site/scene3d.md")]
    struct Scene3d;
}
