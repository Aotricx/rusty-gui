//! Integration tests for declarative `Element<'a, M>` and persistent `Tree` reconciliation.

use std::any::{Any, TypeId};
use std::collections::{HashSet, VecDeque};

use rusty_gui::core::{ElementKey, Invalidation};
use rusty_gui::error::{LayoutError, ReconcileError};
use rusty_gui::event::{Event, Modifiers, MouseButton};
use rusty_gui::geometry::{Constraints, CornerRadii, Point, Rect, Size};
use rusty_gui::layout::{LayoutNode, WidgetRole};
use rusty_gui::paint::{Canvas, Pixmap};
use rusty_gui::theme::Theme;
use rusty_gui::tree::{
    DeclarativeWidget, Element, EventStatus, MessageSink, ReconcileReport, Tree, WidgetOperation,
};
use rusty_gui::widget::{UiContext, WidgetId};

// ---------------------------------------------------------------------------
// Test widgets (non-Clone messages, borrowed &'a str props, stateful nodes)
// ---------------------------------------------------------------------------

#[derive(Debug, Default, PartialEq)]
struct FieldState {
    caret: usize,
    scroll_x: f32,
}

type PressHandler<'a, M> = Box<dyn Fn(&str) -> M + 'a>;

struct FieldWidget<'a, M> {
    label: &'a str,
    on_press: Option<PressHandler<'a, M>>,
}

impl<'a, M> FieldWidget<'a, M> {
    fn new(label: &'a str) -> Self {
        Self {
            label,
            on_press: None,
        }
    }

    fn on_press(mut self, f: impl Fn(&str) -> M + 'a) -> Self {
        self.on_press = Some(Box::new(f));
        self
    }
}

impl<M> DeclarativeWidget<M> for FieldWidget<'_, M> {
    fn tag(&self) -> TypeId {
        TypeId::of::<FieldState>()
    }

    fn state(&self) -> Box<dyn Any> {
        Box::new(FieldState::default())
    }

    fn size(&self) -> Size {
        Size::new(160.0, 32.0)
    }

    fn layout(
        &self,
        tree: &mut Tree,
        constraints: Constraints,
        _ctx: &UiContext<'_>,
    ) -> Result<LayoutNode, LayoutError> {
        let size = constraints.constrain(<Self as DeclarativeWidget<M>>::size(self));
        Ok(LayoutNode::new(
            tree.id(),
            self.label,
            WidgetRole::Control,
            Rect::from_origin_size(Point::ZERO, size),
        ))
    }

    fn event(
        &self,
        tree: &mut Tree,
        layout: &LayoutNode,
        event: &Event,
        _ctx: &UiContext<'_>,
        messages: &mut dyn MessageSink<M>,
    ) -> EventStatus {
        match event {
            Event::PointerDown { pos, .. } if layout.bounds.contains(*pos) => {
                if let Some(st) = tree.state_mut::<FieldState>() {
                    st.caret += 1;
                }
                if let Some(handler) = self.on_press.as_ref() {
                    messages.emit(handler(self.label));
                }
                EventStatus::Captured
            }
            _ => EventStatus::Ignored,
        }
    }

    fn draw(
        &self,
        _tree: &Tree,
        layout: &LayoutNode,
        canvas: &mut Canvas<'_>,
        ctx: &UiContext<'_>,
    ) {
        canvas.fill_rounded_rect(
            layout.bounds,
            CornerRadii::all(ctx.theme.radii.md),
            ctx.theme.palette.surface,
        );
    }

    fn operate(&self, tree: &mut Tree, layout: &LayoutNode, operation: &mut dyn WidgetOperation) {
        let id = tree.id();
        operation.focusable(id, layout.bounds, false);
        if let Some(st) = tree.state_mut::<FieldState>() {
            operation.custom(id, layout.bounds, st);
        }
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
struct ToggleState {
    checked: bool,
}

struct ToggleWidget<'a> {
    label: &'a str,
}

impl<M> DeclarativeWidget<M> for ToggleWidget<'_> {
    fn tag(&self) -> TypeId {
        TypeId::of::<ToggleState>()
    }

    fn state(&self) -> Box<dyn Any> {
        Box::new(ToggleState::default())
    }

    fn size(&self) -> Size {
        Size::new(80.0, 32.0)
    }

    fn layout(
        &self,
        tree: &mut Tree,
        constraints: Constraints,
        _ctx: &UiContext<'_>,
    ) -> Result<LayoutNode, LayoutError> {
        let size = constraints.constrain(<Self as DeclarativeWidget<M>>::size(self));
        Ok(LayoutNode::new(
            tree.id(),
            self.label,
            WidgetRole::Control,
            Rect::from_origin_size(Point::ZERO, size),
        ))
    }

    fn event(
        &self,
        tree: &mut Tree,
        layout: &LayoutNode,
        event: &Event,
        _ctx: &UiContext<'_>,
        _messages: &mut dyn MessageSink<M>,
    ) -> EventStatus {
        match event {
            Event::PointerDown { pos, .. } if layout.bounds.contains(*pos) => {
                if let Some(st) = tree.state_mut::<ToggleState>() {
                    st.checked = !st.checked;
                }
                EventStatus::Captured
            }
            _ => EventStatus::Ignored,
        }
    }

    fn draw(
        &self,
        _tree: &Tree,
        layout: &LayoutNode,
        canvas: &mut Canvas<'_>,
        ctx: &UiContext<'_>,
    ) {
        canvas.fill_rounded_rect(
            layout.bounds,
            CornerRadii::all(ctx.theme.radii.sm),
            ctx.theme.palette.surface_control,
        );
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
struct GroupState {
    visits: usize,
}

struct GroupWidget<'a, M> {
    name: &'a str,
    children: Vec<Element<'a, M>>,
}

