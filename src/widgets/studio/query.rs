//! A rule editor with no inner viewport. Groups and conditions are flattened in
//! reading order for Tab traversal, while edits always address the original tree.
mod value;
mod view;
use crate::{
    Button, ButtonVariant, DatePicker, LayerStack, PickList, Rect, Router, SimpleDate, TextBox,
    TextKind, Widget, WidgetId, widgets::agent::common::Doc,
};
use std::{cell::RefCell, rc::Rc};
use value::Words;
pub use value::{QueryField, QueryKind, QueryOp, QueryRule};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Up,
    Down,
    IntoPrevious,
    IntoNext,
    Out,
    Remove,
}
impl Action {
    fn label(self) -> &'static str {
        match self {
            Self::Up => "Move up",
            Self::Down => "Move down",
            Self::Out => "Move out",
            Self::IntoPrevious => "Into group above",
            Self::IntoNext => "Into group below",
            Self::Remove => "Remove",
        }
    }
    fn options(siblings: &[QueryRule], index: usize, depth: usize) -> Vec<Self> {
        let mut actions = Vec::new();
        if index > 0 {
            actions.push(Self::Up);
            if siblings[index - 1].children().is_some() {
                actions.push(Self::IntoPrevious);
            }
        }
        if let Some(next) = siblings.get(index + 1) {
            actions.push(Self::Down);
            if next.children().is_some() {
                actions.push(Self::IntoNext);
            }
        }
        if depth > 1 {
            actions.push(Self::Out);
        }
        actions.push(Self::Remove);
        actions
    }
    // Reparent only to adjacent groups or the parent. A subtree can never contain itself.
    fn apply(self, tree: &mut QueryRule, path: &mut Vec<usize>) -> Option<()> {
        let i = path.pop()?;
        let siblings = tree.at_mut(path)?.children_mut()?;
        let node = siblings.remove(i);
        match self {
            Self::Up | Self::Down => {
                let j = if self == Self::Up { i - 1 } else { i + 1 };
                siblings.insert(j, node);
                path.push(j);
            }
            Self::IntoPrevious | Self::IntoNext => {
                let j = if self == Self::IntoPrevious { i - 1 } else { i };
                let group = siblings[j].children_mut()?;
                let at = if j == i { 0 } else { group.len() };
                group.insert(at, node);
                path.extend([j, at]);
            }
            Self::Out => {
                let parent = path.pop()?;
                tree.at_mut(path)?.children_mut()?.insert(parent + 1, node);
                path.push(parent + 1);
            }
            Self::Remove => {
                if !siblings.is_empty() {
                    path.push(i.min(siblings.len() - 1));
                }
            }
        }
        Some(())
    }
}

