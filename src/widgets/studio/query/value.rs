use crate::{SimpleDate, locale, untrusted::display_text};
use QueryOp::*;

/// Determines the available comparisons, editor and record format.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QueryKind {
    /// Case-sensitive text.
    Text,
    /// A finite decimal number.
    Number,
    /// A civil date, stored as YYYY-MM-DD.
    Date,
    /// Allowed strings, with exact matching.
    Choice(Vec<String>),
    /// The strings `true` and `false`.
    YesNo,
}

/// Comparisons available to the field types.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QueryOp {
    /// Equal to the entered value.
    Is,
    /// A present, valid value different from the entered value.
    IsNot,
    /// Text includes the entered substring.
    Contains,
    /// Text begins with the entered prefix.
    StartsWith,
    /// Strictly smaller number.
    Less,
    /// Strictly larger number.
    Greater,
    /// Earlier civil date.
    Before,
    /// Later civil date.
    After,
    /// Absent, empty or entirely whitespace.
    Empty,
    /// Present with non-whitespace content.
    Present,
}
impl QueryOp {
    pub(super) fn label(self) -> &'static str {
        match self {
            Is => "is",
            IsNot => "is not",
            Contains => "contains",
            StartsWith => "starts with",
            Less => "is below",
            Greater => "is above",
            Before => "is before",
            After => "is after",
            Empty => "is empty",
            Present => "is set",
        }
    }
    pub(super) fn unary(self) -> bool {
        matches!(self, Empty | Present)
    }
}

/// One field in the application schema. Store stable IDs independently of visible labels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QueryField {
    pub(super) id: String,
    pub(super) label: String,
    pub(super) kind: QueryKind,
    pub(super) ops: Vec<QueryOp>,
}
impl QueryField {
    /// Creates a field with all comparisons supported by its kind. Use unique nonempty IDs.
    pub fn new(id: impl Into<String>, label: impl Into<String>, kind: QueryKind) -> Self {
        let mut ops = vec![Is, IsNot];
        match kind {
            QueryKind::Text => ops.extend([Contains, StartsWith]),
            QueryKind::Number => ops.extend([Less, Greater]),
            QueryKind::Date => ops.extend([Before, After]),
            _ => {}
        }
        ops.extend([Empty, Present]);
        Self {
            id: id.into(),
            label: label.into(),
            kind,
            ops,
        }
    }
    /// Narrows the comparisons in display order. Unsupported operations are ignored.
    #[must_use]
    pub fn with_comparisons(mut self, allowed: impl IntoIterator<Item = QueryOp>) -> Self {
        let mut ops = Vec::new();
        for op in allowed {
            if self.ops.contains(&op) && !ops.contains(&op) {
                ops.push(op);
            }
        }
        self.ops = ops;
        self
    }
    fn accepts(&self, v: &str) -> bool {
        match &self.kind {
            QueryKind::Text => !v.trim().is_empty(),
            QueryKind::Number => v.parse::<f64>().is_ok_and(f64::is_finite),
            QueryKind::Date => SimpleDate::parse_iso(v).is_some(),
            QueryKind::Choice(options) => options.iter().any(|x| x == v) && !v.trim().is_empty(),
            QueryKind::YesNo => matches!(v, "true" | "false"),
        }
    }
    fn compare(&self, actual: Option<&str>, op: QueryOp, value: &str) -> bool {
        let a = actual.unwrap_or_default();
        if op.unary() {
            return a.trim().is_empty() == (op == Empty);
        }
        if !self.accepts(a) {
            return false;
        }
        if self.kind == QueryKind::Number {
            let (Ok(a), Ok(b)) = (a.parse::<f64>(), value.parse::<f64>()) else {
                return false;
            };
            return match op {
                Is => a == b,
                IsNot => a != b,
                Less => a < b,
                Greater => a > b,
                _ => false,
            };
        }
        match op {
            Is => a == value,
            IsNot => a != value,
            Contains => a.contains(value),
            StartsWith => a.starts_with(value),
            Before => a < value,
            After => a > value,
            _ => false,
        }
    }
}

