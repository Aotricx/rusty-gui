//! First-party controls sharing theme tokens, input handling and geometry probes.

use crate::{
    Canvas, Color, CornerRadii, Event, EventResponse, FontWeight, Key, MouseButton, Point, Rect,
    Theme, UiContext, WidgetId, font,
    text::{Direction, TextLayout, bidi},
    untrusted::display_text,
};

/// Common state for controls activated by clicking or pressing Enter/Space.
#[derive(Debug)]
struct Control {
    id: WidgetId,
    bounds: Rect,
    disabled: bool,
    hovered: bool,
    pressed: bool,
    lift: crate::Animated<f32>,
}

impl Control {
    fn new() -> Self {
        Self {
            id: WidgetId::next(),
            bounds: Rect::ZERO,
            disabled: false,
            hovered: false,
            pressed: false,
            lift: crate::Animated::new(0., crate::Pace::Fast, crate::Easing::EaseOutCubic),
        }
    }

    fn reset(&mut self) {
        self.pressed = false;
        self.hovered = false;
        self.lift.snap_to(0.);
    }

    // Paint translation only. The hit region and measured bounds stay fixed.
    fn visual(&self, ctx: &UiContext<'_>) -> Rect {
        let mut r = self.bounds;
        if ctx.theme.motion.is_lively() && !ctx.is_focus_visible(self.id) {
            r.y -= ctx.theme.spacing.s0_5 * self.lift.value();
        }
        r
    }
    fn interact(&mut self, event: &Event, ctx: &UiContext<'_>) -> (EventResponse, bool) {
        let (response, clicked) = self.handle(event, ctx);
        if !ctx.theme.motion.is_lively()
            || self.disabled
            || matches!(event, Event::KeyDown { .. } | Event::FocusLost)
        {
            self.lift.snap_to(0.);
            return (response, clicked);
        }
        let target = f32::from(self.hovered && !self.pressed);
        if !self.lift.active() && self.lift.value() == target {
            return (response, clicked);
        }
        (
            response.merge(button::animate(&mut self.lift, target, event, ctx, false)),
            clicked,
        )
    }
    fn focus(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        self.focus_shape(c, ctx, CornerRadii::all(ctx.theme.radii.control()));
    }
    fn focus_shape(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>, radii: CornerRadii) {
        let t = ctx.theme;
        if !self.disabled && ctx.is_focus_visible(self.id) {
            c.draw_focus_ring(
                self.bounds,
                radii,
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
    line_label(c, r, text, size, FontWeight::Medium, ink, center);
}

/// The size of a text of `size` in the usual theme, when `theme` has larger text than that.
fn usual_size(size: f32, theme: &Theme) -> Option<f32> {
    let (usual, now) = (crate::theme::TypeScale::default(), theme.type_scale);
    if now.copy <= usual.copy {
        return None;
    }
    let sizes = [
        (now.meta, usual.meta),
        (now.label, usual.label),
        (now.copy, usual.copy),
        (now.copy_lg, usual.copy_lg),
        (now.heading, usual.heading),
        (now.display, usual.display),
    ];
    let same = sizes.iter().find(|(now, _)| (now - size).abs() < 0.01);
    // A size of its own does not get smaller than the smallest of the theme.
    let own = (size * usual.copy / now.copy).max(size.min(usual.meta));
    Some(same.map_or(own, |(_, usual)| *usual))
}

/// The size in which all of `parts`, each a text and the width it has, are whole. Larger text than
/// usual gets smaller for that, down to its usual size. Usual text keeps its own size.
fn caption_size<'a>(
    parts: impl IntoIterator<Item = (&'a str, f32)>,
    size: f32,
    weight: FontWeight,
    theme: &Theme,
) -> f32 {
    let Some(usual) = usual_size(size, theme) else {
        return size;
    };
    let mut fit = size;
    for (text, room) in parts {
        // Letters do not get narrower as evenly as their size, least of all in a browser.
        while fit > usual && font::measure_text(text, fit, weight).width > room {
            fit = (fit - 0.5).max(usual);
        }
    }
    fit
}

/// The caption of a control on one line. See [`caption_size`].
fn caption(
    c: &mut Canvas<'_>,
    r: Rect,
    text: &str,
    size: f32,
    ink: Color,
    center: bool,
    theme: &Theme,
) {
    let size = caption_size([(text, r.width)], size, FontWeight::Medium, theme);
    label(c, r, text, size, ink, center);
}

// A time or date loses its meaning when the last digits are cut off.
fn reading_size(text: &str, size: f32, weight: FontWeight, width: f32) -> f32 {
    let measured = font::measure_text(text, size, weight).width;
    if measured <= width {
        return size;
    }
    let floor = crate::theme::TypeScale::default().meta.min(size);
    let fit = (size * (width / measured)).floor().max(floor);
    // Rounding and hinting can change the width at the new size.
    if fit > floor && font::measure_text(text, fit, weight).width > width {
        (fit - 1.).max(floor)
    } else {
        fit
    }
}

// Only allocate on overflow. Measure whole prefixes, including the ellipsis, so
// browser/native shaping and kerning stay in sync with the final paint command.
pub(crate) fn line_label(
    c: &mut Canvas<'_>,
    r: Rect,
    text: &str,
    size: f32,
    weight: FontWeight,
    ink: Color,
    center: bool,
) {
    if r.is_empty() || text.is_empty() {
        return;
    }
    // Labels name files, tools and hosts: nothing in them may reorder or hide what is read.
    label_line(c, r, &display_text(text), size, weight, ink, center);
}

fn label_line(
    c: &mut Canvas<'_>,
    r: Rect,
    text: &str,
    size: f32,
    weight: FontWeight,
    ink: Color,
    center: bool,
) {
    let mut short = String::new();
    let (display, measured) = fitted_label(r, text, size, weight, &mut short);
    if display.is_empty() {
        return;
    }
    let x = if center {
        r.x + (r.width - measured.width).max(0.) * 0.5
    } else {
        r.x
    };
    c.push_clip(r);
    c.draw_text(
        display,
        Point::new(x, r.center().y - measured.height * 0.5),
        size,
        weight,
        ink,
    );
    c.pop_clip();
}

// Match decorations must use the same visible graphemes as the painted text.
fn fitted_label<'a>(
    r: Rect,
    text: &'a str,
    size: f32,
    weight: FontWeight,
    short: &'a mut String,
) -> (&'a str, crate::Size) {
    let mut measured = font::measure_text(text, size, weight);
    // A paragraph may leave its lines this much wider than their box. They are whole all the same.
    let hair = crate::text::layout::HAIR + f32::EPSILON * r.right().abs();
    let display = if measured.width > r.width + hair {
        let mut start = 0;
        let mut end = text.len();
        while start < end {
            let boundary = crate::text::clamp_to_grapheme_boundary(text, start + (end - start) / 2);
            let next = crate::text::next_grapheme(text, boundary);
            short.clear();
            short.push_str(&text[..next]);
            short.push('…');
            if font::measure_text(short, size, weight).width <= r.width {
                start = next;
            } else {
                end = boundary;
            }
        }
        short.clear();
        short.push_str(text[..start].trim_end());
        short.push('…');
        measured = font::measure_text(short, size, weight);
        if measured.width > r.width {
            return ("", measured);
        }
        short.as_str()
    } else {
        text
    };
    (display, measured)
}

/// Draws line `line` of `words` in `row` with an ellipsis, because more lines follow it that are
/// not shown.
fn cut_line(c: &mut Canvas<'_>, row: Rect, words: &TextLayout, line: usize, ink: Color) {
    let (size, weight) = (words.font_size, words.weight);
    let text = format!("{}\u{2026}", words.line_text(line).trim_end());
    let side = words.line_direction(line);
    paragraph_line(c, row, &text, size, weight, ink, side);
}

/// Like [`line_label`] for a line cut out of a paragraph that starts from `side`.
fn paragraph_line(
    c: &mut Canvas<'_>,
    mut row: Rect,
    text: &str,
    size: f32,
    weight: FontWeight,
    ink: Color,
    side: Direction,
) {
    if !side.is_rtl() && !bidi::has_rtl(text) {
        return line_label(c, row, text, size, weight, ink, false);
    }
    let text = bidi::on_side(&display_text(text), side);
    if side.is_rtl() {
        let wide = font::measure_text(&text, size, weight).width;
        row.x += (row.width - wide).max(0.);
    }
    label_line(c, row, &text, size, weight, ink, false);
}

/// Whether a hosted widget took an accessibility action. A wrapper offers the action to its
/// children in turn and stops at the first that did.
fn claimed(response: &crate::EventResponse) -> bool {
    response.handled || response.needs_repaint || response.request_focus
}

// Contiguous desktop rows still need separation for touch.
fn row_gap(ctx: &UiContext<'_>) -> f32 {
    if ctx.compact {
        ctx.theme.spacing.touch_gap
    } else {
        0.
    }
}

// Space between independently highlighted options and controls.
fn option_gap(ctx: &UiContext<'_>) -> f32 {
    if ctx.compact {
        ctx.theme.spacing.touch_gap
    } else {
        ctx.theme.spacing.s1
    }
}

fn copy_size(ctx: &UiContext<'_>) -> f32 {
    if ctx.compact {
        ctx.theme.type_scale.copy_lg
    } else {
        ctx.theme.type_scale.copy
    }
}

pub mod activity;
pub mod adaptive_panel;
pub mod agenda;
pub mod agent;
pub mod agent_pointer;
pub mod agent_run_model;
pub mod animated;
pub mod animated_image;
pub mod attachment_tray;
pub mod avatar;
pub mod badge;
pub mod balanced_grid;
pub(crate) mod blink;
pub mod busy_rows;
pub mod button;
pub mod card;
pub mod change_review;
pub mod code_block;
pub mod code_editor;
pub(crate) mod code_surface;
pub mod color_picker;
pub mod combo_box;
pub mod commit_graph;
pub mod completion;
pub mod component;
pub mod composer;
pub mod conflict_choices;
pub mod containers;
pub mod context_menu;
pub mod control_bar;
pub mod craft;
pub mod data_panel;
pub mod data_viz;
pub mod date_picker;
pub mod day_segments;
pub mod dialog;
pub mod diff_view;
pub mod document_frame;
pub mod drag_area;
pub mod drag_list;
pub mod drag_targets;
pub mod email;
pub mod event_month;
pub mod fields;
pub mod studio;
pub use studio::*;
pub mod figures;
pub mod glance;
pub use glance::*;
pub mod scenes;
pub use scenes::*;
pub mod desks;
pub mod file_browser;
pub mod file_collection;
pub mod file_preview;
pub mod form_row;
pub mod format_bar;
pub mod group_selection;
pub mod guides;
pub mod icon;
pub mod image;
mod kept;
pub mod key_scope;
pub mod lazy;
pub mod list;
pub mod live_note;
pub mod log_view;
pub mod markdown;
pub use desks::*;
pub mod matrix_view;
mod media_player;
pub mod menu;
pub mod message_bubble;
mod message_controls;
pub mod message_envelope;
pub mod model_picker;
pub mod mouse_area;
pub mod nav_strip;
pub mod navigation;
pub mod navigation_tree;
pub mod operation_row;
pub mod page_columns;
pub mod pane_grid;
pub mod parts;
mod pdf_view;
pub mod phone;
pub mod pick_list;
pub mod picture_block;
pub mod popover;
pub mod qr_code;
pub(crate) mod rail;
pub mod reaction_strip;
pub mod reading_position;
pub mod reveal_actions;
pub mod rich_editor;
pub mod rich_text;
pub mod row_positions;
pub mod rule;
pub mod scrollable;
pub mod search_field;
pub mod segmented;
pub mod sensor;
pub mod slider;
pub mod svg;
pub mod symbol_grid;
pub mod table;
pub mod tabs;
pub mod terminal;
pub mod text;
pub mod text_editor;
pub mod textbox;
pub mod theme_selector;
pub mod theme_tile;
pub mod themer;
pub mod thread_sidebar;
pub mod time_field;
pub mod time_gesture;
pub mod time_grid;
pub mod title_bar;
pub mod toggle;
pub mod tooltip;
pub mod transition;
mod type_ahead;
pub mod vertical_slider;
pub mod virtual_list;
pub mod voice;
pub mod widget_list;
mod window_root;

pub use activity::{
    ActivityRail, ActivityState, ActivityStep, AgentCard, ProgressRing, StatusDot, StatusPill,
};
pub use adaptive_panel::AdaptivePanel;
pub use agenda::{Agenda, AgendaAction, Availability, Meeting, Rsvp};
pub use agent::quota_window::{QuotaWindow, ResetState};
pub use agent::workbench::{
    AnswerState, AnswerVote, CatalogTool, CompareEvent, ComparedAnswer, ComputerStep,
    ComputerSteps, ComputerStepsEvent, ContextMap, ContextPart, CostEvent, CostMeter, CostOutlook,
    EvalBoard, EvalCase, EvalEvent, EvalScore, Handoff, HandoffAgent, HandoffCard, HandoffGraph,
    HandoffRequest, HandoffState, ImageGeneration, ImageGenerationEvent, ImageGenerationState,
    MemoryEntry, MemoryEvent, MemoryList, Passage, PassageUse, PromptTemplate, PromptVariable,
    ResponseCompare, RetrievalEvent, RetrievalView, ScoreChange, ScoredToken, StepAction,
    TokenEvent, TokenView, ToolCatalog, ToolCatalogEvent, ToolEffect, ToolPermission, ToolSpan,
    ToolWaterfall, UsageStream, UsageTurn, VariableKind, VoiceTurn, VoiceTurns,
};
pub use agent::{
    ActivityIndicator, AgentAvatar, AgentRuns, AgentRunsVariant, ArtifactAction, ArtifactCard,
    ArtifactKind, ChainOfThought, ChainStep, Checkpoint, Citation, Confirmation, ConfirmationState,
    ContextUsage, Conversation, Decision, EffortLevel, FileChange, FileNode, FileTree,
    IndicatorSize, IndicatorStyle, InlineCitation, Message, MessageAction, MessageActionEvent,
    MessageActions, MessageRole, ModelOption, ModelSelector, Orb, OrbSize, OrbState, OrbStyle,
    OrbTint, Plan, PlanStep, PromptInput, Queue, QueueItem, QueueMove, QueueSection, Rating,
    Reasoning, ReasoningEffort, RiskLevel, SecureInput, Sources, StackFrame, StackTrace,
    StatusFilter, StreamingText, Subagent, Submission, Suggestions, TalkMode, TaskItem, TaskList,
    TestCase, TestFailure, TestResults, TestStatus, TestSuite, TextResponse, ThinkingKind,
    ThinkingState, ToolCall, ToolState, UsageLevel, VoiceCaption, VoiceEvent, VoiceSession,
};
pub use agent::{ModelChoice, ModelGroup};
// Characters and reactions.
pub use agent::{
    Celebration, Companion, CompanionBubble, CompanionCrew, CompanionPeek, CompanionSize,
    CompanionState, CrewEvent, CrewMember, HandOff, MoodMeter, MoodReason, MoodScale, Reaction,
    ReactionBurst, ReactionChange, ReactionCount, ReactionPicker, Species,
};
pub use agent_pointer::{AgentPointer, DesktopView, PointerStyle};
pub use agent_run_model::{AgentRun, AgentRunAction, AgentRunStatus, AgentRunStep, AgentRunsDemo};
pub use animated::{Collapse, Crossfade, Fade, Slide, SlideDirection};
pub use animated_image::AnimatedImage;
pub use attachment_tray::{
    AttachmentAction, AttachmentEvent, AttachmentItem, AttachmentTray, file_size,
};
pub use avatar::{Avatar, AvatarPair, AvatarSize, AvatarStatus, avatar_initials, avatar_tint};
pub use badge::{Badge, Chip, Dot, EmptyState, Notice, Tone};
pub use balanced_grid::BalancedGrid;
mod action_strip;
pub use crate::diagram::DiagramEditor;
pub use crate::diff::DiffPosition;
pub use action_strip::ActionStrip;
pub use busy_rows::{BusyRow, BusyRows, BusyStatus};
pub use button::{Button, ButtonSize, ButtonVariant};
pub use card::{Card, CardVariant, Tile, TileStrip};
pub use change_review::{ChangeReview, ChangeReviewEvent, ReviewFile, ReviewLine};
pub use code_block::CodeBlock;
pub use code_editor::CodeEditor;
pub use color_picker::{ColorPicker, hsb_to_rgb, is_valid_hex, rgb_to_hsb, step_hue, step_shade};
pub use combo_box::ComboBox;
pub use commit_graph::CommitGraph;
pub use completion::{Completion, CompletionEditor, CompletionIntent, CompletionItem};
pub use component::Component;
pub use composer::{Composer, ComposerAction, ComposerSetting, ComposerStyle};
pub use conflict_choices::{ConflictChoices, ConflictPart, ConflictSide};
pub use containers::{Column, Container, Grid, Pages, Responsive, Row, Stack, WrapRow};
pub use context_menu::{ContextMenu, MenuBar};
pub use control_bar::{ControlAction, ControlBar, ControlState};
pub use data_panel::DataPanel;
pub use data_viz::{
    Bars, DualRing, Heatmap, Meter, MeterPart, RingGauge, Skeleton, SkeletonText, Sparkline,
    StatTile, Timeline, TimelineEvent, UptimeStatus, UptimeStrip, load_tone,
};
pub use date_picker::{Calendar, DatePicker, SimpleDate};
pub use day_segments::{DaySegment, Lane, SegmentError, SegmentState, arrange_day};
pub use dialog::{
    Dialog, DialogResult, DialogSize, Overlay, OverlayTone, PromptCard, Sheet, SheetSide,
};
pub use diff_view::DiffView;
pub use document_frame::{DocumentFrame, DocumentInput};
pub use drag_area::DragArea;
pub use drag_list::{DragItem, DragList, DropZone};
pub use drag_targets::{DragTarget, DragTargets};
pub use email::{EmailAction, EmailView};
pub use event_month::{EventMonth, MonthAction};
pub use file_browser::{BrowserEntry, BrowserRequest, FileBrowser};
pub use file_collection::{FileCollection, FileItem, FileLayout, FileTarget};
pub use file_preview::{FileContent, FilePreview, ImageMode, ImageViewport};
pub use form_row::FormRow;
pub use format_bar::{FormatBar, FormatCommand, FormattedEditor};
pub use group_selection::{GroupRow, GroupSelection};
pub use icon::{Icon, IconButton, IconButtonSize, IconButtonVariant, IconName, draw_icon};
pub use image::{ContentFit, Image};
pub use kept::Kept;
pub use key_scope::KeyScope;
pub use lazy::Lazy;
pub use list::suggestion_list::{Suggestion, SuggestionGroup, SuggestionList};
pub use list::{ActionList, List, ListAction, ListRow, ListRowItem, ListVariant};
pub use live_note::{LiveNote, NoteMode};
pub use log_view::{LogAction, LogRecord, LogView};
pub use markdown::MarkdownView;
pub use matrix_view::MatrixView;
pub use media_player::{MediaPlayer, MediaPlayerEvent};
pub use menu::{Menu, MenuButton, MenuItem};
pub use message_bubble::{BubbleGroup, BubbleSide, MessageBubble};
pub use message_envelope::{DeliveryField, EnvelopeEvent, MessageEnvelope};
pub use model_picker::{AccountStep, ModelAccount, ModelPicker, ModelRoute, ModelSelection};
pub use mouse_area::{Hover, MouseAction, MouseArea, Opaque};
pub use nav_strip::{NavIntent, NavItem, NavStrip};
pub use navigation::{
    Details, Eyebrow, KeyValue, KeyValueItem, PageHeader, SectionTitle, SplitView, Toolbar,
};
pub use navigation_tree::{NavigationEvent, NavigationNode, NavigationTree};
pub use operation_row::{OperationRow, OperationState};
pub use page_columns::{PageColumn, PageColumns};
pub use pane_grid::PaneGrid;
pub use pdf_view::{
    PdfMark, PdfSearchHit, PdfSearchProgress, PdfSearchSession, PdfSelection, PdfView,
    PdfViewEvent, PdfVisibleHit, PdfZoom,
};
pub use phone::{
    BarKey, KeyBar, PageStack, Pager, PullToRefresh, SwipeAction, SwipeActions, SwipeSide,
    SwipeTone, TabBar, TabBarItem,
};
pub use pick_list::PickList;
pub use picture_block::{ImageState, PictureAction, PictureBlock, PictureToken};
pub use popover::Popover;
pub use qr_code::{DataTooLong, ErrorCorrection, QrCode};
pub use reaction_strip::{ReactionItem, ReactionStrip};
pub use reading_position::ReadingPosition;
pub use reveal_actions::{ActionPlacement, RevealActions};
pub use rich_editor::{Mention, RichTextEditor};
pub use rich_text::{Highlight, HighlightKind, RichText, TextSpan};
pub use row_positions::{RowAlign, RowAnchor, RowPositions};
pub use rule::{Rule, Space};
pub use scrollable::Scrollable;
pub use search_field::SearchField;
pub use segmented::{SegmentOption, SegmentedControl};
pub use sensor::{Observation, Sensor};
pub use slider::{ProgressBar, ProgressTone, Slider};
pub use svg::{Svg, SvgTint};
pub use symbol_grid::{SymbolGrid, SymbolItem};
pub use table::{
    ColumnAlign, SortDirection, Table, TableColumn, TableRow, TableSort, next_table_sort,
};
pub use tabs::{DocumentTab, DocumentTabs, TabItem, Tabs, TabsVariant};
pub use terminal::{Terminal, TerminalShell};
pub use text::Text;
pub use text_editor::TextEditor;
pub use textbox::{EditError, TextBox};
pub use theme_selector::ThemeSelector;
pub use theme_tile::{ThemeTile, ThemeTileAction};
pub use themer::Themer;
pub use thread_sidebar::{ThreadEntry, ThreadGroup, ThreadSidebar};
pub use time_field::TimeField;
pub use time_gesture::{ScheduleIntent, TimeGesture};
pub use time_grid::{GridHit, TimeGrid, TimeSlot};
pub use title_bar::TitleBar;
pub use toggle::{Checkbox, Radio, Switch};
pub use tooltip::Tooltip;
pub use transition::Transition;
pub use vertical_slider::VerticalSlider;
pub use virtual_list::VirtualList;
pub use widget_list::WidgetList;
pub use window_root::WindowRoot;
// Sound made visible.
pub use fields::{
    CodeInput, CommandDial, DateRange, DateRangePicker, DialItem, NumberField, PathSlider,
    PullLever, RangeSlider, StarRating, TagInput,
};
pub use fields::{IdentityToken, recipient_tokens};
pub use figures::{
    ActivityCalendar, AnimatedNumber, BarChart, BarDirection, Gauge, GaugeZone, GlowFrame,
    NumberSize, SeriesChart, SeriesState, ZoneTone,
};
pub use guides::{
    CompareSlider, GuidedTour, KanbanBoard, KanbanCard, KanbanColumn, KanbanMove, Step, Stepper,
    Toast, ToastEvent, ToastPlace, ToastStack, TourEnd, TourStep,
};
pub use voice::{
    CaptionWord, LiveCaptions, RecordButton, RecordEvent, RecordMode, SoundTrack, SoundTrackEvent,
    Waveform, WaveformStyle,
};

pub mod scene3d;
pub use scene3d::*;
