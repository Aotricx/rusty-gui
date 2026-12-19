//! First-party controls sharing theme tokens, input handling and geometry probes.

use crate::{
    Canvas, Color, CornerRadii, Event, EventResponse, FontWeight, Key, MouseButton, Point, Rect,
    UiContext, WidgetId, font,
};

/// Common state for controls activated by clicking or pressing Enter/Space.
#[derive(Debug)]
struct Control {
    id: WidgetId,
    bounds: Rect,
    disabled: bool,
    hovered: bool,
    pressed: bool,
}

impl Control {
    fn new() -> Self {
        Self {
            id: WidgetId::next(),
            bounds: Rect::ZERO,
            disabled: false,
            hovered: false,
            pressed: false,
        }
    }

    fn reset(&mut self) {
        self.pressed = false;
        self.hovered = false;
    }

    fn focus(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        if !self.disabled && ctx.is_focus_visible(self.id) {
            c.draw_focus_ring(
                self.bounds,
                CornerRadii::all(t.radii.md),
                t.focus_width,
                t.focus_offset,
                t.palette.focus,
            );
        }
    }

    fn handle(&mut self, event: &Event, ctx: &UiContext<'_>) -> (EventResponse, bool) {
        let ignored = (EventResponse::IGNORED, false);
        if self.disabled {
            return ignored;
        }
        let focused = ctx.is_focused(self.id);
        match event {
            Event::PointerMove(p) => {
                let old = self.hovered;
                self.hovered = self.bounds.contains_half_open(*p);
                (
                    EventResponse {
                        needs_repaint: old != self.hovered,
                        ..EventResponse::IGNORED
                    },
                    false,
                )
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                self.hovered = self.bounds.contains_half_open(*pos);
                self.pressed = self.hovered;
                if self.pressed {
                    (
                        EventResponse {
                            request_focus: true,
                            ..EventResponse::HANDLED_REPAINT
                        },
                        false,
                    )
                } else {
                    (
                        EventResponse {
                            release_focus: focused,
                            needs_repaint: focused,
                            ..EventResponse::IGNORED
                        },
                        false,
                    )
                }
            }
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } if self.pressed => {
                self.pressed = false;
                self.hovered = self.bounds.contains_half_open(*pos);
                (EventResponse::HANDLED_REPAINT, self.hovered)
            }
            Event::KeyDown {
                key: Key::Enter | Key::Character(' '),
                ..
            } if focused => (EventResponse::HANDLED_REPAINT, true),
            Event::FocusLost => {
                self.reset();
                (
                    EventResponse {
                        needs_repaint: true,
                        ..EventResponse::IGNORED
                    },
                    false,
                )
            }
            _ => ignored,
        }
    }
}

macro_rules! control_accessors {
    () => {
        /// Sets whether this control ignores input.
        #[must_use]
        pub fn with_disabled(mut self, disabled: bool) -> Self {
            self.set_disabled(disabled);
            self
        }
        /// Enables or disables the control, cancelling any pending press.
        pub fn set_disabled(&mut self, disabled: bool) {
            self.control.disabled = disabled;
            if disabled {
                self.control.reset();
            }
        }
        /// Whether the control ignores input.
        #[must_use]
        pub fn is_disabled(&self) -> bool {
            self.control.disabled
        }
        /// Whether the pointer is inside the control.
        #[must_use]
        pub fn is_hovered(&self) -> bool {
            self.control.hovered
        }
        /// Whether the pointer is captured by this control.
        #[must_use]
        pub fn is_pressed(&self) -> bool {
            self.control.pressed
        }
    };
}

fn label(c: &mut Canvas<'_>, r: Rect, text: &str, size: f32, ink: Color, center: bool) {
    let weight = FontWeight::Medium;
    let measured = font::measure_text(text, size, weight);
    let x = if center {
        r.x + (r.width - measured.width).max(0.) * 0.5
    } else {
        r.x
    };
    c.push_clip(r);
    c.draw_text(
        text,
        Point::new(x, r.center().y - measured.height * 0.5),
        size,
        weight,
        ink,
    );
    c.pop_clip();
}

fn copy_size(ctx: &UiContext<'_>) -> f32 {
    if ctx.compact {
        ctx.theme.type_scale.copy_lg
    } else {
        ctx.theme.type_scale.copy
    }
}

pub mod activity;
pub mod agent;
pub mod animated;
pub mod avatar;
pub mod badge;
pub mod balanced_grid;
pub mod button;
pub mod card;
pub mod code_block;
pub mod code_editor;
pub(crate) mod code_surface;
pub mod color_picker;
pub mod combo_box;
pub mod commit_graph;
pub mod component;
pub mod containers;
pub mod context_menu;
pub mod data_viz;
pub mod date_picker;
pub mod dialog;
pub mod diff_view;
pub mod drag_list;
pub mod icon;
pub mod image;
pub mod key_scope;
pub mod lazy;
pub mod list;
pub mod markdown;
pub mod menu;
pub mod mouse_area;
pub mod navigation;
pub mod pane_grid;
pub mod pick_list;
pub mod popover;
pub mod qr_code;
pub mod rich_editor;
pub mod rich_text;
pub mod rule;
pub mod scrollable;
pub mod search_field;
pub mod segmented;
pub mod sensor;
pub mod slider;
pub mod svg;
pub mod table;
pub mod tabs;
pub mod terminal;
pub mod text;
pub mod text_editor;
pub mod textbox;
pub mod theme_selector;
pub mod themer;
pub mod title_bar;
pub mod toggle;
pub mod tooltip;
pub mod transition;
pub mod vertical_slider;
pub mod virtual_list;