impl<'a, M> GroupWidget<'a, M> {
    fn new(name: &'a str, children: Vec<Element<'a, M>>) -> Self {
        Self { name, children }
    }
}

impl<M> DeclarativeWidget<M> for GroupWidget<'_, M> {
    fn tag(&self) -> TypeId {
        TypeId::of::<GroupState>()
    }

    fn state(&self) -> Box<dyn Any> {
        Box::new(GroupState::default())
    }

    fn children(&self) -> &[Element<'_, M>] {
        &self.children
    }

    fn size(&self) -> Size {
        Size::new(320.0, 200.0)
    }

    fn layout(
        &self,
        tree: &mut Tree,
        constraints: Constraints,
        ctx: &UiContext<'_>,
    ) -> Result<LayoutNode, LayoutError> {
        let Some((state, child_trees)) = tree.parts_mut::<GroupState>() else {
            return Err(LayoutError::TreeMismatch {
                expected: self.children.len(),
                actual: 0,
            });
        };
        state.visits += 1;
        if child_trees.len() != self.children.len() {
            return Err(LayoutError::TreeMismatch {
                expected: self.children.len(),
                actual: child_trees.len(),
            });
        }

        let mut child_nodes = Vec::with_capacity(self.children.len());
        let mut y = 0.0_f32;
        for (child, child_tree) in self.children.iter().zip(child_trees.iter_mut()) {
            let mut node = child.layout(child_tree, constraints, ctx)?;
            node.bounds.y = y;
            y += node.bounds.height + 8.0;
            child_nodes.push(node);
        }

        let size = constraints.constrain(Size::new(constraints.max_width, y));
        Ok(LayoutNode::new(
            tree.id(),
            self.name,
            WidgetRole::Container,
            Rect::from_origin_size(Point::ZERO, size),
        )
        .with_children(child_nodes))
    }

    fn event(
        &self,
        tree: &mut Tree,
        layout: &LayoutNode,
        event: &Event,
        ctx: &UiContext<'_>,
        messages: &mut dyn MessageSink<M>,
    ) -> EventStatus {
        let child_trees = tree.children_mut();
        for ((child, child_tree), child_layout) in self
            .children
            .iter()
            .zip(child_trees.iter_mut())
            .zip(layout.children.iter())
        {
            if child.event(child_tree, child_layout, event, ctx, messages) == EventStatus::Captured
            {
                return EventStatus::Captured;
            }
        }
        EventStatus::Ignored
    }

    fn draw(&self, tree: &Tree, layout: &LayoutNode, canvas: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        for ((child, child_tree), child_layout) in self
            .children
            .iter()
            .zip(tree.children().iter())
            .zip(layout.children.iter())
        {
            child.draw(child_tree, child_layout, canvas, ctx);
        }
    }

    fn operate(&self, tree: &mut Tree, layout: &LayoutNode, operation: &mut dyn WidgetOperation) {
        let id = tree.id();
        let bounds = layout.bounds;
        let children = &self.children;
        let child_trees = tree.children_mut();
        let child_layouts = &layout.children;
        operation.traverse_container(id, bounds, |op| {
            for ((child, child_tree), child_layout) in children
                .iter()
                .zip(child_trees.iter_mut())
                .zip(child_layouts.iter())
            {
                child.operate(child_tree, child_layout, op);
            }
        });
    }
}

fn default_ctx(theme: &Theme) -> UiContext<'_> {
    UiContext {
        theme,
        focused: None,
        scale_factor: 1.0,
        compact: false,
        focus_visible: true,
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[test]
fn rebuilding_view_preserves_widget_state_and_id() {
    let view1: Element<'_, ()> = Element::new(GroupWidget::new(
        "Form",
        vec![
            Element::new(FieldWidget::new("Email")),
            Element::new(FieldWidget::new("Password")),
        ],
    ));

    let mut tree = Tree::new(&view1);
    let root_id = tree.id();
    let child0_id = tree.children()[0].id();
    let child1_id = tree.children()[1].id();

    if let Some(st) = tree.children_mut()[0].state_mut::<FieldState>() {
        st.caret = 5;
        st.scroll_x = 42.5;
    } else {
        panic!("expected FieldState on child 0");
    }
    if let Some(st) = tree.children_mut()[1].state_mut::<FieldState>() {
        st.caret = 11;
        st.scroll_x = 18.0;
    } else {
        panic!("expected FieldState on child 1");
    }

    tree.clear_dirty();

    // Rebuild a completely fresh declarative view with updated labels.
    let view2: Element<'_, ()> = Element::new(GroupWidget::new(
        "Form (edited)",
        vec![
            Element::new(FieldWidget::new("Work Email")),
            Element::new(FieldWidget::new("Passphrase")),
        ],
    ));

    let report = match tree.reconcile(&view2) {
        Ok(r) => r,
        Err(err) => panic!("reconcile should succeed, got: {err}"),
    };

    assert!(report.removed.is_empty());
    assert!(!report.changed);
    assert_eq!(tree.id(), root_id);
    assert_eq!(tree.children()[0].id(), child0_id);
    assert_eq!(tree.children()[1].id(), child1_id);
    assert_eq!(
        tree.children()[0].state::<FieldState>(),
        Some(&FieldState {
            caret: 5,
            scroll_x: 42.5
        })
    );
    assert_eq!(
        tree.children()[1].state::<FieldState>(),
        Some(&FieldState {
            caret: 11,
            scroll_x: 18.0
        })
    );
}

