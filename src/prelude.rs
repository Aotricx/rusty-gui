//! Convenient prelude re-exporting the most commonly used `rusty-gui` types and widgets.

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
    DragPhase, DropPayload, Event, EventResponse, ImeEvent, Key, Modifiers, MouseButton,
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
pub use crate::image::{ImageError, decode as decode_image, decode_bmp, decode_png, decode_ppm};
pub use crate::input::{
    ActionId, BindingTarget, CaptureManager, ContextPredicate, CursorIcon, DispatchOutcome,
    DispatchResult, FocusManager, FocusNode, FocusPath, HitBehavior, HitTestIndex, Hitbox,
    KeyBinding, KeyBindings, KeyChord, KeyContext, KeyDispatcher, Keymap, Keystroke, Os,
    Resolution, format_keystrokes, parse_keystrokes, set_ime_document,
};
pub use crate::ipc::{
    HttpMethod, HttpRequest, HttpResponse, IpcError, JsonValue, RpcClient, RpcMessage,
    WsConnection, WsMessage, parse_json, to_json_pretty, to_json_string,
};
pub use crate::layout::{ClipPolicy, ContrastSample, LayoutNode, OverlapPolicy, WidgetRole};
pub use crate::layout_engine::{Alignment, Axis, Breakpoint, Length, Limits, ScrollState, Sizing};
pub use crate::markdown::{
    Block as MarkdownBlock, Document as MarkdownDocument, Inline as MarkdownInline, Language,
    TokenKind, parse as parse_markdown,
};
pub use crate::overlay::{
    AnchorPlacement, OverlayManager, OverlayPortal, PlacementRequest, PlacementResult,
};
pub use crate::paint::{Canvas, Pixmap};
pub use crate::platform::dialogs::{
    FileDialog, FileFilter, NativeMenu, NativeMenuBar, NativeMenuItem, TrayMenuConfig,
    install_menu_bar, install_tray, remove_tray, show_context_menu,
};
pub use crate::platform::{WindowConfig, run_window};
pub use crate::probe::{FindingKind, ProbeFinding, audit_tree};
pub use crate::renderer::{CpuRenderer, CpuSurface, FrameStats, GlyphAtlas, Renderer};
pub use crate::runtime::{
    AbortHandle, Application, ApplicationHost, Clock, FakeClock, ReactiveApp, RuntimeDriver,
    Subscription, SubscriptionId, Task, TaskSender,
};
pub use crate::scene::{Damage, DamageTracker, DrawCommand, Primitive, Quad, Scene, SceneBuilder};
pub use crate::terminal::{
    Cell, CellFlags, CursorStyle, MemoryPty, Pty, TermColor, TerminalGrid, TerminalState,
    encode_key,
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
pub use crate::widget::{LayerEntry, LayerKind, LayerStack, UiContext, Widget, WidgetId};
pub use crate::widgets::{
    ActivityIndicator, ActivityRail, ActivityState, ActivityStep, AgentAvatar, AgentCard,
    ArtifactAction, ArtifactCard, ArtifactKind, Avatar, AvatarSize, AvatarStatus, Badge, Bars,
    Button, ButtonSize, ButtonVariant, Card, CardVariant, Checkbox, Chip, CodeBlock, Collapse,
    ColorPicker, Column, ColumnAlign, ComboBox, Component, Container, ContentFit, ContextMenu,
    Crossfade, DataTooLong, DatePicker, Details, Dialog, DialogResult, DialogSize, DocumentTab,
    DocumentTabs, Dot, DragItem, DragList, DropZone, DualRing, EmptyState, ErrorCorrection,
    Eyebrow, Fade, FileChange, FileNode, FileTree, Grid, Heatmap, Hover, Icon, IconButton,
    IconButtonSize, IconButtonVariant, IconName, Image, IndicatorSize, IndicatorStyle, KeyValue,
    KeyValueItem, Lazy, List, ListRow, ListRowItem, ListVariant, MarkdownView, Menu, MenuBar,
    MenuButton, MenuItem, Meter, MeterPart, MouseAction, MouseArea, Notice, Observation, Opaque,
    Orb, OrbSize, OrbState, Overlay, OverlayTone, PageHeader, PaneGrid, PickList, Popover,
    ProgressBar, ProgressRing, ProgressTone, PromptCard, QrCode, Radio, Responsive, RichText,
    RingGauge, Row, Rule, Scrollable, SearchField, SectionTitle, SegmentOption, SegmentedControl,
    Sensor, Sheet, SheetSide, SimpleDate, Skeleton, SkeletonText, Slide, SlideDirection, Slider,
    SortDirection, Space, Sparkline, SplitView, Stack, StackFrame, StackTrace, StatTile, StatusDot,
    StatusFilter, StatusPill, Switch, TabItem, Table, TableColumn, TableRow, TableSort, Tabs,
    TabsVariant, TalkMode, Terminal, TestCase, TestFailure, TestResults, TestStatus, TestSuite,
    Text, TextBox, TextEditor, TextSpan, ThemeSelector, Themer, Tile, TileStrip, Timeline,
    TimelineEvent, Tone, Toolbar, Tooltip, Transition, UptimeStatus, UptimeStrip, VerticalSlider,
    VirtualList, VoiceCaption, VoiceEvent, VoiceSession,
};
pub use crate::window::{
    AccessibilityNode, AccessibilityTree, Role, WindowAction, WindowCommand, WindowCommandExecutor,
    WindowRegistry, WindowSettings, WindowState,
};
