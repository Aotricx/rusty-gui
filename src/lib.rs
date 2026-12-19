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

pub mod animation;
pub mod civil;
pub mod clipboard;
pub mod code;
pub mod color;
pub mod core;
pub mod crypto;
pub mod diagram;
pub mod diff;
pub mod error;
pub mod event;
pub mod font;
pub mod geometry;
pub mod graph;
pub mod graphics;
pub mod image;
pub mod input;
pub mod ipc;
pub mod layout;
pub mod layout_engine;
pub mod markdown;
pub mod net;
pub mod offscreen;
pub mod overlay;
pub mod paint;
pub mod platform;
pub mod png;
pub mod prelude;
pub mod probe;
pub mod renderer;
pub mod richtext;
pub mod runtime;
pub mod scene;
pub mod syntax;
pub mod terminal;
pub mod text;
pub mod theme;
pub mod theme_presets;
pub mod tree;
pub mod ttf;
pub mod widget;
pub mod widgets;
pub mod window;

pub use animation::{
    Animated, AnimationTimeline, Easing, Interpolate, Keyframe, Pace, Spring, SpringlessTransition,
    stagger_delay,
};
pub use color::{Color, Oklab, Oklch};
pub use core::{ClipId, ElementKey, Invalidation, LayerId, RedrawRequest, TransformId, WindowId};
pub use error::{ClipboardError, Error, LayoutError, ReconcileError, RenderError, WindowError};
pub use event::{
    DialogOutcome, DialogRequestId, DragPhase, DropPayload, Event, EventResponse, FileDialogEvent,
    ImeEvent, Key, Modifiers, MouseButton, UserEvent,
};
pub use font::{
    FontWeight, GlyphCacheStats, ShapedGlyph, ShapedRun, glyph_cache_stats, set_glyph_cache_budget,
    shape_run,
};
pub use geometry::{Constraints, CornerRadii, Insets, Point, Rect, Size};
pub use graphics::Transform2D;
pub use image::{
    ImageError, decode as decode_image, decode_bmp, decode_jpeg, decode_png, decode_ppm,
};
pub use input::{PointerInfo, PointerKind, RouteItem, Router, pointer_info, with_pointer_info};
pub use layout::{ClipPolicy, ContrastSample, LayoutNode, OverlapPolicy, WidgetRole};
pub use offscreen::{render_to_pixmap, render_widget};
pub use paint::{Canvas, Pixmap, TextAlign, VerticalAlign, WrappedText, measure_wrapped};
pub use platform::dialogs::{
    DialogKind, FileDialog, FileFilter, NativeMenu, NativeMenuBar, NativeMenuItem, TrayMenuConfig,
    install_menu_bar, install_tray, remove_tray, show_context_menu,
};
pub use platform::{
    ControlsSide, ControlsStyle, Waker, WindowChrome, WindowConfig, WindowControl, WindowHandle,
    WindowUpdates, run_window,
};
pub use probe::{FindingKind, ProbeFinding, audit_tree};
pub use runtime::{Application, ApplicationHost, TaskSender};
pub use theme::{
    ContrastViolation, ControlHeights, CornerStyle, Density, Motion, Palette, Radii, Scale,
    Spacing, Theme, ThemeMode, TypeScale,
};
pub use theme_presets::{
    BUILTIN_PRESETS, DATA_PALETTE_LEN, ThemePreset, ThemeSelection, data_color,
};
pub use widget::{LayerEntry, LayerKind, LayerStack, UiContext, Widget, WidgetId};
pub use widgets::{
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
pub use widgets::{CodeEditor, CommitGraph, DiffView};
pub use window::{AccessibilityNode, AccessibilityTree, Role, WindowAction, WindowCommandExecutor};
