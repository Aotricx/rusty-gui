//! Folder data and lazy content requests. Paths are logical slash-separated names.
use super::{FileContent, FileItem, FileNode};
use crate::widgets::agent::file_tree::unique_components;
use std::sync::Arc;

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

pub(super) fn count(n: usize) -> String {
    format!("{n} item{}", if n == 1 { "" } else { "s" })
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
        let children = unique_components(children, |e| &e.item.name);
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
        let entries = unique_components(entries, |e| &e.item.name);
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
