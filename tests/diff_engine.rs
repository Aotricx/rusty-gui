//! Diff engine, intra-line ranges, display model and patch parsing.
use rusty_gui::diff::*;
use std::collections::HashSet;

#[test]
fn identical_inputs_have_no_changes() {
    assert!(diff_slices(&[1, 2, 3], &[1, 2, 3]).is_empty());
    assert!(diff_slices::<u8>(&[], &[]).is_empty());
}

#[test]
fn pure_insert_delete_and_replace() {
    assert_eq!(
        diff_slices(&[1, 2], &[1, 9, 2]),
        vec![Change {
            old: 1..1,
            new: 1..2
        }]
    );
    assert_eq!(
        diff_slices(&[1, 2, 3], &[1, 3]),
        vec![Change {
            old: 1..2,
            new: 1..1
        }]
    );
    assert_eq!(
        diff_slices(&[1, 2, 3], &[1, 7, 3]),
        vec![Change {
            old: 1..2,
            new: 1..2
        }]
    );
    assert_eq!(
        diff_slices(&[], &[1, 2]),
        vec![Change {
            old: 0..0,
            new: 0..2
        }]
    );
}

#[test]
fn script_is_minimal_and_valid_on_pseudo_random_inputs() {
    let mut seed = 0x9e37_79b9u32;
    let mut next = move || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed
    };
    for _ in 0..300 {
        let n = (next() % 40) as usize;
        let a: Vec<u32> = (0..n).map(|_| next() % 5).collect();
        let mut b = a.clone();
        for _ in 0..(next() % 6) {
            let i = (next() as usize) % (b.len() + 1);
            if next() % 2 == 0 {
                b.insert(i, next() % 5);
            } else if i < b.len() {
                b.remove(i);
            }
        }
        let c = diff_slices(&a, &b);
        let mut rebuilt = Vec::new();
        let mut p = 0;
        for ch in &c {
            rebuilt.extend_from_slice(&a[p..ch.old.start]);
            rebuilt.extend_from_slice(&b[ch.new.clone()]);
            p = ch.old.end;
        }
        rebuilt.extend_from_slice(&a[p..]);
        assert_eq!(rebuilt, b);
        let (n, m) = (a.len(), b.len());
        let mut t = vec![vec![0usize; m + 1]; n + 1];
        for i in 0..n {
            for j in 0..m {
                t[i + 1][j + 1] = if a[i] == b[j] {
                    t[i][j] + 1
                } else {
                    t[i][j + 1].max(t[i + 1][j])
                };
            }
        }
        let cost: usize = c.iter().map(|x| x.old.len() + x.new.len()).sum();
        assert_eq!(cost, n + m - 2 * t[n][m], "{a:?} -> {b:?}");
    }
}

#[test]
fn unrelated_large_inputs_finish_and_stay_valid() {
    let a: Vec<u32> = (0..30_000).collect();
    let b: Vec<u32> = (100_000..130_000).collect();
    let c = diff_slices(&a, &b);
    assert_eq!(c.len(), 1);
    assert_eq!(c[0].old, 0..30_000);
    assert_eq!(c[0].new, 0..30_000);
}

#[test]
fn intra_line_marks_only_changed_words() {
    let (l, r) = intra_line("let value = compute(a, b);", "let value = compute(a, c);");
    assert_eq!(l, vec![23..24]);
    assert_eq!(r, vec![23..24]);
    let (l, r) = intra_line("same", "same");
    assert!(l.is_empty() && r.is_empty());
    let whole: Vec<std::ops::Range<usize>> = std::iter::once(0..5).collect();
    assert_eq!(intra_line("alpha", "omega"), (whole.clone(), whole));
}

#[test]
fn model_unified_rows_interleave_context_removed_added() {
    let m = DiffModel::from_texts("a\nb\nc\nd\n", "a\nB\nc\nd\ne\n", DiffOptions::default());
    assert_eq!(m.stats(), (2, 1));
    assert_eq!(m.change_count(), 2);
    let map = m.display(DiffLayout::Unified, None, &HashSet::new());
    assert_eq!(map.len(), 6);
    assert!(matches!(map.row(&m, 0), Some(Row::Context { .. })));
    match map.row(&m, 1) {
        Some(Row::Removed { old, pair }) => {
            assert_eq!(m.old_line(old.index), "b");
            assert_eq!(old.number, 2);
            assert_eq!(m.new_line(pair.map_or(99, |p| p.index)), "B");
        }
        other => panic!("{other:?}"),
    }
    assert!(matches!(map.row(&m, 2), Some(Row::Added { .. })));
    assert_eq!(map.hunk_rows(), &[1, 5]);
    assert!(map.row(&m, 6).is_none());
}