#[test]
fn reordering_keyed_siblings_preserves_state_and_ids() {
    let view1: Element<'_, ()> = Element::new(GroupWidget::new(
        "List",
        vec![
            Element::new(FieldWidget::new("First")).key(10u64),
            Element::new(FieldWidget::new("Second")).key(20u64),
            Element::new(FieldWidget::new("Third")).key("thirty"),
        ],
    ));

    let mut tree = Tree::new(&view1);
    let id_10 = tree.children()[0].id();
    let id_20 = tree.children()[1].id();
    let id_30 = tree.children()[2].id();

    for (idx, caret) in [(0, 1), (1, 2), (2, 3)] {
        if let Some(st) = tree.children_mut()[idx].state_mut::<FieldState>() {
            st.caret = caret;
        } else {
            panic!("expected FieldState at index {idx}");
        }
    }
    tree.clear_dirty();

    // Reorder: [30, 10, 20]
    let view2: Element<'_, ()> = Element::new(GroupWidget::new(
        "List",
        vec![
            Element::new(FieldWidget::new("Third")).key("thirty"),
            Element::new(FieldWidget::new("First")).key(10u64),
            Element::new(FieldWidget::new("Second")).key(20u64),
        ],
    ));

    let report = match tree.reconcile(&view2) {
        Ok(r) => r,
        Err(err) => panic!("reconcile should succeed, got: {err}"),
    };

    assert!(report.removed.is_empty());
    assert!(report.changed, "reordering must mark changed");
    assert!(tree.dirty().layout && tree.dirty().paint);

    assert_eq!(tree.children()[0].id(), id_30);
    assert_eq!(tree.children()[0].key(), Some(&ElementKey::from("thirty")));
    assert_eq!(
        tree.children()[0].state::<FieldState>().map(|s| s.caret),
        Some(3)
    );

    assert_eq!(tree.children()[1].id(), id_10);
    assert_eq!(tree.children()[1].key(), Some(&ElementKey::from(10u64)));
    assert_eq!(
        tree.children()[1].state::<FieldState>().map(|s| s.caret),
        Some(1)
    );

    assert_eq!(tree.children()[2].id(), id_20);
    assert_eq!(tree.children()[2].key(), Some(&ElementKey::from(20u64)));
    assert_eq!(
        tree.children()[2].state::<FieldState>().map(|s| s.caret),
        Some(2)
    );
}

#[test]
fn removing_widget_reports_id_and_all_descendant_ids() {
    let view1: Element<'_, ()> = Element::new(GroupWidget::new(
        "Root",
        vec![
            Element::new(GroupWidget::new(
                "BranchA",
                vec![
                    Element::new(FieldWidget::new("LeafA1")),
                    Element::new(GroupWidget::new(
                        "SubBranch",
                        vec![Element::new(FieldWidget::new("DeepLeaf"))],
                    )),
                ],
            ))
            .key("branch-a"),
            Element::new(GroupWidget::new(
                "BranchB",
                vec![Element::new(FieldWidget::new("LeafB1"))],
            ))
            .key("branch-b"),
        ],
    ));

    let mut tree = Tree::new(&view1);
    let root_id = tree.id();
    let branch_a_id = tree.children()[0].id();
    let leaf_a1_id = tree.children()[0].children()[0].id();
    let sub_branch_id = tree.children()[0].children()[1].id();
    let deep_leaf_id = tree.children()[0].children()[1].children()[0].id();
    let branch_b_id = tree.children()[1].id();
    let leaf_b1_id = tree.children()[1].children()[0].id();

    // Remove BranchA entirely; keep BranchB.
    let view2: Element<'_, ()> = Element::new(GroupWidget::new(
        "Root",
        vec![
            Element::new(GroupWidget::new(
                "BranchB",
                vec![Element::new(FieldWidget::new("LeafB1"))],
            ))
            .key("branch-b"),
        ],
    ));

    let report = match tree.reconcile(&view2) {
        Ok(r) => r,
        Err(err) => panic!("reconcile should succeed, got: {err}"),
    };

    assert!(report.changed);
    assert_eq!(
        report.removed,
        vec![branch_a_id, leaf_a1_id, sub_branch_id, deep_leaf_id]
    );
    assert!(!report.removed.contains(&root_id));
    assert!(!report.removed.contains(&branch_b_id));
    assert!(!report.removed.contains(&leaf_b1_id));
    assert_eq!(tree.children().len(), 1);
    assert_eq!(tree.children()[0].id(), branch_b_id);
    assert_eq!(tree.children()[0].children()[0].id(), leaf_b1_id);
}

