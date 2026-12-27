//! Group membership across visible ranges and refreshes.
use rusty_gui::{GroupRow, GroupSelection, Modifiers};

fn rows() -> Vec<GroupRow<u32>> {
    vec![
        GroupRow::group(1, true),
        GroupRow::leaf(2).at_depth(1),
        GroupRow::leaf(3).at_depth(1).disabled(),
        GroupRow::group(4, true),
        GroupRow::leaf(5).at_depth(1),
        GroupRow::leaf(6).at_depth(1),
    ]
}

#[test]
fn a_visible_range_stops_inside_the_second_group() {
    let mut selection = GroupSelection::default();
    selection.sync(rows());
    selection.select(&2, Modifiers::default());
    selection.select(
        &5,
        Modifiers {
            shift: true,
            ..Default::default()
        },
    );
    assert_eq!(
        selection.selected_leaves().copied().collect::<Vec<_>>(),
        [2, 5]
    );
    assert_eq!(selection.anchor(), Some(&2));
    assert_eq!(selection.focus(), Some(&5));
    selection.set_focus(&6);
    assert!(!selection.is_selected(&6));
    assert_eq!(selection.focus(), Some(&6));
}

#[test]
fn explicit_children_survive_group_toggles_refresh_and_collapse() {
    let mut selection = GroupSelection::default();
    let toggle = Modifiers {
        meta: true,
        ctrl: true,
        ..Default::default()
    };
    selection.sync(rows());
    selection.select(&5, toggle);
    selection.select(&4, toggle);
    assert!(selection.is_selected(&6) && !selection.is_explicit(&6));
    let mut folded = rows();
    folded[3] = GroupRow::group(4, false);
    folded.rotate_left(3);
    assert_eq!(selection.sync(folded), 0);
    assert_eq!(
        selection.selected_leaves().copied().collect::<Vec<_>>(),
        [5, 6]
    );
    selection.select(&4, toggle);
    assert_eq!(
        selection.selected_leaves().copied().collect::<Vec<_>>(),
        [5]
    );
    assert_eq!(selection.sync([]), 1);
    assert!(selection.anchor().is_none() && selection.focus().is_none());
}

#[test]
fn collapsed_groups_cover_nested_eligible_leaves_even_in_large_lists() {
    let mut selection = GroupSelection::default();
    selection.sync(
        [
            GroupRow::leaf(0),
            GroupRow::group(1, false),
            GroupRow::group(2, true).at_depth(1),
        ]
        .into_iter()
        .chain((3..100_000).map(|i| GroupRow::leaf(i).at_depth(2))),
    );
    selection.select(&0, Modifiers::default());
    selection.select(
        &1,
        Modifiers {
            shift: true,
            ..Default::default()
        },
    );
    assert_eq!(selection.selected_leaves().count(), 99_998);
    assert_eq!(selection.sync([GroupRow::leaf(0)]), 99_997);
}
