//! A table and a tree as a screen reader counts them.
use super::{AccessRole, AccessValue, AccessibilityNode};
use crate::WidgetId;

/// The rows and columns in view of a [`AccessRole::Table`].
#[derive(Debug, Default)]
pub(crate) struct TableShape<'a> {
    /// The names of the columns, empty for a table without any.
    pub(crate) headers: Vec<&'a AccessibilityNode>,
    /// The cells of each row. A row that is read as a whole is its only cell.
    pub(crate) rows: Vec<(&'a AccessibilityNode, Vec<&'a AccessibilityNode>)>,
}

impl<'a> TableShape<'a> {
    /// Looks through `table`, but not into a table inside it.
    pub(crate) fn of(table: &'a AccessibilityNode) -> Self {
        fn cells<'a>(node: &'a AccessibilityNode, out: &mut Vec<&'a AccessibilityNode>) {
            for child in &node.children {
                match child.access_role {
                    AccessRole::Cell | AccessRole::ColumnHeader => out.push(child),
                    AccessRole::Table => {}
                    _ => cells(child, out),
                }
            }
        }
        fn walk<'a>(node: &'a AccessibilityNode, out: &mut TableShape<'a>) {
            for child in &node.children {
                match child.access_role {
                    AccessRole::ColumnHeader => out.headers.push(child),
                    AccessRole::Row => {
                        let mut row = Vec::new();
                        cells(child, &mut row);
                        let heads =
                            |c: &&AccessibilityNode| c.access_role == AccessRole::ColumnHeader;
                        if !row.is_empty() && row.iter().all(heads) && out.headers.is_empty() {
                            out.headers = row;
                        } else {
                            if row.is_empty() {
                                row.push(child);
                            }
                            out.rows.push((child, row));
                        }
                    }
                    AccessRole::Table => {}
                    _ => walk(child, out),
                }
            }
        }
        let mut out = Self::default();
        walk(table, &mut out);
        out
    }

    /// How many columns the widest row has.
    pub(crate) fn columns(&self) -> usize {
        let widest = self.rows.iter().map(|(_, cells)| cells.len()).max();
        widest.unwrap_or(0).max(self.headers.len())
    }

    /// Every line with the one of the column names first, as a reader goes through them.
    pub(crate) fn lines(&self) -> impl Iterator<Item = &[&'a AccessibilityNode]> {
        let names = (!self.headers.is_empty()).then_some(&self.headers[..]);
        names
            .into_iter()
            .chain(self.rows.iter().map(|(_, c)| &c[..]))
    }

    /// Line and column of `id`, with the column names as the first line.
    pub(crate) fn place(&self, id: WidgetId) -> Option<(usize, usize)> {
        self.lines()
            .enumerate()
            .find_map(|(y, line)| Some((y, line.iter().position(|c| c.id == id)?)))
    }
}

/// The table around `id`, if it is a cell of one.
pub(crate) fn table_of(root: &AccessibilityNode, id: WidgetId) -> Option<&AccessibilityNode> {
    fn find<'a>(
        node: &'a AccessibilityNode,
        id: WidgetId,
        table: Option<&'a AccessibilityNode>,
    ) -> Option<Option<&'a AccessibilityNode>> {
        if node.id == id {
            return Some(table);
        }
        let table = match node.access_role {
            AccessRole::Table => Some(node),
            _ => table,
        };
        node.children.iter().find_map(|c| find(c, id, table))
    }
    find(root, id, None).flatten()
}

/// The table or tree that has `id` as a row, or as the name of a column.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn rows_of(root: &AccessibilityNode, id: WidgetId) -> Option<WidgetId> {
    fn find(
        node: &AccessibilityNode,
        id: WidgetId,
        list: Option<WidgetId>,
    ) -> Option<Option<WidgetId>> {
        use AccessRole as R;
        if node.id == id {
            let row = matches!(node.access_role, R::Row | R::TreeItem | R::ColumnHeader);
            return Some(list.filter(|_| row));
        }
        let list = match node.access_role {
            R::Table | R::Tree => Some(node.id),
            _ => list,
        };
        node.children.iter().find_map(|c| find(c, id, list))
    }
    find(root, id, None).flatten()
}