enum Input {
    Pick(Box<PickList>),
    Date(Box<DatePicker>),
    Text(Box<TextBox>),
    Button(Button),
}
impl Input {
    fn widget(&self) -> &dyn Widget {
        match self {
            Self::Pick(v) => v.as_ref(),
            Self::Text(v) => v.as_ref(),
            Self::Date(v) => v.as_ref(),
            Self::Button(v) => v,
        }
    }
    fn widget_mut(&mut self) -> &mut dyn Widget {
        match self {
            Self::Pick(v) => v.as_mut(),
            Self::Text(v) => v.as_mut(),
            Self::Date(v) => v.as_mut(),
            Self::Button(v) => v,
        }
    }
    fn draft(&self) -> Option<&str> {
        match self {
            Self::Text(v) => Some(v.value()),
            Self::Date(d) => Some(d.value()),
            _ => None,
        }
    }
    fn open(&self) -> bool {
        match self {
            Self::Pick(v) => v.is_open(),
            Self::Date(v) => v.is_open(),
            _ => false,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    Join,
    Add,
    Field,
    Compare,
    Value,
    Edit,
    Undo,
    Summary,
}
struct Control {
    path: Vec<usize>,
    part: Part,
    input: Input,
    rect: Rect,
    actions: Vec<Action>,
}
impl Control {
    fn new(path: &[usize], part: Part, input: Input) -> Self {
        Self {
            path: path.to_vec(),
            part,
            input,
            rect: Rect::ZERO,
            actions: vec![],
        }
    }
}
fn number(path: &[usize]) -> String {
    path.iter()
        .map(|i| (i + 1).to_string())
        .collect::<Vec<_>>()
        .join(".")
}

/// An editable tree of All and Any groups for filters and conditional forms.
/// Give it its measured height inside the page's single scrolling column.
pub struct QueryBuilder {
    id: WidgetId,
    fields: Vec<QueryField>,
    rule: QueryRule,
    words: Words,
    changed: bool,
    expanded: bool,
    undo: Vec<(QueryRule, Vec<usize>)>,
    typing: Option<Vec<usize>>,
    layers: Rc<RefCell<LayerStack>>,
    controls: Vec<Control>,
    router: Router<usize>,
    doc: Doc,
    bounds: Rect,
}
impl QueryBuilder {
    /// Starts with an empty All group. Empty groups do not match.
    pub fn new(fields: impl IntoIterator<Item = QueryField>) -> Self {
        let mut editor = Self {
            id: WidgetId::next(),
            fields: fields.into_iter().collect(),
            rule: QueryRule::All(vec![]),
            words: |s| s.to_owned(),
            changed: false,
            expanded: false,
            undo: Vec::new(),
            typing: None,
            layers: Rc::default(),
            controls: vec![],
            router: Router::new(),
            doc: Doc::new(),
            bounds: Rect::ZERO,
        };
        editor.rebuild(None);
        editor
    }
    /// Uses the host's shared menu and calendar dismissal stack.
    #[must_use]
    pub fn with_layers(mut self, layers: Rc<RefCell<LayerStack>>) -> Self {
        self.layers = layers;
        self.rebuild(None);
        self
    }
    /// Supplies labels for stock words such as "All", "is", "and" and "Add".
    /// Field names and choices come directly from the schema.
    #[must_use]
    pub fn with_words(mut self, words: fn(&str) -> String) -> Self {
        self.words = words;
        self.rebuild(None);
        self
    }
    /// Loads a saved tree, including conditions referring to missing fields.
    #[must_use]
    pub fn with_value(mut self, rule: QueryRule) -> Self {
        self.set_value(rule);
        self
    }
    /// Loads a rule without registering a user edit. Clears the previous undo history.
    pub fn set_value(&mut self, rule: QueryRule) {
        self.rule = rule;
        self.undo.clear();
        self.expanded = false;
        self.changed = false;
        self.rebuild(None);
    }
    /// Current tree. Clone it to save a draft.
    pub fn value(&self) -> &QueryRule {
        &self.rule
    }
    /// Whether every condition and group can be evaluated.
    pub fn is_valid(&self) -> bool {
        self.rule.is_valid(&self.fields)
    }
    /// True only for a matching record under a complete rule.
    pub fn matches<'a>(&self, get: impl Fn(&str) -> Option<&'a str>) -> bool {
        self.rule.matches(&self.fields, get)
    }
    /// Single-line description with parentheses around nested groups.
    pub fn summary(&self) -> String {
        self.rule
            .explain(&self.fields, self.words)
            .replace(['\n', '\r'], " ")
    }
    /// Reports a user change once, including undo.
    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }
    /// Restores the preceding edit, including an entire removed group.
    pub fn undo(&mut self) -> bool {
        let Some((rule, path)) = self.undo.pop() else {
            return false;
        };
        self.rule = rule;
        self.changed = true;
        self.rebuild(Some((&path, Part::Field)));
        true
    }
    /// Whether a menu or calendar needs the next input event.
    pub fn is_open(&self) -> bool {
        self.controls.iter().any(|c| c.input.open())
    }

