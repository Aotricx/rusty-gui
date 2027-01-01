//! Convenient prelude re-exporting the most commonly used `rusty-gui` types and widgets.

pub use crate::accessibility::{AccessRole, Semantics};
pub use crate::animation::{
    Animated, AnimationTimeline, Easing, Interpolate, Keyframe, Pace, Spring, SpringlessTransition,
    stagger_delay,
};
pub use crate::clipboard::{Clipboard, MemoryClipboard, SystemClipboard};
pub use crate::collections::{
    Bias, Cursor, Dimension, Item, Rope, SumTree, Summary, TextPoint, TextSummary,
};
pub use crate::color::{Color, Oklab, Oklch};
pub use crate::core::{
    ClipId, ElementKey, Invalidation, LayerId, RedrawRequest, TransformId, WindowId,
};
pub use crate::error::{
    ClipboardError, Error, LayoutError, ReconcileError, RenderError, WindowError,
};
pub use crate::event::{
    DialogOutcome, DialogRequestId, DragPhase, DropPayload, Event, EventResponse, FileDialogEvent,
    ImeEvent, Key, Modifiers, MouseButton, ScrollPhase, TouchPhase, UserEvent,
};
pub use crate::font::{
    FontWeight, GlyphCacheStats, ShapedGlyph, ShapedRun, glyph_cache_stats, set_glyph_cache_budget,
    shape_run,
};
pub use crate::geometry::{Constraints, CornerRadii, Insets, Point, Rect, Size};
pub use crate::graphics::{
    CanvasProgram, Fill, FillRule, Frame, Geometry, GeometryCache, LineCap, LineJoin, Path,
    PathBuilder, Stroke, Transform2D, VectorCanvas,
};
pub use crate::image::{
    GifDecoder, GifFrame, ImageError, decode as decode_image, decode_bmp, decode_gif, decode_jpeg,
    decode_png, decode_ppm,
};
pub use crate::input::{
    ActionId, BindingTarget, CaptureManager, ContextPredicate, CursorIcon, DispatchOutcome,
    DispatchResult, FocusManager, FocusNode, FocusPath, GroupOrientation, HitBehavior,
    HitTestIndex, Hitbox, KeyBinding, KeyBindings, KeyChord, KeyContext, KeyDispatcher, Keymap,
    Keystroke, Os, Resolution, format_keystrokes, parse_keystrokes, parse_keystrokes_for,
    set_ime_document,
};
pub use crate::input::{
    PointerInfo, PointerKind, RouteItem, Router, Swipe, SwipeDirection, SwipeEvent, TextKind,
    pointer_info, with_pointer_info,
};
pub use crate::ipc::{
    HttpMethod, HttpRequest, HttpResponse, IpcError, JsonValue, OriginPolicy, RpcClient,
    RpcMessage, WsConnection, WsMessage, parse_json, to_json_pretty, to_json_string,
};
pub use crate::layout::{
    ClipPolicy, ContrastSample, FocusPolicy, LayoutNode, OverlapPolicy, WidgetRole,
};
pub use crate::layout_engine::{
    Alignment, Axis, BalancedLayout, BalancedSpec, Breakpoint, GridDirection, Length, Limits,
    ScrollState, Sizing, solve_balanced_grid,
};
pub use crate::markdown::{
    Block as MarkdownBlock, BlockEdit, Document as MarkdownDocument, FormatEdit, FormatStyle,
    Inline as MarkdownInline, Language, SourceBlock, SourceBlocks, SourceEdit, SourceKind,
    TokenKind, parse as parse_markdown,
};
pub use crate::offscreen::{render_to_pixmap, render_widget};
pub use crate::overlay::{
    AnchorPlacement, OverlayManager, OverlayPortal, PlacementRequest, PlacementResult,
};
pub use crate::paint::{Canvas, Pixmap, TextAlign, VerticalAlign, WrappedText, measure_wrapped};
pub use crate::platform::dialogs::{
    CLOSE_REQUESTED, DialogKind, FileDialog, FileFilter, MenuRole, NativeMenu, NativeMenuBar,
    NativeMenuItem, QUIT_REQUESTED, TrayMenuConfig, install_dock_menu, install_menu_bar,
    install_tray, remove_tray, show_context_menu,
};
pub use crate::platform::{
    ControlsSide, ControlsStyle, Waker, WindowChrome, WindowConfig, WindowControl, WindowHandle,
    WindowUpdates, run_window,
};
pub use crate::probe::{FindingKind, ProbeFinding, audit_tree};
pub use crate::renderer::{CpuRenderer, CpuSurface, FrameStats, GlyphAtlas, Renderer};
pub use crate::runtime::{
    AbortHandle, Application, ApplicationHost, Clock, FakeClock, ReactiveApp, RuntimeDriver,
    Subscription, SubscriptionId, Task, TaskSender, TestScheduler,
};
pub use crate::scene::{Damage, DamageTracker, DrawCommand, Primitive, Quad, Scene, SceneBuilder};
pub use crate::svg::{SvgDocument, SvgError, SvgLabels, SvgRasterLayer};
pub use crate::terminal::{
    Cell, CellFlags, ClipboardAccess, CursorStyle, Link, LinkKind, MemoryPty, Modes, MouseEncoding,
    MouseMode, MouseReport, Pty, SelectionKind, Snapshot, TermColor, TermEvent, TerminalGrid,
    TerminalState, encode_key,
};
pub use crate::text::{Edit, EditorState, Movement, Selection, TextBuffer, TextLayout, WrapMode};
pub use crate::theme::{
    CornerStyle, Density, Motion, Palette, Radii, Scale, Spacing, Theme, ThemeMode, TypeScale,
};
pub use crate::theme_presets::{
    BUILTIN_PRESETS, DATA_PALETTE_LEN, ThemePreset, ThemeSelection, data_color,
};
pub use crate::tree::{
    DeclarativeWidget, Element, EventStatus, MessageSink, ReconcileReport, Tree, WidgetOperation,
};
pub use crate::widget::{
    Following, LayerEntry, LayerKind, LayerStack, Shared, UiContext, Widget, WidgetId, follow,
    shared,
};
pub use crate::widgets::FileTarget;
pub use crate::widgets::MatrixView;
pub use crate::widgets::agent::quota_window::{QuotaWindow, ResetState};
pub use crate::widgets::agent::workbench::{
    AnswerState, AnswerVote, CatalogTool, CompareEvent, ComparedAnswer, ComputerStep,
    ComputerSteps, ComputerStepsEvent, ContextMap, ContextPart, CostEvent, CostMeter, CostOutlook,
    EvalBoard, EvalCase, EvalEvent, EvalScore, Handoff, HandoffAgent, HandoffCard, HandoffGraph,
    HandoffRequest, HandoffState, ImageGeneration, ImageGenerationEvent, ImageGenerationState,
    MemoryEntry, MemoryEvent, MemoryList, Passage, PassageUse, PromptTemplate, PromptVariable,
    ResponseCompare, RetrievalEvent, RetrievalView, ScoreChange, ScoredToken, StepAction,
    TokenEvent, TokenView, ToolCatalog, ToolCatalogEvent, ToolEffect, ToolPermission, ToolSpan,
    ToolWaterfall, UsageStream, UsageTurn, VariableKind, VoiceTurn, VoiceTurns,
};
pub use crate::widgets::avatar::AvatarPair;
pub use crate::widgets::busy_rows::{BusyRow, BusyRows, BusyStatus};
pub use crate::widgets::data_panel::DataPanel;
pub use crate::widgets::day_segments::{DaySegment, Lane, SegmentError, SegmentState, arrange_day};
pub use crate::widgets::desks::*;
pub use crate::widgets::document_frame::{DocumentFrame, DocumentInput};
pub use crate::widgets::drag_area::DragArea;
pub use crate::widgets::drag_targets::{DragTarget, DragTargets};
pub use crate::widgets::event_month::{EventMonth, MonthAction};
pub use crate::widgets::fields::{IdentityToken, recipient_tokens};
pub use crate::widgets::format_bar::{FormatBar, FormatCommand, FormattedEditor};
pub use crate::widgets::group_selection::{GroupRow, GroupSelection};
pub use crate::widgets::live_note::{LiveNote, NoteMode};
pub use crate::widgets::message_envelope::{DeliveryField, EnvelopeEvent, MessageEnvelope};
pub use crate::widgets::nav_strip::{NavIntent, NavItem, NavStrip};
pub use crate::widgets::navigation_tree::{NavigationEvent, NavigationNode, NavigationTree};
pub use crate::widgets::picture_block::{ImageState, PictureAction, PictureBlock, PictureToken};
pub use crate::widgets::reveal_actions::{ActionPlacement, RevealActions};
pub use crate::widgets::studio::*;
pub use crate::widgets::textbox::EditError;
pub use crate::widgets::time_field::TimeField;
pub use crate::widgets::time_gesture::{ScheduleIntent, TimeGesture};
pub use crate::widgets::time_grid::{GridHit, TimeGrid, TimeSlot};
pub use crate::widgets::{
    AccountStep, ActionStrip, ActivityIndicator, ActivityRail, ActivityState, ActivityStep,
    AdaptivePanel, Agenda, AgendaAction, AgentAvatar, AgentCard, AgentPointer, AnimatedImage,
    ArtifactAction, ArtifactCard, ArtifactKind, Availability, Avatar, AvatarSize, AvatarStatus,
    Badge, BalancedGrid, BarKey, Bars, BrowserEntry, BrowserRequest, Button, ButtonSize,
    ButtonVariant, Calendar, Card, CardVariant, ChainOfThought, ChainStep, ChangeReview,
    ChangeReviewEvent, Checkbox, Checkpoint, Chip, Citation, CodeBlock, Collapse, ColorPicker,
    Column, ColumnAlign, ComboBox, Component, Composer, ComposerAction, ComposerSetting,
    ComposerStyle, Confirmation, ConfirmationState, Container, ContentFit, ContextMenu,
    ContextUsage, ControlAction, ControlBar, ControlState, Conversation, Crossfade, DataTooLong,
    DatePicker, Decision, DesktopView, Details, DiagramEditor, Dialog, DialogResult, DialogSize,
    DocumentTab, DocumentTabs, Dot, DragItem, DragList, DropZone, DualRing, EffortLevel,
    EmailAction, EmailView, EmptyState, ErrorCorrection, Eyebrow, Fade, FileBrowser, FileChange,
    FileCollection, FileContent, FileItem, FileLayout, FileNode, FilePreview, FileTree, FormRow,
    Grid, Heatmap, Highlight, HighlightKind, Hover, Icon, IconButton, IconButtonSize,
    IconButtonVariant, IconName, Image, IndicatorSize, IndicatorStyle, InlineCitation, Kept,
    KeyBar, KeyValue, KeyValueItem, Lazy, List, ListRow, ListRowItem, ListVariant, MarkdownView,
    MediaPlayer, MediaPlayerEvent, Meeting, Menu, MenuBar, MenuButton, MenuItem, Message,
    MessageAction, MessageActionEvent, MessageActions, MessageRole, Meter, MeterPart, ModelAccount,
    ModelOption, ModelPicker, ModelRoute, ModelSelection, ModelSelector, MouseAction, MouseArea,
    Notice, Observation, Opaque, Orb, OrbSize, OrbState, OrbStyle, OrbTint, Overlay, OverlayTone,
    PageColumn, PageColumns, PageHeader, PageStack, Pager, Pages, PaneGrid, PdfView, PdfViewEvent,
    PdfZoom, PickList, Plan, PlanStep, PointerStyle, Popover, ProgressBar, ProgressRing,
    ProgressTone, PromptCard, PromptInput, PullToRefresh, QrCode, Queue, QueueItem, QueueMove,
    QueueSection, Radio, Rating, Reasoning, ReasoningEffort, Responsive, ReviewFile, ReviewLine,
    RichText, RichTextEditor, RingGauge, RiskLevel, Row, Rsvp, Rule, Scrollable, SearchField,
    SectionTitle, SecureInput, SegmentOption, SegmentedControl, Sensor, Sheet, SheetSide,
    SimpleDate, Skeleton, SkeletonText, Slide, SlideDirection, Slider, SortDirection, Sources,
    Space, Sparkline, SplitView, Stack, StackFrame, StackTrace, StatTile, StatusDot, StatusFilter,
    StatusPill, StreamingText, Subagent, Submission, Suggestions, Svg, SvgTint, SwipeAction,
    SwipeActions, SwipeSide, SwipeTone, Switch, TabBar, TabBarItem, TabItem, Table, TableColumn,
    TableRow, TableSort, Tabs, TabsVariant, TalkMode, TaskItem, TaskList, Terminal, TerminalShell,
    TestCase, TestFailure, TestResults, TestStatus, TestSuite, Text, TextBox, TextEditor,
    TextResponse, TextSpan, ThemeSelector, Themer, ThinkingKind, ThinkingState, ThreadEntry,
    ThreadGroup, ThreadSidebar, Tile, TileStrip, Timeline, TimelineEvent, TitleBar, Tone, ToolCall,
    ToolState, Toolbar, Tooltip, Transition, UptimeStatus, UptimeStrip, UsageLevel, VerticalSlider,
    VirtualList, VoiceCaption, VoiceEvent, VoiceSession, WindowRoot, WrapRow,
};
pub use crate::widgets::{ActionList, ListAction};
pub use crate::widgets::{
    AgentRun, AgentRunAction, AgentRunStatus, AgentRunStep, AgentRuns, AgentRunsDemo,
    AgentRunsVariant,
};
pub use crate::widgets::{
    Completion, CompletionEditor, CompletionIntent, CompletionItem, RowAlign, RowAnchor,
    RowPositions,
};
pub use crate::widgets::{
    ConflictChoices, ConflictPart, ConflictSide, ReadingPosition, WidgetList,
};
pub use crate::widgets::{LogAction, LogRecord, LogView};
pub use crate::widgets::{ModelChoice, ModelGroup};
pub use crate::widgets::{Suggestion, SuggestionGroup, SuggestionList};
pub use crate::widgets::{ThemeTile, ThemeTileAction};
// Sound made visible.
pub use crate::widgets::{
    ActivityCalendar, AnimatedNumber, BarChart, BarDirection, Gauge, GaugeZone, GlowFrame,
    NumberSize, SeriesChart, SeriesState, ZoneTone,
};
pub use crate::widgets::{
    AttachmentAction, AttachmentEvent, AttachmentItem, AttachmentTray, file_size,
};
pub use crate::widgets::{BubbleGroup, BubbleSide, MessageBubble};
pub use crate::widgets::{
    CaptionWord, LiveCaptions, RecordButton, RecordEvent, RecordMode, SoundTrack, SoundTrackEvent,
    Waveform, WaveformStyle,
};
pub use crate::widgets::{
    CodeInput, CommandDial, DateRange, DateRangePicker, DialItem, NumberField, PathSlider,
    PullLever, RangeSlider, StarRating, TagInput,
};
pub use crate::widgets::{
    CompareSlider, GuidedTour, KanbanBoard, KanbanCard, KanbanColumn, KanbanMove, Step, Stepper,
    Toast, ToastEvent, ToastPlace, ToastStack, TourEnd, TourStep,
};
pub use crate::widgets::{
    ImageMode, ImageViewport, OperationRow, OperationState, PdfMark, PdfSearchHit,
    PdfSearchProgress, PdfSearchSession, PdfSelection, PdfVisibleHit,
};
pub use crate::widgets::{ReactionItem, ReactionStrip};
pub use crate::widgets::{SymbolGrid, SymbolItem};
// Characters and reactions.
pub use crate::widgets::{
    Celebration, Companion, CompanionBubble, CompanionCrew, CompanionPeek, CompanionSize,
    CompanionState, CrewEvent, CrewMember, HandOff, MoodMeter, MoodReason, MoodScale, Reaction,
    ReactionBurst, ReactionChange, ReactionCount, ReactionPicker, Species,
};
pub use crate::window::{
    AccessibilityNode, AccessibilityTree, Role, WindowAction, WindowCommand, WindowCommandExecutor,
    WindowRegistry, WindowSettings, WindowState,
};

pub use crate::widgets::craft::*;
pub use crate::widgets::glance::*;
pub use crate::widgets::parts::*;
pub use crate::widgets::scene3d::*;
pub use crate::widgets::scenes::*;