/// The items of a tree or list in view, in order, however they are nested.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn items(list: &AccessibilityNode) -> Vec<&AccessibilityNode> {
    fn walk<'a>(node: &'a AccessibilityNode, out: &mut Vec<&'a AccessibilityNode>) {
        for child in &node.children {
            if matches!(child.access_role, AccessRole::TreeItem | AccessRole::Row) {
                out.push(child);
            }
            if !matches!(child.access_role, AccessRole::Tree | AccessRole::Table) {
                walk(child, out);
            }
        }
    }
    let mut out = Vec::new();
    walk(list, &mut out);
    out
}

/// What a program wrote in a terminal at the place where the person types and below it. A single
/// letter coming in there is the person's own typing, and a program that only redraws its screen
/// says nothing: it is read with the arrows.
pub(crate) fn terminal_news(old: &AccessibilityNode, new: &AccessibilityNode) -> Option<String> {
    fn screen(node: &AccessibilityNode) -> Option<(Vec<&str>, usize)> {
        let Some(AccessValue::Text(text)) = &node.value else {
            return None;
        };
        // Looking back at earlier lines, a terminal has no place to type.
        let caret = node.text_selection.as_ref()?.start;
        let line = text.get(..caret)?.matches('\n').count();
        Some((text.split('\n').map(str::trim_end).collect(), line))
    }
    let ((was, from), (now, to)) = (screen(old)?, screen(new)?);
    let typed = *was.get(from)?;
    // How many lines left at the top, and what came to the line of the caret.
    let more = |gone: usize| {
        let kept = &was[gone..from];
        // One empty line is no sign that the screen is still the same.
        let known = gone == 0 || !kept.is_empty() || !typed.is_empty();
        let line = now.get(kept.len()).filter(|_| known)?;
        now.starts_with(kept).then_some(())?;
        Some((kept.len(), line.strip_prefix(typed)?.trim_start()))
    };
    let mut lines = Vec::new();
    let first = match (0..=from).find_map(more) {
        Some((line, more)) => {
            let own = more.chars().count() < 2 && !(typed.is_empty() && to > line);
            lines.extend((!own).then_some(more));
            line + 1
        }
        // More came in than fits, so nothing of the old screen is left.
        None if to > 0 && was.iter().zip(&now).all(|(a, b)| a.is_empty() || a != b) => 0,
        None => return None,
    };
    lines.extend(now.get(first..=to).unwrap_or_default());
    lines.retain(|line| !line.is_empty());
    (!lines.is_empty()).then(|| lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::headless::HeadlessHost;
    use crate::widgets::table::{Table, TableColumn, TableRow};
    use crate::{AccessibilityTree, Theme};

    /// Also on a phone, where a row is a card and its cells stand below one another.
    #[test]
    fn a_table_is_counted_by_its_names_and_cells() -> Result<(), String> {
        for (width, compact) in [(600, false), (320, true)] {
            let columns = vec![
                TableColumn::new("city", "City"),
                TableColumn::new("rain", "Rain"),
            ];
            let row = |id: &str, rain: &str| TableRow::new(id, vec![id.into(), rain.into()]);
            let table = Table::new(columns, vec![row("Bergen", "2250"), row("Seville", "530")]);
            let theme = Theme::default_light();
            let mut host = HeadlessHost::new(table, theme, width, 500, 1., compact);
            let tree: AccessibilityTree = host.accessibility_tree();
            let shape = TableShape::of(&tree.root);
            let names: Vec<_> = shape.headers.iter().map(|h| h.label.as_str()).collect();
            assert_eq!(names, ["City", "Rain"]);
            assert_eq!((shape.rows.len(), shape.columns()), (2, 2));
            let cell = shape.rows[1].1[1];
            assert_eq!(cell.label, "530");
            assert_eq!(shape.place(cell.id), Some((2, 1)), "below the names");
            let around = table_of(&tree.root, cell.id).ok_or("no table around the cell")?;
            assert_eq!(around.id, tree.root.id);
            assert_eq!(rows_of(&tree.root, shape.rows[0].0.id), Some(tree.root.id));
        }
        Ok(())
    }
}