    fn summary_label(&self) -> String {
        (self.words)(if self.expanded { "Less" } else { "Full rule" })
    }
    fn rebuild(&mut self, focus: Option<(&[usize], Part)>) {
        self.typing = None;
        let mut controls = Vec::new();
        controls.push(Control::new(
            &[],
            Part::Summary,
            Input::Button(Button::new(self.summary_label()).with_variant(ButtonVariant::Ghost)),
        ));
        controls.push(Control::new(
            &[],
            Part::Undo,
            Input::Button(Button::new((self.words)("Undo")).with_variant(ButtonVariant::Ghost)),
        ));
        self.build(&mut controls, &self.rule, &mut Vec::new(), vec![]);
        self.router = Router::new();
        if let Some((path, part)) = focus {
            self.router.set_focused(
                controls
                    .iter()
                    .position(|c| c.path == path && c.part == part)
                    .or_else(|| {
                        controls
                            .iter()
                            .position(|c| c.path == path && c.part == Part::Join)
                    }),
            );
        }
        self.controls = controls;
    }
    fn build(
        &self,
        out: &mut Vec<Control>,
        rule: &QueryRule,
        path: &mut Vec<usize>,
        actions: Vec<Action>,
    ) {
        let tr = self.words;
        let n = number(path);
        let mut pick =
            |part, items: Vec<String>, selected: Option<usize>, label: &str, placeholder: &str| {
                let mut list = PickList::new(items)
                    .with_layers(self.layers.clone())
                    .with_quiet(matches!(part, Part::Edit | Part::Add))
                    .with_placeholder(tr(placeholder))
                    .with_label(format!("{} {n}", tr(label)).trim_end());
                if let Some(i) = selected {
                    list.set_selected(i);
                }
                out.push(Control::new(path, part, Input::Pick(Box::new(list))));
            };
        if let QueryRule::Condition { field, op, value } = rule {
            let index = self.fields.iter().position(|v| v.id == *field);
            pick(
                Part::Field,
                self.fields.iter().map(|v| v.label.clone()).collect(),
                index,
                "Field",
                "Field",
            );
            if let Some(f) = index.map(|i| &self.fields[i]) {
                pick(
                    Part::Compare,
                    f.ops.iter().map(|v| tr(v.label())).collect(),
                    f.ops.iter().position(|v| v == op),
                    "Comparison",
                    "Compare",
                );
                if !op.unary() {
                    let label = format!("{} · {} {n}", f.label, tr("Value"));
                    let input = match &f.kind {
                        QueryKind::Date => {
                            let mut date = DatePicker::new()
                                .with_label(label)
                                .with_layers(self.layers.clone());
                            if let Some(d) = SimpleDate::parse_iso(value) {
                                date.set_date(d);
                            }
                            Input::Date(Box::new(date))
                        }
                        QueryKind::Text | QueryKind::Number => {
                            let kind = if f.kind == QueryKind::Number {
                                TextKind::Number
                            } else {
                                TextKind::Plain
                            };
                            Input::Text(Box::new(
                                TextBox::new()
                                    .with_label(label)
                                    .with_kind(kind)
                                    .with_placeholder(tr("Value"))
                                    .with_value(value),
                            ))
                        }
                        QueryKind::YesNo | QueryKind::Choice(_) => {
                            let (choices, index) = if let QueryKind::Choice(v) = &f.kind {
                                (v.clone(), v.iter().position(|c| c == value))
                            } else {
                                (
                                    vec![tr("Yes"), tr("No")],
                                    ["true", "false"].iter().position(|&s| s == value),
                                )
                            };
                            let mut list = PickList::new(choices)
                                .with_layers(self.layers.clone())
                                .with_label(label)
                                .with_placeholder(tr("Value"));
                            if let Some(i) = index {
                                list.set_selected(i);
                            }
                            Input::Pick(Box::new(list))
                        }
                    };
                    out.push(Control::new(path, Part::Value, input));
                }
            }
        } else {
            pick(
                Part::Join,
                vec![tr("All"), tr("Any")],
                Some(usize::from(matches!(rule, QueryRule::Any(_)))),
                "Match",
                "Match",
            );
            pick(
                Part::Add,
                vec![tr("Condition"), tr("Group")],
                None,
                "Add to group",
                "Add",
            );
        }
        if !actions.is_empty() {
            let menu = PickList::new(actions.iter().map(|a| tr(a.label())))
                .with_quiet(true)
                .with_label(format!("{} {n}", tr("Edit")))
                .with_placeholder(tr("Edit"))
                .with_layers(self.layers.clone());
            let mut c = Control::new(path, Part::Edit, Input::Pick(Box::new(menu)));
            c.actions = actions;
            out.push(c);
        }
        if let Some(children) = rule.children() {
            for (i, node) in children.iter().enumerate() {
                path.push(i);
                self.build(out, node, path, Action::options(children, i, path.len()));
                path.pop();
            }
        }
    }
}

