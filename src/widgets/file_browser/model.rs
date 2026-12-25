//! Folder data and lazy content requests. Paths are logical slash-separated names.
use super::{FileContent, FileItem, FileNode};
use crate::widgets::agent::file_tree::unique_components;
use std::{cmp::Ordering, sync::Arc};

#[derive(Clone, Debug)]
enum Source {
    Folder(Option<Vec<BrowserEntry>>),
    File(Option<Arc<FileContent>>),
}

/// A single, uniquely named entry within its parent. Names are path components
/// without separators or control characters; a folder leaves out entries with other
/// or repeated names. Names that disguise their reading order are listed with the disguise
/// spelled out: check [crate::untrusted::is_path_component] before joining one to a path. Only names, thumbnails and metadata enter the grid.
#[derive(Clone, Debug)]
pub struct BrowserEntry {
    pub(super) item: FileItem,
    source: Source,
}

/// A name in the order people count: `Scan 9` before `Scan 10`, large letters like small ones.
#[derive(PartialEq, Eq)]
pub(super) struct Order(String);
impl Order {
    pub fn of(name: &str) -> Self {
        Self(name.to_lowercase())
    }
}
impl PartialOrd for Order {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Order {
    fn cmp(&self, other: &Self) -> Ordering {
        fn number(s: &str) -> (&str, &str) {
            let end = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
            (s[..end].trim_start_matches('0'), &s[end..])
        }
        let digit = |s: &str| s.starts_with(|c: char| c.is_ascii_digit());
        let (mut a, mut b) = (self.0.as_str(), other.0.as_str());
        loop {
            if digit(a) && digit(b) {
                let ((x, rest_a), (y, rest_b)) = (number(a), number(b));
                let order = x.len().cmp(&y.len()).then_with(|| x.cmp(y));
                if order.is_ne() {
                    return order;
                }
                (a, b) = (rest_a, rest_b);
                continue;
            }
            let (mut x, mut y) = (a.chars(), b.chars());
            match (x.next(), y.next()) {
                (Some(p), Some(q)) if p == q => (a, b) = (x.as_str(), y.as_str()),
                // Only the zeros before a number are different.
                (None, None) => return self.0.cmp(&other.0),
                (p, q) => return p.cmp(&q),
            }
        }
    }
}

pub(super) fn count(n: usize) -> String {
    format!("{n} item{}", if n == 1 { "" } else { "s" })
}

/// The usable entries of a folder in the order the tree and the list show them.
fn sorted(entries: Vec<BrowserEntry>) -> Vec<BrowserEntry> {
    let mut entries = unique_components(entries, |e| &e.item.name);
    entries.sort_by_cached_key(|e| (!e.item.folder, Order::of(&e.item.name)));
    entries
}

impl BrowserEntry {
    fn build(name: String, detail: String, source: Source) -> Self {
        let thumbnail = match &source {
            Source::File(Some(content)) => match content.as_ref() {
                FileContent::Image(image) => Some(image.clone()),
                _ => None,
            },
            _ => None,
        };
        Self {
            item: FileItem {
                name,
                folder: matches!(source, Source::Folder(_)),
                detail,
                modified: String::new(),
                thumbnail,
            },
            source,
        }
    }
    /// A folder with known children.
    pub fn folder(name: impl Into<String>, children: Vec<Self>) -> Self {
        let children = sorted(children);
        Self::build(
            name.into(),
            count(children.len()),
            Source::Folder(Some(children)),
        )
    }
    /// Requests the child list when first visited or expanded.
    pub fn lazy_folder(name: impl Into<String>) -> Self {
        Self::build(name.into(), String::new(), Source::Folder(None))
    }
    /// A file with a ready-to-display preview.
    pub fn file(name: impl Into<String>, detail: impl Into<String>, content: FileContent) -> Self {
        Self::build(
            name.into(),
            detail.into(),
            Source::File(Some(Arc::new(content))),
        )
    }
    /// Requests a preview on open. The host can discard it on close.
    pub fn lazy_file(name: impl Into<String>, detail: impl Into<String>) -> Self {
        Self::build(name.into(), detail.into(), Source::File(None))
    }
    /// Sets the user-facing modification date in list view.
    #[must_use]
    pub fn with_modified(mut self, modified: impl Into<String>) -> Self {
        self.item.modified = modified.into();
        self
    }
    pub(super) fn children(&self) -> Option<&[Self]> {
        match &self.source {
            Source::Folder(children) => children.as_deref(),
            _ => None,
        }
    }
    pub(super) fn preview(&self) -> Option<&FileContent> {
        match &self.source {
            Source::File(Some(content)) => Some(content),
            _ => None,
        }
    }
    pub(super) fn node(&self) -> FileNode {
        match &self.source {
            Source::Folder(Some(items)) => {
                FileNode::folder(&self.item.name, items.iter().map(Self::node).collect())
            }
            Source::Folder(None) => FileNode::lazy_folder(&self.item.name),
            Source::File(_) => FileNode::file(&self.item.name),
        }
    }
    pub(super) fn lookup(&self, path: &str) -> Option<&Self> {
        let mut current = self;
        let mut names = path.split('/');
        if names.next()? != self.item.name {
            return None;
        }
        for name in names {
            current = current.children()?.iter().find(|e| e.item.name == name)?;
        }
        Some(current)
    }
    pub(super) fn fill(&mut self, path: &str, entries: Vec<Self>) -> bool {
        let mut names = path.split('/');
        if names.next() != Some(self.item.name.as_str()) {
            return false;
        }
        let mut parent = self;
        for part in names {
            let Source::Folder(Some(items)) = &mut parent.source else {
                return false;
            };
            let Some(next) = items.iter_mut().find(|e| e.item.name == part) else {
                return false;
            };
            parent = next;
        }
        if !matches!(parent.source, Source::Folder(None)) {
            return false;
        }
        let entries = sorted(entries);
        parent.item.detail = count(entries.len());
        parent.source = Source::Folder(Some(entries));
        true
    }
}

/// A request for the host to resolve outside the paint and layout passes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BrowserRequest {
    /// Supply this directory with [super::FileBrowser::supply_folder].
    Folder(String),
    /// Supply this file with [super::FileBrowser::supply_preview].
    Preview(String),
}