/// A plain rule to save with the application. Empty groups and incomplete tests are invalid.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QueryRule {
    /// Every child must match.
    All(Vec<Self>),
    /// At least one child must match.
    Any(Vec<Self>),
    /// One test, preserving the saved data even if the schema changes.
    Condition {
        /// Stable application field ID.
        field: String,
        /// Comparison applied to this field.
        op: QueryOp,
        /// Stored operand in the field's record format. Ignored for Empty and Present.
        value: String,
    },
}
pub(super) type Words = fn(&str) -> String;
impl QueryRule {
    /// Creates one comparison.
    pub fn test(field: impl Into<String>, op: QueryOp, value: impl Into<String>) -> Self {
        Self::Condition {
            field: field.into(),
            op,
            value: value.into(),
        }
    }
    pub(super) fn children(&self) -> Option<&[Self]> {
        match self {
            Self::All(v) | Self::Any(v) => Some(v),
            _ => None,
        }
    }
    pub(super) fn children_mut(&mut self) -> Option<&mut Vec<Self>> {
        match self {
            Self::All(v) | Self::Any(v) => Some(v),
            _ => None,
        }
    }
    pub(super) fn at_mut(&mut self, path: &[usize]) -> Option<&mut Self> {
        let mut n = self;
        for &i in path {
            n = n.children_mut()?.get_mut(i)?;
        }
        Some(n)
    }
    pub(super) fn issue(&self, fields: &[QueryField]) -> Option<&'static str> {
        let Self::Condition { field, op, value } = self else {
            return self
                .children()
                .is_some_and(<[_]>::is_empty)
                .then_some("Add a condition");
        };
        if field.is_empty() {
            return Some("Choose a field");
        }
        let Some(f) = fields.iter().find(|f| f.id == *field) else {
            return Some("Missing field");
        };
        if !f.ops.contains(op) {
            return Some("Choose a comparison");
        }
        if op.unary() || f.accepts(value) {
            return None;
        }
        Some(match f.kind {
            QueryKind::Date => "Enter a date",
            QueryKind::Number => "Enter a number",
            QueryKind::Choice(_) | QueryKind::YesNo => "Choose a value",
            QueryKind::Text => "Enter text",
        })
    }
    /// Checks every branch, even in an Any group.
    pub fn is_valid(&self, fields: &[QueryField]) -> bool {
        self.issue(fields).is_none()
            && self
                .children()
                .is_none_or(|v| v.iter().all(|n| n.is_valid(fields)))
    }
    /// Looks up a record by stable field ID. An invalid tree always returns false.
    pub fn matches<'a>(
        &self,
        fields: &[QueryField],
        get: impl Fn(&str) -> Option<&'a str>,
    ) -> bool {
        self.is_valid(fields) && self.evaluate(fields, &get)
    }
    fn evaluate<'a>(&self, fields: &[QueryField], get: &impl Fn(&str) -> Option<&'a str>) -> bool {
        match self {
            Self::All(v) => v.iter().all(|n| n.evaluate(fields, get)),
            Self::Any(v) => v.iter().any(|n| n.evaluate(fields, get)),
            Self::Condition { field, op, value } => fields
                .iter()
                .find(|f| f.id == *field)
                .is_some_and(|f| f.compare(get(field), *op, value)),
        }
    }
    pub(super) fn explain(&self, fields: &[QueryField], words: Words) -> String {
        let issue = self.issue(fields).map(words);
        if let Self::Condition { field, op, value } = self {
            if field.is_empty() {
                return words("Choose a field");
            }
            let f = fields.iter().find(|f| f.id == *field);
            let name = f.map_or(field, |f| &f.label);
            let mut sentence = format!("{} {}", display_text(name), words(op.label()));
            if !op.unary() && !value.is_empty() {
                let shown = match f.map(|f| &f.kind) {
                    Some(QueryKind::Date) => {
                        SimpleDate::parse_iso(value).map(|d| locale::current().date(d))
                    }
                    Some(QueryKind::YesNo) if value == "true" => Some(words("Yes")),
                    Some(QueryKind::YesNo) if value == "false" => Some(words("No")),
                    Some(QueryKind::Text) => Some(format!("“{}”", display_text(value))),
                    _ => None,
                };
                sentence.push(' ');
                sentence.push_str(&shown.unwrap_or_else(|| display_text(value).into_owned()));
            }
            return if let Some(reason) = issue {
                format!("{reason} · {sentence}")
            } else {
                sentence
            };
        }
        if let Some(reason) = issue {
            return reason;
        }
        let join = words(if matches!(self, Self::All(_)) {
            "and"
        } else {
            "or"
        });
        self.children()
            .unwrap_or_default()
            .iter()
            .map(|v| {
                let s = v.explain(fields, words);
                if v.children().is_some_and(|c| c.len() > 1) {
                    format!("({s})")
                } else {
                    s
                }
            })
            .collect::<Vec<_>>()
            .join(&format!(" {join} "))
    }
}
