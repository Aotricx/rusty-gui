//! A small, closed vocabulary of ordinary widgets for panels supplied as data.
use super::{
    Badge, Button, ButtonVariant, CodeBlock, Column, Container, FormRow, Grid, ImageState,
    ImageViewport, List, ListRowItem, PickList, PictureBlock, ProgressBar, SectionTitle,
    SecureInput, Svg, SvgTint, Switch, Table, TableColumn, TableRow, TagInput, Text, TextBox,
    TextEditor, Tone, WrapRow,
};
use crate::{
    Insets, Shared, Size, SvgDocument, TextKind, Theme, Widget, WidgetId,
    ipc::{JsonValue as Value, parse_json},
    layout_engine::{Alignment, Length, Sizing},
    markdown::Language,
    scene::ImageData,
    shared,
    untrusted::{display_host, display_text},
};
use std::{collections::BTreeMap, sync::Arc};

type View = Box<dyn Widget>;
type Values = BTreeMap<String, Value>;

enum Control {
    Input(Shared<TextBox>, TextKind),
    Multiline(Shared<TextEditor>),
    Secret(Shared<SecureInput>),
    Choice(Shared<PickList>, Vec<String>),
    Toggle(Shared<Switch>),
    Tags(Shared<TagInput>),
    List(Shared<List>, Vec<String>),
    Button(Shared<Button>),
    Link(Shared<Button>, String),
}

struct Part {
    control: Control,
    row: Option<Shared<FormRow<View>>>,
}

/// Handles to native widgets built from a bounded JSON array. An application embeds
/// the returned column and asks for [Self::take_action] after input. Identifiers
/// and field values are untrusted data. Keep privileged controls outside the column
/// and never interpret a returned identifier as a command or an address.
#[derive(Default)]
pub struct DataPanel {
    parts: BTreeMap<String, Part>,
    skipped: usize,
}

impl DataPanel {
    /// Read a description, using only images explicitly provided for this panel.
    /// Each node has a `type`. Use `grid` or `column` with `children`, or `text`,
    /// `heading`, `picture` (a local `key` and optional `caption`) and `svg` (inline `source`) with a
    /// `label`. A `badge` takes a `tone` (info, success, warning or danger).
    /// A `progress` value is a fraction from zero to one. A `table` has `columns`
    /// and rectangular `rows` of strings. A `code` part takes `source` and an
    /// optional `language` tag. Buttons accept `style` (main, plain, quiet,
    /// danger) and `disabled`. A `link` displays its full web `url` and
    /// reports it separately through [Self::take_link].
    /// Controls also require a unique `id`. Supported controls are
    /// `button`, `list` and `choice` (both with string `items`), `input`, `multiline` (grows with its text), `number`,
    /// `switch`, `secret` and `tags`. Saved values override initial `value` fields.
    /// Secrets start empty, ignore defaults and are excluded from [Self::values].
    ///
    /// Up to 64 KiB, 128 nodes, four nested groups and 128 entries per list.
    /// The host supplies its own saved values and bounds those separately.
    /// Invalid parts are omitted and a visible warning accompanies the column.
    #[must_use]
    pub fn read(
        source: &str,
        theme: &Theme,
        pictures: &BTreeMap<String, Arc<ImageData>>,
        saved: &BTreeMap<String, Value>,
    ) -> (Self, Column) {
        let mut panel = Self::default();
        let view = panel.reread(source, theme, pictures, saved);
        (panel, view)
    }

    /// Replace the column for the same panel. Matching IDs and field types
    /// keep their edits. Selections follow the item text if the items move.
    /// Use [Self::read] instead when changing owners or discarding edits.
    #[must_use]
    pub fn reread(
        &mut self,
        source: &str,
        theme: &Theme,
        pictures: &BTreeMap<String, Arc<ImageData>>,
        saved: &BTreeMap<String, Value>,
    ) -> Column {
        self.build(
            source,
            theme,
            &|key| pictures.get(key).cloned().map(ImageState::Ready),
            saved,
        )
    }