#[test]
fn model_side_by_side_aligns_replacements() {
    let m = DiffModel::from_texts("a\nb\nc\n", "a\nx\ny\nc\n", DiffOptions::default());
    let map = m.display(DiffLayout::SideBySide, None, &HashSet::new());
    assert_eq!(map.len(), 4);
    match map.row(&m, 2) {
        Some(Row::Changed { old, new }) => {
            assert!(old.is_none());
            assert_eq!(m.new_line(new.map_or(99, |n| n.index)), "y");
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn folding_hides_far_context_and_expansion_reveals_it() {
    let old: String = (0..100).map(|i| format!("l{i}\n")).collect();
    let new = old.replace("l50\n", "changed\n");
    let m = DiffModel::from_texts(&old, &new, DiffOptions::default());
    let map = m.display(DiffLayout::Unified, Some(3), &HashSet::new());
    let folds: Vec<_> = (0..map.len())
        .filter_map(|i| match map.row(&m, i) {
            Some(Row::Fold {
                key,
                hidden,
                expandable,
                ..
            }) => Some((key, hidden, expandable)),
            _ => None,
        })
        .collect();
    assert_eq!(folds.len(), 2);
    assert_eq!(folds[0].1, 47);
    assert!(folds[0].2);
    assert_eq!(folds[1].1, 46);
    assert_eq!(map.len(), 10);
    let open: HashSet<usize> = [folds[0].0].into();
    let map = m.display(DiffLayout::Unified, Some(3), &open);
    assert_eq!(map.len(), 10 - 1 + 50 - 3);
}

#[test]
fn whitespace_only_edits_can_be_ignored() {
    let strict = DiffModel::from_texts("a\n  b\n", "a\nb\n", DiffOptions::default());
    assert_eq!(strict.change_count(), 1);
    let lax = DiffModel::from_texts(
        "a\n  b\n",
        "a\nb\n",
        DiffOptions {
            ignore_trim_whitespace: true,
        },
    );
    assert!(lax.is_empty());
}

#[test]
fn patch_parses_files_hunks_and_builds_a_model() {
    let text = "diff --git a/src/x.rs b/src/x.rs\nindex 1..2 100644\n--- a/src/x.rs\n+++ b/src/x.rs\n@@ -3,4 +3,4 @@ fn f() {\n keep\n-old\n+new\n keep2\n\\ No newline at end of file\n@@ -20,2 +20,3 @@\n a\n+b\n c\ndiff --git a/y b/y\nBinary files a/y and b/y differ\n";
    let files = parse_patch(text);
    assert_eq!(files.len(), 2);
    assert_eq!(files[0].old_path.as_deref(), Some("src/x.rs"));
    assert_eq!(files[0].hunks.len(), 2);
    assert_eq!(files[0].hunks[0].lines.len(), 4);
    assert!(files[1].binary);
    let m = DiffModel::from_patch(&files[0]);
    assert_eq!(m.stats(), (2, 1));
    let map = m.display(DiffLayout::Unified, None, &HashSet::new());
    match map.row(&m, 0) {
        Some(Row::Fold {
            header: Some(h),
            expandable: false,
            hidden,
            ..
        }) => {
            assert!(h.starts_with("@@ -3,4"));
            assert_eq!(hidden, 2);
        }
        other => panic!("{other:?}"),
    }
    match map.row(&m, 2) {
        Some(Row::Removed { old, .. }) => {
            assert_eq!((old.number, m.old_line(old.index)), (4, "old"));
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn huge_hunk_line_numbers_are_rejected() {
    let patch = "--- a/x\n+++ b/x\n@@ -18446744073709551615 +1 @@\n-a\n+b\n@@ -4294967295,2 +4294967295,2 @@\n c\n d\n";
    let files = parse_patch(patch);
    assert_eq!(files[0].hunks.len(), 1);
    let model = DiffModel::from_patch(&files[0]);
    let map = model.display(DiffLayout::SideBySide, Some(3), &HashSet::new());
    for i in 0..map.len() {
        assert!(map.row(&model, i).is_some());
    }
    assert!(model.max_line_number() >= 4_294_967_295);
}

#[test]
fn very_long_line_pairs_are_compared_whole() {
    let old = "a ".repeat(500_000);
    let new = format!("{old}b");
    let (l, r) = intra_line(&old, &new);
    assert_eq!(l, std::iter::once(0..old.len()).collect::<Vec<_>>());
    assert_eq!(r, std::iter::once(0..new.len()).collect::<Vec<_>>());
    assert_eq!(intra_line(&old, &old), (Vec::new(), Vec::new()));
}

#[test]
fn git_paths_holding_b_slash_or_quoted_are_read_whole() {
    let files = parse_patch(
        "diff --git a/x b/y b/x b/y\nBinary files differ\ndiff --git \"a/t\\303\\244\\t1\" \"b/t\\303\\244\\t1\"\nBinary files differ\ndiff --git a/plain \"b/q\\\"uote\"\n",
    );
    assert_eq!(files[0].old_path.as_deref(), Some("x b/y"));
    assert_eq!(files[0].new_path.as_deref(), Some("x b/y"));
    assert_eq!(files[1].old_path.as_deref(), Some("t\u{e4}\t1"));
    assert_eq!(files[1].new_path.as_deref(), Some("t\u{e4}\t1"));
    assert_eq!(files[2].old_path.as_deref(), Some("plain"));
    assert_eq!(files[2].new_path.as_deref(), Some("q\"uote"));
}