#[test]
fn incompatible_widget_tag_replacement_resets_state_and_allocates_fresh_id() {
    let view1: Element<'_, ()> = Element::new(GroupWidget::new(
        "Root",
        vec![
            Element::new(FieldWidget::new("UnkeyedField")),
            Element::new(FieldWidget::new("KeyedField")).key("slot-1"),
        ],
    ));

    let mut tree = Tree::new(&view1);
    let old_unkeyed_id = tree.children()[0].id();
    let old_keyed_id = tree.children()[1].id();

    if let Some(st) = tree.children_mut()[0].state_mut::<FieldState>() {
        st.caret = 9;
    }
    if let Some(st) = tree.children_mut()[1].state_mut::<FieldState>() {
        st.caret = 4;
    }

    // Replace both FieldWidgets with ToggleWidgets (different state tags).
    let view2: Element<'_, ()> = Element::new(GroupWidget::new(
        "Root",
        vec![
            Element::new(ToggleWidget { label: "Unkeyed" }),
            Element::new(ToggleWidget { label: "Keyed" }).key("slot-1"),
        ],
    ));

    let report = match tree.reconcile(&view2) {
        Ok(r) => r,
        Err(err) => panic!("reconcile should succeed, got: {err}"),
    };

    assert!(report.changed);
    assert_eq!(report.removed, vec![old_unkeyed_id, old_keyed_id]);

    let new_unkeyed = &tree.children()[0];
    assert_ne!(new_unkeyed.id(), old_unkeyed_id);
    assert!(new_unkeyed.state::<FieldState>().is_none());
    assert_eq!(
        new_unkeyed.state::<ToggleState>(),
        Some(&ToggleState { checked: false })
    );

    let new_keyed = &tree.children()[1];
    assert_ne!(new_keyed.id(), old_keyed_id);
    assert_eq!(new_keyed.key(), Some(&ElementKey::from("slot-1")));
    assert!(new_keyed.state::<FieldState>().is_none());
    assert_eq!(
        new_keyed.state::<ToggleState>(),
        Some(&ToggleState { checked: false })
    );

    // Root-level tag replacement also resets root and reports old root + descendants.
    let old_root_id = tree.id();
    let child_ids: Vec<WidgetId> = tree.children().iter().map(Tree::id).collect();
    let leaf_root: Element<'_, ()> = Element::new(FieldWidget::new("LeafRoot"));
    let root_report = match tree.reconcile(&leaf_root) {
        Ok(r) => r,
        Err(err) => panic!("root replacement should succeed, got: {err}"),
    };
    assert!(root_report.changed);
    assert_ne!(tree.id(), old_root_id);
    assert_eq!(
        root_report.removed,
        vec![old_root_id, child_ids[0], child_ids[1]]
    );
    assert_eq!(tree.state::<FieldState>(), Some(&FieldState::default()));
}

#[test]
fn duplicate_sibling_keys_return_error_without_corrupting_tree() {
    let view1: Element<'_, ()> = Element::new(GroupWidget::new(
        "Root",
        vec![
            Element::new(FieldWidget::new("Alpha")).key("a"),
            Element::new(GroupWidget::new(
                "Nested",
                vec![Element::new(FieldWidget::new("Item1")).key(1u64)],
            ))
            .key("nested"),
        ],
    ));

    let mut tree = Tree::new(&view1);
    let alpha_id = tree.children()[0].id();
    let item1_id = tree.children()[1].children()[0].id();
    if let Some(st) = tree.children_mut()[0].state_mut::<FieldState>() {
        st.caret = 77;
    }

    // Top-level duplicate string keys.
    let dup_top: Element<'_, ()> = Element::new(GroupWidget::new(
        "Root",
        vec![
            Element::new(FieldWidget::new("One")).key("dup"),
            Element::new(FieldWidget::new("Two")).key("dup"),
        ],
    ));
    let err = tree.reconcile(&dup_top);
    assert_eq!(err, Err(ReconcileError::DuplicateKey("dup".to_owned())));

    // Deeply nested duplicate integer keys after a valid sibling — tree must stay untouched!
    let dup_nested: Element<'_, ()> = Element::new(GroupWidget::new(
        "Root",
        vec![
            Element::new(ToggleWidget { label: "Changed" }).key("a"),
            Element::new(GroupWidget::new(
                "Nested",
                vec![
                    Element::new(FieldWidget::new("X")).key(42u64),
                    Element::new(FieldWidget::new("Y")).key(42u64),
                ],
            ))
            .key("nested"),
        ],
    ));
    let err2 = tree.reconcile(&dup_nested);
    assert_eq!(err2, Err(ReconcileError::DuplicateKey("42".to_owned())));

    // Verify atomic rollback / no mutation on failure.
    assert_eq!(tree.children()[0].id(), alpha_id);
    assert_eq!(
        tree.children()[0].state::<FieldState>().map(|s| s.caret),
        Some(77)
    );
    assert_eq!(tree.children()[1].children()[0].id(), item1_id);
}