pub use activity::{
    ActivityRail, ActivityState, ActivityStep, AgentCard, ProgressRing, StatusDot, StatusPill,
};
pub use agent::{
    ActivityIndicator, AgentAvatar, ArtifactAction, ArtifactCard, ArtifactKind, ChainOfThought,
    ChainStep, Checkpoint, Citation, Confirmation, ConfirmationState, ContextUsage, Conversation,
    Decision, EffortLevel, FileChange, FileNode, FileTree, IndicatorSize, IndicatorStyle,
    InlineCitation, Message, MessageAction, MessageActionEvent, MessageActions, MessageRole,
    ModelOption, ModelSelector, Orb, OrbSize, OrbState, Plan, PlanStep, PromptInput, Queue,
    QueueItem, QueueMove, QueueSection, Rating, Reasoning, ReasoningEffort, RiskLevel, SecureInput,
    Sources, StackFrame, StackTrace, StatusFilter, StreamingText, Subagent, Submission,
    Suggestions, TalkMode, TaskItem, TaskList, TestCase, TestFailure, TestResults, TestStatus,
    TestSuite, TextResponse, ThinkingKind, ThinkingState, ToolCall, ToolState, UsageLevel,
    VoiceCaption, VoiceEvent, VoiceSession,
};
pub use animated::{Collapse, Crossfade, Fade, Slide, SlideDirection};
pub use avatar::{Avatar, AvatarSize, AvatarStatus, avatar_initials, avatar_tint};
pub use badge::{Badge, Chip, Dot, EmptyState, Notice, Tone};
pub use balanced_grid::BalancedGrid;
mod action_strip;
pub use action_strip::ActionStrip;
pub use button::{Button, ButtonSize, ButtonVariant};
pub use card::{Card, CardVariant, Tile, TileStrip};
pub use code_block::CodeBlock;
pub use code_editor::CodeEditor;
pub use color_picker::{ColorPicker, hsb_to_rgb, is_valid_hex, rgb_to_hsb, step_hue, step_shade};
pub use combo_box::ComboBox;
pub use commit_graph::CommitGraph;
pub use component::Component;
pub use containers::{Column, Container, Grid, Responsive, Row, Stack};
pub use context_menu::{ContextMenu, MenuBar};
pub use data_viz::{
    Bars, DualRing, Heatmap, Meter, MeterPart, RingGauge, Skeleton, SkeletonText, Sparkline,
    StatTile, Timeline, TimelineEvent, UptimeStatus, UptimeStrip, load_tone,
};
pub use date_picker::{DatePicker, SimpleDate};
pub use dialog::{
    Dialog, DialogResult, DialogSize, Overlay, OverlayTone, PromptCard, Sheet, SheetSide,
};
pub use diff_view::DiffView;
pub use drag_list::{DragItem, DragList, DropZone};
pub use icon::{Icon, IconButton, IconButtonSize, IconButtonVariant, IconName, draw_icon};
pub use image::{ContentFit, Image};
pub use key_scope::KeyScope;
pub use lazy::Lazy;
pub use list::{List, ListRow, ListRowItem, ListVariant};
pub use markdown::MarkdownView;
pub use menu::{Menu, MenuButton, MenuItem};
pub use mouse_area::{Hover, MouseAction, MouseArea, Opaque};
pub use navigation::{
    Details, Eyebrow, KeyValue, KeyValueItem, PageHeader, SectionTitle, SplitView, Toolbar,
};
pub use pane_grid::PaneGrid;
pub use pick_list::PickList;
pub use popover::Popover;
pub use qr_code::{DataTooLong, ErrorCorrection, QrCode};
pub use rich_editor::{Mention, RichTextEditor};
pub use rich_text::{Highlight, HighlightKind, RichText, TextSpan};
pub use rule::{Rule, Space};
pub use scrollable::Scrollable;
pub use search_field::SearchField;
pub use segmented::{SegmentOption, SegmentedControl};
pub use sensor::{Observation, Sensor};
pub use slider::{ProgressBar, ProgressTone, Slider};
pub use svg::{Svg, SvgTint};
pub use table::{
    ColumnAlign, SortDirection, Table, TableColumn, TableRow, TableSort, next_table_sort,
};
pub use tabs::{DocumentTab, DocumentTabs, TabItem, Tabs, TabsVariant};
pub use terminal::Terminal;
pub use text::Text;
pub use text_editor::TextEditor;
pub use textbox::TextBox;
pub use theme_selector::ThemeSelector;
pub use themer::Themer;
pub use title_bar::TitleBar;
pub use toggle::{Checkbox, Radio, Switch};
pub use tooltip::Tooltip;
pub use transition::Transition;
pub use vertical_slider::VerticalSlider;
pub use virtual_list::VirtualList;
