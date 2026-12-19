//! Convenient prelude re-exporting the most commonly used `rusty-gui` types and widgets.

pub use crate::animation::{
    Animated, AnimationTimeline, Easing, Interpolate, Keyframe, Pace, Spring, SpringlessTransition,
    stagger_delay,
};
pub use crate::clipboard::{Clipboard, MemoryClipboard, SystemClipboard};
pub use crate::color::{Color, Oklab, Oklch};
pub use crate::core::{
    ClipId, ElementKey, Invalidation, LayerId, RedrawRequest, TransformId, WindowId,
};
pub use crate::error::{
    ClipboardError, Error, LayoutError, ReconcileError, RenderError, WindowError,
};
pub use crate::event::{
    DialogOutcome, DialogRequestId, DragPhase, DropPayload, Event, EventResponse, FileDialogEvent,
    ImeEvent, Key, Modifiers, MouseButton, UserEvent,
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
    ActionId, CaptureManager, CursorIcon, FocusManager, HitBehavior, HitTestIndex, Hitbox,
    KeyChord, Keymap, set_ime_document,
};
pub use crate::input::{
    PointerInfo, PointerKind, RouteItem, Router, pointer_info, with_pointer_info,
};
pub use crate::ipc::{
    HttpMethod, HttpRequest, HttpResponse, IpcError, JsonValue, RpcClient, RpcMessage,
    WsConnection, WsMessage, parse_json, to_json_pretty, to_json_string,
};
pub use crate::layout::{ClipPolicy, ContrastSample, LayoutNode, OverlapPolicy, WidgetRole};
pub use crate::layout_engine::{
    Alignment, Axis, BalancedLayout, BalancedSpec, Breakpoint, GridDirection, Length, Limits,
    ScrollState, Sizing, solve_balanced_grid,
};
pub use crate::markdown::{
    Block as MarkdownBlock, Document as MarkdownDocument, Inline as MarkdownInline, Language,
    TokenKind, parse as parse_markdown,
};
pub use crate::offscreen::{render_to_pixmap, render_widget};
pub use crate::overlay::{
    AnchorPlacement, OverlayManager, OverlayPortal, PlacementRequest, PlacementResult,
};
pub use crate::paint::{Canvas, Pixmap, TextAlign, VerticalAlign, WrappedText, measure_wrapped};
pub use crate::platform::dialogs::{
    DialogKind, FileDialog, FileFilter, NativeMenu, NativeMenuBar, NativeMenuItem, TrayMenuConfig,
    install_menu_bar, install_tray, remove_tray, show_context_menu,
};
pub use crate::platform::{
    ControlsSide, ControlsStyle, Waker, WindowChrome, WindowConfig, WindowControl, WindowHandle,
    WindowUpdates, run_window,
};
pub use crate::probe::{FindingKind, ProbeFinding, audit_tree};
pub use crate::renderer::{CpuRenderer, CpuSurface, FrameStats, GlyphAtlas, Renderer};
pub use crate::runtime::{
    AbortHandle, Application, ApplicationHost, Clock, FakeClock, ReactiveApp, RuntimeDriver,
    Subscription, SubscriptionId, Task, TaskSender,
};
pub use crate::scene::{Damage, DamageTracker, DrawCommand, Primitive, Quad, Scene, SceneBuilder};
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
pub use crate::widget::{LayerEntry, LayerKind, LayerStack, UiContext, Widget, WidgetId};
pub use crate::widgets::{
    ActivityRail, ActivityState, ActivityStep, AgentCard, Avatar, AvatarSize, AvatarStatus, Badge,
    BalancedGrid, Bars, Button, ButtonSize, ButtonVariant, Card, CardVariant, Checkbox, Chip,
    CodeBlock, Collapse, ColorPicker, Column, ColumnAlign, ComboBox, Component, Container,
    ContentFit, ContextMenu, Crossfade, DataTooLong, DatePicker, Details, Dialog, DialogResult,
    DialogSize, DocumentTab, DocumentTabs, Dot, DragItem, DragList, DropZone, DualRing, EmptyState,
    ErrorCorrection, Eyebrow, Fade, Grid, Heatmap, Highlight, HighlightKind, Hover, Icon,
    IconButton, IconButtonSize, IconButtonVariant, IconName, Image, KeyValue, KeyValueItem, Lazy,
    List, ListRow, ListRowItem, ListVariant, MarkdownView, Menu, MenuBar, MenuButton, MenuItem,
    Meter, MeterPart, MouseAction, MouseArea, Notice, Observation, Opaque, Overlay, OverlayTone,
    PageHeader, PaneGrid, PickList, Popover, ProgressBar, ProgressRing, ProgressTone, PromptCard,
    QrCode, Radio, Responsive, RichText, RingGauge, Row, Rule, Scrollable, SearchField,
    SectionTitle, SegmentOption, SegmentedControl, Sensor, Sheet, SheetSide, SimpleDate, Skeleton,
    SkeletonText, Slide, SlideDirection, Slider, SortDirection, Space, Sparkline, SplitView, Stack,
    StatTile, StatusDot, StatusPill, Switch, TabItem, Table, TableColumn, TableRow, TableSort,
    Tabs, TabsVariant, Terminal, Text, TextBox, TextEditor, TextSpan, ThemeSelector, Themer, Tile,
    TileStrip, Timeline, TimelineEvent, TitleBar, Tone, Toolbar, Tooltip, Transition, UptimeStatus,
    UptimeStrip, VerticalSlider, VirtualList,
};
pub use crate::window::{
    AccessibilityNode, AccessibilityTree, Role, WindowAction, WindowCommand, WindowCommandExecutor,
    WindowRegistry, WindowSettings, WindowState,
};
