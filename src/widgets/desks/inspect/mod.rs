use super::*;
use crate::ipc::{IpcError, JsonValue as J, parse_json, to_json_string};
use std::collections::HashMap;
mod input;
mod view;
#[derive(Clone, Copy, Eq, PartialEq)]
enum Action {
    Line(usize),
    Crumb(usize),
    Search,
    Before,
    After,
    Copy,
    More,
    Back,
    Forward,
}
struct Node {
    key: String,
    value: String,
    index: usize,
    parent: Option<usize>,
    level: usize,
    end: usize,
    expanded: bool,
    chunk: bool,
    kind: usize,
    changed: bool,
    previous: Option<String>,
}
impl Node {
    fn change_label(&self) -> String {
        self.previous
            .as_ref()
            .map_or_else(|| "New".into(), |old| format!("was {old}"))
    }
}
/// Virtual tree with searchable folded branches, RFC 6901 breadcrumbs and live updates.
pub struct JsonInspector {
    hits: Hits<Action>,
    root: J,
    nodes: Vec<Node>,
    shown: Vec<usize>,
    selected: usize,
    first: usize,
    capacity: usize,
    query: String,
    matches: Vec<usize>,
    anchor: usize,
    search: R,
}
desk!(JsonInspector);
impl JsonInspector {
    /// Parse one document using the IPC JSON depth and count checks.
    pub fn parse(source: &str) -> Result<Self, IpcError> {
        let root = parse_json(source)?;
        let mut nodes = vec![];
        Self::push(&mut nodes, &root, None, "Root".into(), 0);
        let mut tree = Self {
            hits: Hits::new(),
            root,
            nodes,
            shown: vec![],
            selected: 0,
            first: 0,
            capacity: 1,
            query: String::new(),
            matches: vec![],
            anchor: 0,
            search: R::ZERO,
        };
        tree.refresh();
        Ok(tree)
    }
    fn push(nodes: &mut Vec<Node>, v: &J, parent: Option<usize>, key: String, index: usize) {
        let level = parent.map_or(0, |p| nodes[p].level + 1);
        let id = nodes.len();
        let (kind, value) = match v {
            J::Object(o) => (0, format!("{{ {} fields }}", o.len())),
            J::Array(a) => (1, format!("[ {} items ]", a.len())),
            J::String(_) => (2, to_json_string(v)),
            J::Bool(_) => (3, to_json_string(v)),
            J::Number(_) => (4, to_json_string(v)),
            J::Null => (5, "null".into()),
        };
        nodes.push(Node {
            key,
            value,
            parent,
            level,
            index,
            end: id + 1,
            expanded: level < 2,
            chunk: false,
            kind,
            changed: false,
            previous: None,
        });
        match v {
            J::Object(o) => {
                for (j, (k, v)) in o.iter().enumerate() {
                    Self::push(nodes, v, Some(id), k.clone(), j)
                }
            }
            J::Array(a) => {
                // A chunk is only a visual branch. It never contributes to a JSON pointer.
                for (piece, values) in a.chunks(128).enumerate() {
                    let start = piece * 128;
                    let mut owner = id;
                    if a.len() > 128 {
                        owner = nodes.len();
                        nodes.push(Node {
                            key: format!("[{start} … {}]", start + values.len() - 1),
                            value: String::new(),
                            parent: Some(id),
                            level: level + 1,
                            index: start,
                            end: owner + 1,
                            expanded: false,
                            chunk: true,
                            kind: 1,
                            changed: false,
                            previous: None,
                        })
                    }
                    for (j, v) in values.iter().enumerate() {
                        Self::push(nodes, v, Some(owner), (start + j).to_string(), start + j)
                    }
                    nodes[owner].end = nodes.len()
                }
            }
            _ => {}
        }
        nodes[id].end = nodes.len()
    }
    fn ancestors(&self, i: usize) -> Vec<usize> {
        let mut list = vec![];
        let mut at = Some(i);
        while let Some(j) = at {
            if !self.nodes[j].chunk {
                list.push(j)
            }
            at = self.nodes[j].parent
        }
        list.reverse();
        list
    }
    fn path(&self, i: usize) -> String {
        let mut path = String::new();
        for id in self.ancestors(i).into_iter().skip(1) {
            path.push('/');
            path.push_str(&self.nodes[id].key.replace('~', "~0").replace('/', "~1"))
        }
        path
    }
    /// Current JSON Pointer. The root is the empty pointer.
    pub fn pointer(&self) -> Option<String> {
        Some(self.path(self.selected))
    }
    /// Serialize the selected value, including folded children.
    pub fn selected_json(&self) -> Option<String> {
        let mut v = &self.root;
        for i in self.ancestors(self.selected).into_iter().skip(1) {
            let j = self.nodes[i].index;
            v = match v {
                J::Object(o) => &o.get(j)?.1,
                J::Array(a) => a.get(j)?,
                _ => return None,
            }
        }
        if self.nodes[self.selected].chunk {
            if let J::Array(a) = v {
                let from = self.nodes[self.selected].index;
                return Some(to_json_string(&J::Array(
                    a[from..(from + 128).min(a.len())].to_vec(),
                )));
            }
        }
        Some(to_json_string(v))
    }
    /// Expanded visible nodes, including chunk headings.
    pub fn visible_count(&self) -> usize {
        self.shown.len()
    }
    /// Whether the selected value changed on the last successful update.
    pub fn selected_changed(&self) -> bool {
        self.nodes[self.selected].changed
    }
    /// Replace the document atomically and preserve expansion and selection by pointer.
    pub fn update(&mut self, text: &str) -> Result<(), IpcError> {
        let mut next = Self::parse(text)?;
        let old: HashMap<_, _> = self
            .nodes
            .iter()
            .enumerate()
            .filter(|(_, n)| !n.chunk)
            .map(|(i, n)| (self.path(i), (i, n)))
            .collect();
        for i in 0..next.nodes.len() {
            if next.nodes[i].chunk {
                continue;
            }
            let path = next.path(i);
            let node = &mut next.nodes[i];
            if let Some(&(j, before)) = old.get(&path) {
                node.expanded = before.expanded;
                node.changed = node.value != before.value;
                if node.changed {
                    node.previous = Some(before.value.clone())
                }
                if j == self.selected {
                    next.selected = i
                }
            } else {
                node.changed = true
            }
        }
        self.root = next.root;
        self.nodes = next.nodes;
        self.selected = next.selected;
        self.anchor = self.selected;
        let current = self.selected;
        self.find(self.query.clone());
        self.jump(current);
        Ok(())
    }
    /// Show a loading placeholder while waiting for a document.
    pub fn set_loading(&mut self, v: bool) {
        self.hits.loading = v
    }
    fn refresh(&mut self) {
        self.shown.clear();
        let mut i = 0;
        while let Some(n) = self.nodes.get(i) {
            self.shown.push(i);
            i = if n.expanded { i + 1 } else { n.end }
        }
        self.first = self
            .first
            .min(self.shown.len().saturating_sub(self.capacity))
    }
    fn jump(&mut self, i: usize) {
        let mut at = self.nodes[i].parent;
        let mut changed = false;
        while let Some(j) = at {
            let n = &mut self.nodes[j];
            changed |= !n.expanded;
            n.expanded = true;
            at = n.parent
        }
        if changed {
            self.refresh()
        }
        self.selected = i;
        self.anchor = i;
        let index = self.shown.partition_point(|&j| j < i);
        self.first = self
            .first
            .min(index)
            .max((index + 1).saturating_sub(self.capacity))
    }
    fn find(&mut self, q: String) {
        self.query = q.to_lowercase();
        self.matches.clear();
        if !self.query.is_empty() {
            for (i, n) in self.nodes.iter().enumerate() {
                if !n.chunk
                    && (n.key.to_lowercase().contains(&self.query)
                        || n.value.to_lowercase().contains(&self.query))
                {
                    self.matches.push(i)
                }
            }
        }
        self.refresh();
        if let Some(&i) = self.matches.first() {
            self.jump(i)
        }
    }
    fn cycle(&mut self, next: bool) {
        let n = self.matches.len();
        if n == 0 {
            return;
        }
        let index = if next {
            self.matches.partition_point(|&id| id <= self.selected) % n
        } else {
            (self.matches.partition_point(|&id| id < self.selected) + n - 1) % n
        };
        self.jump(self.matches[index])
    }
    fn toggle(&mut self, i: usize) {
        self.jump(i);
        self.nodes[i].expanded = !self.nodes[i].expanded;
        self.refresh()
    }
    fn copy(&self, path: bool) {
        let text = if path {
            self.path(self.selected)
        } else if self.anchor != self.selected {
            self.shown
                .iter()
                .filter(|&&i| self.range().contains(&i))
                .map(|&i| format!("{}  {}", self.path(i), self.nodes[i].value))
                .collect::<Vec<_>>()
                .join("\n")
        } else {
            self.selected_json().unwrap_or_default()
        };
        let _ = SystemClipboard::new().write_text(&text);
    }
    fn range(&self) -> std::ops::RangeInclusive<usize> {
        self.anchor.min(self.selected)..=self.anchor.max(self.selected)
    }
}