// The pickers report committed indices. Text and dates also report unfinished
// drafts, so a partly typed replacement immediately stops the filter matching.
impl QueryBuilder {
    fn apply(&mut self, i: usize, index: Option<usize>, draft: Option<String>) -> bool {
        let c = &self.controls[i];
        if c.part == Part::Summary {
            self.expanded = !self.expanded;
            let label = self.summary_label();
            if let Input::Button(b) = &mut self.controls[i].input {
                b.set_label(&label);
            }
            return true;
        }
        if c.part == Part::Undo {
            return self.undo();
        }
        let mut path = c.path.clone();
        let mut focus = c.part;
        let mut next = self.rule.clone();
        let Some(node) = next.at_mut(&path) else {
            return false;
        };
        let at = index.unwrap_or_default();
        match c.part {
            Part::Join => {
                let Some(children) = node.children_mut().map(std::mem::take) else {
                    return false;
                };
                *node = if at == 0 {
                    QueryRule::All(children)
                } else {
                    QueryRule::Any(children)
                };
            }
            Part::Add => {
                let Some(children) = node.children_mut() else {
                    return false;
                };
                path.push(children.len());
                children.push(if at == 0 {
                    QueryRule::test("", QueryOp::Is, "")
                } else {
                    QueryRule::Any(Vec::new())
                });
                focus = Part::Field;
            }
            Part::Edit => {
                if c.actions[at].apply(&mut next, &mut path).is_none() {
                    return false;
                }
                focus = Part::Field;
            }
            Part::Field => {
                let f = &self.fields[at];
                *node = QueryRule::test(&f.id, f.ops.first().copied().unwrap_or(QueryOp::Is), "");
            }
            Part::Compare | Part::Value => {
                let QueryRule::Condition { field, op, value } = node else {
                    return false;
                };
                let Some(f) = self.fields.iter().find(|v| v.id == *field) else {
                    return false;
                };
                if c.part == Part::Compare {
                    *op = f.ops[at];
                    if op.unary() {
                        value.clear();
                    }
                } else if let Some(text) = draft.as_ref() {
                    value.clone_from(text);
                } else {
                    *value = match &f.kind {
                        QueryKind::Choice(v) => v[at].clone(),
                        QueryKind::YesNo => (at == 0).to_string(),
                        _ => return false,
                    };
                }
            }
            Part::Summary | Part::Undo => return false,
        }
        if next == self.rule {
            return false;
        }
        let previous = std::mem::replace(&mut self.rule, next);
        if draft.is_none() || self.typing.as_ref() != Some(&path) {
            self.undo.push((previous, c.path.clone()));
        }
        self.changed = true;
        if draft.is_some() {
            self.typing = Some(path);
        } else {
            self.rebuild(Some((&path, focus)));
        }
        true
    }
}