#[test]
fn borrowed_views_and_element_map_emit_messages_after_borrow_ends() {
    // Deliberately non-Clone message enums to prove Element::map never requires M: Clone.
    #[derive(Debug, PartialEq, Eq)]
    enum ChildMsg {
        Pressed(String),
    }

    #[derive(Debug, PartialEq, Eq)]
    enum SectionMsg {
        Child { section: String, label: String },
    }

    #[derive(Debug, PartialEq, Eq)]
    enum AppMsg {
        FromSection(SectionMsg),
    }

    struct AppState {
        section_name: String,
        labels: Vec<String>,
        received: Vec<AppMsg>,
    }

    let mut app = AppState {
        section_name: "Profile".to_owned(),
        labels: vec!["Ada".to_owned(), "Grace".to_owned()],
        received: Vec::new(),
    };

    let theme = Theme::default_dark();
    let constraints = Constraints::loose(Size::new(400.0, 300.0));
    let mut tree = Tree::empty();
    let first_child_id;

    // First turn: build borrowed view, reconcile, lay out, dispatch event, then drop view.
    let mut emitted: Vec<AppMsg> = Vec::new();
    {
        let section_ref: &str = &app.section_name;
        let child_elements: Vec<Element<'_, ChildMsg>> = app
            .labels
            .iter()
            .enumerate()
            .map(|(i, label)| {
                let text: &str = label.as_str();
                Element::new(
                    FieldWidget::new(text)
                        .on_press(|clicked| ChildMsg::Pressed(clicked.to_owned())),
                )
                .key(i)
            })
            .collect();

        // Map a container with keyed children twice, borrowing `section_ref` in the closure!
        let mapped_section: Element<'_, SectionMsg> =
            Element::new(GroupWidget::new(section_ref, child_elements)).map(|msg| match msg {
                ChildMsg::Pressed(label) => SectionMsg::Child {
                    section: section_ref.to_owned(),
                    label,
                },
            });
        let view: Element<'_, AppMsg> = mapped_section.map(AppMsg::FromSection);

        let report = match tree.reconcile(&view) {
            Ok(r) => r,
            Err(err) => panic!("reconcile mapped view should succeed, got: {err}"),
        };
        assert!(report.changed);
        first_child_id = Some(tree.children()[0].id());

        let ui_ctx = default_ctx(&theme);
        let layout = match view.layout(&mut tree, constraints, &ui_ctx) {
            Ok(l) => l,
            Err(err) => panic!("layout should succeed, got: {err}"),
        };

        let click = Event::PointerDown {
            pos: Point::new(10.0, 10.0),
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
        };
        let status = view.event(&mut tree, &layout, &click, &ui_ctx, &mut emitted);
        assert_eq!(status, EventStatus::Captured);
    }
    // `view` and all borrows of `app` are now dropped; we can freely mutate `app`.
    app.received.extend(emitted);
    assert_eq!(
        app.received,
        vec![AppMsg::FromSection(SectionMsg::Child {
            section: "Profile".to_owned(),
            label: "Ada".to_owned(),
        })]
    );

    // Second turn: reorder keyed children INSIDE a mapped container and verify ID + state survive!
    app.labels.reverse();
    {
        let section_ref: &str = &app.section_name;
        let child_elements: Vec<Element<'_, ChildMsg>> = vec![
            Element::new(FieldWidget::new(app.labels[0].as_str())).key(1usize),
            Element::new(FieldWidget::new(app.labels[1].as_str())).key(0usize),
        ];
        let view: Element<'_, AppMsg> = Element::new(GroupWidget::new(section_ref, child_elements))
            .map(|msg| match msg {
                ChildMsg::Pressed(label) => SectionMsg::Child {
                    section: section_ref.to_owned(),
                    label,
                },
            })
            .map(AppMsg::FromSection);

        let report = match tree.reconcile(&view) {
            Ok(r) => r,
            Err(err) => panic!("reordering inside mapped container should succeed, got: {err}"),
        };
        assert!(report.changed);
        assert!(report.removed.is_empty());
        assert_eq!(Some(tree.children()[1].id()), first_child_id);
        assert_eq!(
            tree.children()[1].state::<FieldState>().map(|s| s.caret),
            Some(1),
            "clicked field's internal state must survive reorder inside mapped container"
        );
    }

    // Duplicate keys inside a mapped container must still be caught!
    {
        let view: Element<'_, AppMsg> = Element::new(GroupWidget::new(
            "DupMapped",
            vec![
                Element::new(FieldWidget::<ChildMsg>::new("A")).key("same"),
                Element::new(FieldWidget::<ChildMsg>::new("B")).key("same"),
            ],
        ))
        .map(|msg| match msg {
            ChildMsg::Pressed(label) => SectionMsg::Child {
                section: "S".to_owned(),
                label,
            },
        })
        .map(AppMsg::FromSection);

        assert_eq!(
            tree.reconcile(&view),
            Err(ReconcileError::DuplicateKey("same".to_owned()))
        );
    }
}