    /// As [Self::reread], with pending and failed pictures. The map is the
    /// host's allowlist. The host owns retries and supplies the next state.
    /// Ready pictures toggle between fit and actual pixels on press.
    #[must_use]
    pub fn reread_with_states(
        &mut self,
        source: &str,
        theme: &Theme,
        pictures: &BTreeMap<String, ImageState>,
        saved: &BTreeMap<String, Value>,
    ) -> Column {
        self.build(
            source,
            theme,
            &|key| {
                Some(match pictures.get(key)? {
                    ImageState::Ready(data) => ImageState::Ready(data.clone()),
                    ImageState::Loading => ImageState::Loading,
                    ImageState::Retryable | ImageState::Unavailable => ImageState::Unavailable,
                })
            },
            saved,
        )
    }

    fn build(
        &mut self,
        source: &str,
        theme: &Theme,
        pictures: &dyn Fn(&str) -> Option<ImageState>,
        saved: &Values,
    ) -> Column {
        let mut panel = Self::default();
        let mut column = Column::new().with_gap(theme.spacing.s3);
        let json = (source.len() <= 64 * 1024)
            .then(|| parse_json(source).ok())
            .flatten();
        let mut reader = Reader {
            panel: &mut panel,
            previous: &self.parts,
            theme,
            pictures,
            saved,
            left: 128,
        };
        if let Some(nodes) = json
            .as_ref()
            .and_then(Value::as_array)
            .filter(|v| !v.is_empty())
        {
            for child in reader.children(nodes, 0) {
                column = column.push_sized(child, fill());
            }
        } else {
            panel.skipped += 1;
        }
        if panel.skipped > 0 {
            column = column.push_sized(
                Text::new("Some parts could not be displayed.").tone(Tone::Warning),
                fill(),
            );
        }
        *self = panel;
        column
    }

    /// How many parts could not be shown. An unreadable panel counts as one.
    #[must_use]
    pub fn skipped(&self) -> usize {
        self.skipped
    }

    /// Consume a button press or list activation. Read the chosen index with [Self::values].
    pub fn take_action(&mut self) -> Option<String> {
        for (id, part) in &self.parts {
            let pressed = match &part.control {
                Control::Button(b) => b.borrow_mut().was_clicked(),
                Control::List(list, _) => list.borrow_mut().was_activated(),
                _ => false,
            };
            if pressed {
                return Some(id.clone());
            }
        }
        None
    }

    /// Consume a request to visit a displayed web address. The host must
    /// decide whether to offer it and ask the person before opening it.
    pub fn take_link(&mut self) -> Option<String> {
        self.parts.values().find_map(|part| match &part.control {
            Control::Link(button, url) if button.borrow_mut().was_clicked() => Some(url.clone()),
            _ => None,
        })
    }

    /// Pass one nonempty secret directly to the host and clear the field.
    /// Only call after validation, for a field the host expects. Returns false
    /// for a missing, empty or ordinary field. Never log the borrowed text.
    pub fn consume_secret(&self, id: &str, receive: impl FnOnce(&str)) -> bool {
        let Some(Control::Secret(field)) = self.parts.get(id).map(|part| &part.control) else {
            return false;
        };
        let mut field = field.borrow_mut();
        if field.is_empty() {
            return false;
        }
        receive(field.value());
        field.clear();
        true
    }

    /// Collect the form, committing unfinished tags. Numbers stay strings for
    /// validation. Choices and lists use zero-based indices, or null if unset.
    #[must_use]
    pub fn values(&self) -> BTreeMap<String, Value> {
        let index = |i: Option<usize>| i.map_or(Value::Null, |n| Value::Number(n as f64));
        let mut result = BTreeMap::new();
        for (id, part) in &self.parts {
            let value = match &part.control {
                Control::Button(_) | Control::Link(..) | Control::Secret(_) => continue,
                Control::Multiline(input) => Value::String(input.borrow().value().to_owned()),
                Control::Input(input, _) => Value::String(input.borrow().value().to_owned()),
                Control::Choice(pick, _) => index(pick.borrow().selected()),
                Control::List(list, _) => index(list.borrow().selected_index()),
                Control::Toggle(toggle) => Value::Bool(toggle.borrow().is_checked()),
                Control::Tags(tags) => {
                    let mut tags = tags.borrow_mut();
                    tags.commit_draft();
                    Value::Array(tags.tags().map(|t| Value::String(t.to_owned())).collect())
                }
            };
            result.insert(id.clone(), value);
        }
        result
    }

    /// Set or clear a form error and return the field to focus, if present.
    pub fn set_error(&self, id: &str, message: &str) -> Option<WidgetId> {
        let row = self.parts.get(id)?.row.as_ref()?;
        row.borrow_mut().set_error(message);
        Some(row.id())
    }
}

fn fill() -> Sizing {
    Sizing::shrink().with_width(Length::Fill)
}

fn strings(value: &Value, saved: bool) -> Option<Vec<String>> {
    let items = value.as_array()?;
    if !saved && items.len() > 128 {
        return None;
    }
    items
        .iter()
        .map(|v| Some(display_text(v.as_str()?).into_owned()))
        .collect()
}

struct Reader<'a> {
    panel: &'a mut DataPanel,
    previous: &'a BTreeMap<String, Part>,
    theme: &'a Theme,
    pictures: &'a dyn Fn(&str) -> Option<ImageState>,
    saved: &'a Values,
    left: usize,
}

impl Reader<'_> {
    fn children(&mut self, nodes: &[Value], depth: usize) -> Vec<View> {
        let mut views = Vec::new();
        for (i, node) in nodes.iter().enumerate() {
            if self.left == 0 {
                self.panel.skipped += nodes.len() - i;
                break;
            }
            self.left -= 1;
            if let Some(view) = self.node(node, depth) {
                views.push(view);
            } else {
                self.panel.skipped += 1;
            }
        }
        views
    }

    fn node(&mut self, node: &Value, depth: usize) -> Option<View> {
        let string = |key: &str| node.get(key)?.as_str().filter(|s| !s.trim().is_empty());
        let kind = string("type")?;
        let s = self.theme.spacing;
        if matches!(kind, "grid" | "column") {
            if depth >= 4 {
                return None;
            }
            let nodes = node.get("children")?.as_array().filter(|v| !v.is_empty())?;
            let children = self.children(nodes, depth + 1);
            if children.is_empty() {
                return None;
            }
            if kind == "grid" {
                // Two illustrations fit together on a phone. A labelled field needs more room.
                let images = nodes.iter().all(|v| {
                    matches!(
                        v.get("type").and_then(Value::as_str),
                        Some("picture" | "svg")
                    )
                });
                let width = if images { s.s8 * 4. } else { s.s8 * 6. };
                let mut grid = Grid::fitting(width).with_gap(s.s3);
                for child in children {
                    grid = grid.push(child);
                }
                return Some(Box::new(grid));
            }
            let mut column = Column::new().with_gap(s.s3);
            for child in children {
                column = column.push_sized(child, fill());
            }
            return Some(Box::new(column));
        }
        let label = display_text(string("label")?).into_owned();
        match kind {
            "heading" => return Some(Box::new(SectionTitle::new(label))),
            "text" => return Some(Box::new(Text::new(label))),
            "badge" => {
                let tone = match string("tone")? {
                    "info" => Tone::Info,
                    "success" => Tone::Success,
                    "warning" => Tone::Warning,
                    "danger" => Tone::Danger,
                    _ => return None,
                };
                return Some(Box::new(
                    WrapRow::new().push(Badge::new(label).with_tone(tone)),
                ));
            }
            "progress" => {
                let value = node
                    .get("value")?
                    .as_f64()
                    .filter(|v| (0.0..=1.0).contains(v))?;
                let bar = ProgressBar::new(value as f32, 1.).with_label(&label);
                return Some(Box::new(
                    Column::new()
                        .with_gap(s.s1)
                        .push_sized(Text::new(format!("{label} · {:.0}%", value * 100.)), fill())
                        .push_sized(bar, fill()),
                ));
            }
            "code" => {
                let language = Language::from_tag(string("language").unwrap_or_default());
                let code = CodeBlock::new(language, display_text(string("source")?));
                return Some(Box::new(
                    Column::new()
                        .with_gap(s.s2)
                        .push_sized(Text::new(label), fill())
                        .push_sized(code, fill()),
                ));
            }
            "table" => {
                let headers = strings(node.get("columns")?, false)?;
                if headers.is_empty() || headers.iter().any(|s| s.trim().is_empty()) {
                    return None;
                }
                let input = node
                    .get("rows")?
                    .as_array()
                    .filter(|rows| rows.len() <= 128)?;
                let mut rows = Vec::with_capacity(input.len());
                for (i, row) in input.iter().enumerate() {
                    let cells = strings(row, false)?;
                    if cells.len() != headers.len() {
                        return None;
                    }
                    rows.push(TableRow::new(i.to_string(), cells));
                }
                let columns = headers
                    .into_iter()
                    .enumerate()
                    .map(|(i, name)| TableColumn::new(i.to_string(), name))
                    .collect();
                return Some(Box::new(Table::new(columns, rows).with_label(label)));
            }
            "picture" => {
                let key = string("key")?;
                let mut column = Column::new().with_gap(s.s1).with_align(Alignment::Center);
                column = match (self.pictures)(key)? {
                    ImageState::Ready(data) if !data.is_empty() => column.push_sized(
                        ImageViewport::new(data).with_alt(label),
                        fill().with_height(Length::Fixed(s.s8 * 4.)),
                    ),
                    state => {
                        let mut picture = PictureBlock::new(key, label);
                        picture.set_state(picture.token(), state);
                        column.push_sized(picture, fill())
                    }
                };
                if let Some(caption) = node.get("caption") {
                    column =
                        column.push(Text::new(display_text(caption.as_str()?)).tone(Tone::Neutral));
                }
                return Some(Box::new(column));
            }
            "svg" => {
                let doc = SvgDocument::parse(string("source")?).ok()?;
                return Some(Box::new(
                    Svg::new(Arc::new(doc), label)
                        .with_tint(SvgTint::Info)
                        .with_size(Size::new(s.s8 * 8., s.s8 * 4.)),
                ));
            }
            _ => {}
        }
        let id = string("id")?;
        if self.panel.parts.contains_key(id) {
            return None;
        }
        let previous = self.previous.get(id).map(|part| &part.control);
        let value = self.saved.get(id).or_else(|| node.get("value"));
        let (control, view): (Control, View) = match kind {
            "button" | "link" => {
                let disabled = match node.get("disabled") {
                    Some(v) => v.as_bool()?,
                    None => false,
                };
                if kind == "link" {
                    let url = string("url")?;
                    display_host(url)?;
                    let button = shared(
                        Button::new(&label)
                            .with_variant(ButtonVariant::Ghost)
                            .with_disabled(disabled),
                    );
                    let view = Column::new()
                        .with_gap(s.s1)
                        .push_sized(Text::new(display_text(url)), fill())
                        .push_sized(button.clone(), fill());
                    (Control::Link(button, url.to_owned()), Box::new(view))
                } else {
                    let variant = match node.get("style") {
                        None => ButtonVariant::Secondary,
                        Some(style) => match style.as_str()? {
                            "main" => ButtonVariant::Primary,
                            "plain" => ButtonVariant::Secondary,
                            "quiet" => ButtonVariant::Ghost,
                            "danger" => ButtonVariant::Danger,
                            _ => return None,
                        },
                    };
                    let b = shared(
                        Button::new(&label)
                            .with_variant(variant)
                            .with_disabled(disabled),
                    );
                    (Control::Button(b.clone()), Box::new(b))
                }
            }
            "input" | "multiline" | "number" => {
                let text = match value {
                    Some(v) => display_text(v.as_str()?).into_owned(),
                    None => String::new(),
                };
                if kind == "multiline" {
                    let editor = match previous {
                        Some(Control::Multiline(editor)) => editor.clone(),
                        _ => shared(TextEditor::new().with_value(text).with_frameless(true)),
                    };
                    let view = Container::new(editor.clone())
                        .with_surface()
                        .with_padding(Insets::symmetric(s.s3, s.s2));
                    (Control::Multiline(editor), Box::new(view))
                } else {
                    let input_kind = if kind == "number" {
                        TextKind::Number
                    } else {
                        TextKind::Plain
                    };
                    let input = match previous {
                        Some(Control::Input(input, k)) if *k == input_kind => input.clone(),
                        _ => shared(TextBox::new().with_value(text).with_kind(input_kind)),
                    };
                    (Control::Input(input.clone(), input_kind), Box::new(input))
                }
            }
            "choice" | "list" => {
                let items = strings(node.get("items")?, false)?;
                if items.is_empty() || items.iter().any(|s| s.trim().is_empty()) {
                    return None;
                }
                let index = match value {
                    None | Some(Value::Null) => None,
                    Some(v) => Some(
                        usize::try_from(v.as_i64()?)
                            .ok()
                            .filter(|i| *i < items.len())?,
                    ),
                };
                let selected = match (kind, previous) {
                    ("list", Some(Control::List(list, old))) => {
                        list.borrow().selected_index().and_then(|i| old.get(i))
                    }
                    ("choice", Some(Control::Choice(pick, old))) => {
                        pick.borrow().selected().and_then(|i| old.get(i))
                    }
                    _ => None,
                };
                let index = selected
                    .and_then(|item| items.iter().position(|i| i == item))
                    .or(index);
                if kind == "list" {
                    let mut list = List::new(
                        items
                            .iter()
                            .enumerate()
                            .map(|(i, item)| ListRowItem::new(i.to_string(), item))
                            .collect(),
                    )
                    .with_label(&label);
                    if let Some(i) = index {
                        list.set_selected_id(Some(&i.to_string()));
                    }
                    let list = shared(list);
                    (Control::List(list.clone(), items), Box::new(list))
                } else {
                    let mut pick = PickList::new(items.clone());
                    if let Some(i) = index {
                        pick.set_selected(i);
                    }
                    let pick = shared(pick);
                    (Control::Choice(pick.clone(), items), Box::new(pick))
                }
            }
            "secret" => {
                let mut field = SecureInput::new(&label);
                if let Some(Control::Secret(previous)) = previous {
                    let mut old = previous.borrow_mut();
                    field.set_value(old.value());
                    old.clear();
                }
                let field = shared(field);
                (Control::Secret(field.clone()), Box::new(field))
            }
            "switch" => {
                let checked = match value {
                    Some(v) => v.as_bool()?,
                    None => false,
                };
                let toggle = match previous {
                    Some(Control::Toggle(toggle)) => toggle.clone(),
                    _ => shared(Switch::new("").with_checked(checked)),
                };
                (Control::Toggle(toggle.clone()), Box::new(toggle))
            }
            "tags" => {
                let initial = match value {
                    Some(v) => strings(v, self.saved.contains_key(id))?,
                    None => vec![],
                };
                let tags = match previous {
                    Some(Control::Tags(tags)) => tags.clone(),
                    _ => shared(TagInput::new(initial)),
                };
                (Control::Tags(tags.clone()), Box::new(tags))
            }
            _ => return None,
        };
        let (view, row): (View, _) = if matches!(kind, "button" | "link" | "list") {
            (view, None)
        } else {
            let mut row = FormRow::new(label, view);
            if let Some(hint) = string("hint") {
                row = row.with_description(display_text(hint));
            }
            let row = shared(row);
            (Box::new(row.clone()), Some(row))
        };
        self.panel
            .parts
            .insert(id.to_owned(), Part { control, row });
        Some(view)
    }
}