#[test]
fn mixed_keyed_and_unkeyed_siblings_preserve_static_chrome() {
    let view1: Element<'_, ()> = Element::new(GroupWidget::new(
        "Page",
        vec![
            Element::new(FieldWidget::new("Header")),
            Element::new(FieldWidget::new("Row1")).key(1u64),
            Element::new(FieldWidget::new("Row2")).key(2u64),
            Element::new(FieldWidget::new("Footer")),
        ],
    ));

    let mut tree = Tree::new(&view1);
    let header_id = tree.children()[0].id();
    let row1_id = tree.children()[1].id();
    let row2_id = tree.children()[2].id();
    let footer_id = tree.children()[3].id();

    if let Some(st) = tree.children_mut()[0].state_mut::<FieldState>() {
        st.caret = 100;
    }
    if let Some(st) = tree.children_mut()[3].state_mut::<FieldState>() {
        st.caret = 200;
    }

    // Insert Row3 and reorder Row1/Row2 between unkeyed Header and Footer.
    let view2: Element<'_, ()> = Element::new(GroupWidget::new(
        "Page",
        vec![
            Element::new(FieldWidget::new("Header")),
            Element::new(FieldWidget::new("Row2")).key(2u64),
            Element::new(FieldWidget::new("Row3")).key(3u64),
            Element::new(FieldWidget::new("Row1")).key(1u64),
            Element::new(FieldWidget::new("Footer")),
        ],
    ));

    let report = match tree.reconcile(&view2) {
        Ok(r) => r,
        Err(err) => panic!("reconcile should succeed, got: {err}"),
    };

    assert!(report.changed);
    assert!(report.removed.is_empty());
    assert_eq!(tree.children()[0].id(), header_id);
    assert_eq!(
        tree.children()[0].state::<FieldState>().map(|s| s.caret),
        Some(100)
    );
    assert_eq!(tree.children()[1].id(), row2_id);
    assert_eq!(tree.children()[3].id(), row1_id);
    assert_eq!(tree.children()[4].id(), footer_id);
    assert_eq!(
        tree.children()[4].state::<FieldState>().map(|s| s.caret),
        Some(200)
    );
}

#[test]
fn operate_and_draw_traverse_mapped_tree_cleanly() {
    struct CollectFocusable {
        containers: Vec<WidgetId>,
        focusables: Vec<WidgetId>,
        bumped_carets: usize,
    }

    impl WidgetOperation for CollectFocusable {
        fn enter_container(&mut self, id: WidgetId, _bounds: Rect) -> bool {
            self.containers.push(id);
            true
        }

        fn focusable(&mut self, id: WidgetId, _bounds: Rect, _focused: bool) {
            self.focusables.push(id);
        }

        fn custom(&mut self, _id: WidgetId, _bounds: Rect, state: &mut dyn Any) {
            if let Some(field) = state.downcast_mut::<FieldState>() {
                field.caret += 10;
                self.bumped_carets += 1;
            }
        }
    }

    let view: Element<'_, u32> = Element::new(GroupWidget::new(
        "Root",
        vec![
            Element::new(FieldWidget::<u8>::new("A")),
            Element::new(FieldWidget::<u8>::new("B")),
        ],
    ))
    .map(u32::from);

    let mut tree = Tree::new(&view);
    let root_id = tree.id();
    let child_ids = [tree.children()[0].id(), tree.children()[1].id()];

    let theme = Theme::default_dark();
    let ui_ctx = default_ctx(&theme);
    let layout = match view.layout(
        &mut tree,
        Constraints::loose(Size::new(300.0, 200.0)),
        &ui_ctx,
    ) {
        Ok(l) => l,
        Err(err) => panic!("layout failed: {err}"),
    };

    let mut op = CollectFocusable {
        containers: Vec::new(),
        focusables: Vec::new(),
        bumped_carets: 0,
    };
    view.operate(&mut tree, &layout, &mut op);

    assert_eq!(op.containers, vec![root_id]);
    assert_eq!(op.focusables, child_ids);
    assert_eq!(op.bumped_carets, 2);
    assert_eq!(
        tree.children()[0].state::<FieldState>().map(|s| s.caret),
        Some(10)
    );
    assert_eq!(
        tree.children()[1].state::<FieldState>().map(|s| s.caret),
        Some(10)
    );

    // Draw into an offscreen pixmap to verify draw delegation through Element::map.
    let mut pixmap = Pixmap::new(300, 200, 1.0);
    {
        let mut canvas = pixmap.canvas();
        canvas.clear(theme.palette.bg);
        view.draw(&tree, &layout, &mut canvas, &ui_ctx);
    }
    assert_eq!(pixmap.pixel(10, 10), theme.palette.surface);
}

#[test]
fn large_keyed_list_reconciles_accurately_with_no_duplicate_removed_ids() {
    let count: u64 = 500;
    let initial: Vec<Element<'_, ()>> = (0..count)
        .map(|k| Element::new(FieldWidget::new("item")).key(k))
        .collect();
    let view1 = Element::new(GroupWidget::new("BigList", initial));
    let mut tree = Tree::new(&view1);

    let mut original_ids = Vec::with_capacity(count as usize);
    for (idx, child) in tree.children_mut().iter_mut().enumerate() {
        original_ids.push(child.id());
        if let Some(st) = child.state_mut::<FieldState>() {
            st.caret = idx;
        }
    }

    // Keep only even keys in reverse order (250 surviving, 250 removed).
    let next_children: Vec<Element<'_, ()>> = (0..count)
        .rev()
        .filter(|k| k % 2 == 0)
        .map(|k| Element::new(FieldWidget::new("item")).key(k))
        .collect();
    let view2 = Element::new(GroupWidget::new("BigList", next_children));

    let report: ReconcileReport = match tree.reconcile(&view2) {
        Ok(r) => r,
        Err(err) => panic!("large keyed reconcile failed: {err}"),
    };

    assert!(report.changed);
    assert_eq!(tree.children().len(), 250);
    assert_eq!(report.removed.len(), 250);

    // Every odd key's original ID must appear in `removed` with zero duplicates.
    let removed_set: HashSet<WidgetId> = report.removed.iter().copied().collect();
    assert_eq!(removed_set.len(), 250);
    for k in 0..count {
        let orig_id = original_ids[k as usize];
        if k % 2 == 1 {
            assert!(removed_set.contains(&orig_id));
        } else {
            assert!(!removed_set.contains(&orig_id));
        }
    }

    // Verify reversed order and preserved state for surviving even keys.
    for (pos, child) in tree.children().iter().enumerate() {
        let expected_key = count - 2 - (pos as u64) * 2;
        assert_eq!(child.id(), original_ids[expected_key as usize]);
        assert_eq!(
            child.state::<FieldState>().map(|s| s.caret),
            Some(expected_key as usize)
        );
    }

    // Verify invalidation helpers work cleanly.
    tree.clear_dirty();
    assert_eq!(tree.dirty(), Invalidation::NONE);
    tree.mark_dirty(Invalidation::PAINT);
    assert_eq!(tree.dirty(), Invalidation::PAINT);
}

#[test]
fn key_transitions_root_key_change_and_empty_placeholder_remount_cleanly() {
    struct StatelessWidget;
    impl DeclarativeWidget<()> for StatelessWidget {
        fn tag(&self) -> TypeId {
            TypeId::of::<()>()
        }

        fn size(&self) -> Size {
            Size::new(24.0, 24.0)
        }

        fn layout(
            &self,
            tree: &mut Tree,
            constraints: Constraints,
            _ctx: &UiContext<'_>,
        ) -> Result<LayoutNode, LayoutError> {
            let size = constraints.constrain(self.size());
            Ok(LayoutNode::new(
                tree.id(),
                "Stateless",
                WidgetRole::Surface,
                Rect::from_origin_size(Point::ZERO, size),
            ))
        }

        fn event(
            &self,
            _tree: &mut Tree,
            _layout: &LayoutNode,
            _event: &Event,
            _ctx: &UiContext<'_>,
            _messages: &mut dyn MessageSink<()>,
        ) -> EventStatus {
            EventStatus::Ignored
        }

        fn draw(
            &self,
            _tree: &Tree,
            _layout: &LayoutNode,
            _canvas: &mut Canvas<'_>,
            _ctx: &UiContext<'_>,
        ) {
        }
    }

    // Tree::empty() must NOT collide with a widget tagged with TypeId::of::<()>().
    let mut tree = Tree::empty();
    let placeholder_id = tree.id();
    let stateless_view = Element::new(StatelessWidget);
    let report = match tree.reconcile(&stateless_view) {
        Ok(r) => r,
        Err(err) => panic!("reconciling empty tree failed: {err}"),
    };
    assert!(report.changed);
    assert_eq!(report.removed, vec![placeholder_id]);
    assert_ne!(tree.id(), placeholder_id);

    // Changing the root's explicit key must remount even when the widget tag matches.
    let keyed_a: Element<'_, ()> = Element::new(FieldWidget::new("A")).key("root-a");
    let mut keyed_tree = Tree::new(&keyed_a);
    let id_a = keyed_tree.id();
    if let Some(st) = keyed_tree.state_mut::<FieldState>() {
        st.caret = 99;
    }

    let keyed_b: Element<'_, ()> = Element::new(FieldWidget::new("B")).key("root-b");
    let root_change = match keyed_tree.reconcile(&keyed_b) {
        Ok(r) => r,
        Err(err) => panic!("root key change reconcile failed: {err}"),
    };
    assert!(root_change.changed);
    assert_eq!(root_change.removed, vec![id_a]);
    assert_ne!(keyed_tree.id(), id_a);
    assert_eq!(keyed_tree.state::<FieldState>().map(|s| s.caret), Some(0));

    // Sibling switching unkeyed -> keyed and keyed -> unkeyed must remove the old IDs.
    let v1: Element<'_, ()> = Element::new(GroupWidget::new(
        "Switch",
        vec![
            Element::new(FieldWidget::new("Unkeyed")),
            Element::new(FieldWidget::new("Keyed")).key("k1"),
        ],
    ));
    let mut switch_tree = Tree::new(&v1);
    let old_unkeyed = switch_tree.children()[0].id();
    let old_keyed = switch_tree.children()[1].id();

    let v2: Element<'_, ()> = Element::new(GroupWidget::new(
        "Switch",
        vec![Element::new(FieldWidget::new("NowKeyed")).key("k2")],
    ));
    let r2 = match switch_tree.reconcile(&v2) {
        Ok(r) => r,
        Err(err) => panic!("switch reconcile failed: {err}"),
    };
    assert!(r2.changed);
    assert_eq!(r2.removed, vec![old_unkeyed, old_keyed]);
    assert_eq!(switch_tree.children().len(), 1);
    assert_eq!(
        switch_tree.children()[0].key(),
        Some(&ElementKey::from("k2"))
    );
}

#[test]
fn element_key_before_and_after_map_vecdeque_sink_find_and_short_circuit_operation() {
    let view1: Element<'_, String> = Element::new(GroupWidget::new(
        "Mapped",
        vec![
            Element::new(FieldWidget::new("Left").on_press(|s| format!("L:{s}")))
                .key("left")
                .map(|s| s),
            Element::new(FieldWidget::new("Right").on_press(|s| format!("R:{s}")))
                .map(|s| s)
                .key("right"),
        ],
    ));

    let mut tree = Tree::new(&view1);
    let left_id = tree.children()[0].id();
    let right_id = tree.children()[1].id();

    // Verify Tree::find and Tree::find_mut locate nested nodes.
    assert!(tree.find(left_id).is_some());
    assert!(tree.find(WidgetId::from_raw(u64::MAX)).is_none());
    if let Some(node) = tree.find_mut(right_id) {
        if let Some(st) = node.state_mut::<FieldState>() {
            st.caret = 42;
        }
    }

    // Reorder mapped siblings and verify both keys survived .map().
    let view2: Element<'_, String> = Element::new(GroupWidget::new(
        "Mapped",
        vec![
            Element::new(FieldWidget::new("Right").on_press(|s| format!("R:{s}")))
                .key("right")
                .map(|s| s),
            Element::new(FieldWidget::new("Left").on_press(|s| format!("L:{s}")))
                .map(|s| s)
                .key("left"),
        ],
    ));
    let report = match tree.reconcile(&view2) {
        Ok(r) => r,
        Err(err) => panic!("reconcile mapped keyed siblings failed: {err}"),
    };
    assert!(report.changed);
    assert!(report.removed.is_empty());
    assert_eq!(tree.children()[0].id(), right_id);
    assert_eq!(tree.children()[1].id(), left_id);
    assert_eq!(
        tree.children()[0].state::<FieldState>().map(|s| s.caret),
        Some(42)
    );

    // Emit into a VecDeque sink.
    let theme = Theme::default_light();
    let ctx = default_ctx(&theme);
    let layout = match view2.layout(&mut tree, Constraints::loose(Size::new(300.0, 200.0)), &ctx) {
        Ok(l) => l,
        Err(err) => panic!("layout failed: {err}"),
    };
    let mut queue: VecDeque<String> = VecDeque::new();
    let click = Event::PointerDown {
        pos: Point::new(5.0, 5.0),
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    };
    assert_eq!(
        view2.event(&mut tree, &layout, &click, &ctx, &mut queue),
        EventStatus::Captured
    );
    assert_eq!(queue.pop_front(), Some("R:Right".to_owned()));

    // Verify enter_container returning false skips children and exit_container.
    struct SkipAll {
        entered: usize,
        exited: usize,
        focusables: usize,
    }
    impl WidgetOperation for SkipAll {
        fn enter_container(&mut self, _id: WidgetId, _bounds: Rect) -> bool {
            self.entered += 1;
            false
        }
        fn exit_container(&mut self, _id: WidgetId, _bounds: Rect) {
            self.exited += 1;
        }
        fn focusable(&mut self, _id: WidgetId, _bounds: Rect, _focused: bool) {
            self.focusables += 1;
        }
    }
    let mut skip = SkipAll {
        entered: 0,
        exited: 0,
        focusables: 0,
    };
    view2.operate(&mut tree, &layout, &mut skip);
    assert_eq!(skip.entered, 1);
    assert_eq!(skip.exited, 0);
    assert_eq!(skip.focusables, 0);
}

#[test]
fn excess_duplicate_keys_from_initial_tree_new_are_cleaned_up_on_reconcile() {
    let dup_initial: Element<'_, ()> = Element::new(GroupWidget::new(
        "Root",
        vec![
            Element::new(FieldWidget::new("First")).key("k"),
            Element::new(FieldWidget::new("Second")).key("k"),
        ],
    ));
    let mut tree = Tree::new(&dup_initial);
    let first_id = tree.children()[0].id();
    let second_id = tree.children()[1].id();

    let clean_next: Element<'_, ()> = Element::new(GroupWidget::new(
        "Root",
        vec![Element::new(FieldWidget::new("Only")).key("k")],
    ));
    let report = match tree.reconcile(&clean_next) {
        Ok(r) => r,
        Err(err) => panic!("reconciling clean view should succeed, got: {err}"),
    };
    assert!(report.changed);
    assert_eq!(tree.children().len(), 1);
    assert_eq!(tree.children()[0].id(), first_id);
    assert_eq!(report.removed, vec![second_id]);
}
