//! Portal placement, interaction boundaries and modal focus lifecycle.
use rusty_gui::input::FocusableEntry;
use rusty_gui::overlay::AnchorPlacement::*;
use rusty_gui::overlay::{
    AnchorPlacement, OverlayManager, OverlayPortal, PlacementRequest, compute_placement,
};
use rusty_gui::{LayerKind, Point, Rect, Size, WidgetId};

fn id(n: u64) -> WidgetId {
    WidgetId::from_raw(n)
}

fn request(preferred: AnchorPlacement, x: f32, y: f32) -> PlacementRequest {
    PlacementRequest {
        anchor: Rect::new(x, y, 32., 32.),
        overlay_size: Size::new(80., 48.),
        viewport: Rect::new(20., 40., 320., 240.),
        preferred,
        offset: 4.,
        margin: 8.,
    }
}

#[test]
fn flips_on_all_four_edges_preserving_alignment_and_gap() {
    for (from, to, x, y, left, top) in [
        (BottomStart, TopStart, 120., 232., 120., 180.),
        (BottomEnd, TopEnd, 120., 232., 72., 180.),
        (TopStart, BottomStart, 120., 48., 120., 84.),
        (TopEnd, BottomEnd, 120., 48., 72., 84.),
        (RightStart, LeftStart, 296., 100., 212., 100.),
        (LeftStart, RightStart, 28., 100., 64., 100.),
    ] {
        let result = compute_placement(request(from, x, y));
        assert_eq!(result.resolved, to);
        assert!(result.flipped);
        assert!(!result.shifted);
        assert_eq!(result.bounds, Rect::new(left, top, 80., 48.));
    }
}

#[test]
fn cross_axis_shifts_respect_viewport_origin_and_margins() {
    for (side, x, y, left, top) in [
        (BottomStart, 300., 100., 252., 136.),
        (TopEnd, 28., 100., 28., 48.),
        (LeftStart, 200., 250., 116., 224.),
        (RightStart, 100., 40., 136., 48.),
    ] {
        let result = compute_placement(request(side, x, y));
        assert_eq!(result.resolved, side);
        assert!(!result.flipped);
        assert!(result.shifted);
        assert_eq!(result.bounds, Rect::new(left, top, 80., 48.));
    }
}

#[test]
fn oversized_content_and_impossible_margins_are_bounded() {
    let mut req = request(Center, 40., 60.);
    assert_eq!(
        compute_placement(req).bounds,
        Rect::new(140., 136., 80., 48.)
    );
    req.overlay_size = Size::new(500., 500.);
    for side in [Center, BottomStart, TopEnd, LeftStart, RightStart] {
        req.preferred = side;
        assert_eq!(
            compute_placement(req).bounds,
            Rect::new(28., 48., 304., 224.)
        );
    }
    req.viewport = Rect::new(20., 40., 6., 4.);
    assert_eq!(compute_placement(req).bounds, Rect::new(23., 42., 0., 0.));
}

#[test]
fn neither_side_fits_uses_more_space_and_stays_inside() {
    let mut req = request(BottomStart, 120., 180.);
    req.overlay_size.height = 180.;
    let result = compute_placement(req);
    assert!(result.flipped && result.shifted);
    assert_eq!(result.resolved, TopStart);
    assert_eq!(result.bounds, Rect::new(120., 48., 80., 180.));
}

#[test]
fn scrolled_anchor_updates_both_trigger_and_content_without_raising_layer() {
    let mut overlays = OverlayManager::new();
    let mut req = request(BottomStart, 60., 160.);
    let initial = overlays.open_popover(id(1), req);
    overlays.open_popover(id(2), request(TopStart, 240., 180.));
    req.anchor.y -= 100.;
    let moved = overlays.reposition(id(1), req);
    assert_eq!(moved, Some(compute_placement(req)));
    assert_eq!(overlays.handle_escape(), Some(id(2)));
    assert_eq!(
        overlays.handle_pointer_down(req.anchor.center()),
        (None, false)
    );
    assert_eq!(
        overlays.handle_pointer_down(Point::new(64., 100.)),
        (None, false)
    );
    assert_eq!(
        overlays.handle_pointer_down(initial.bounds.center()),
        (Some(id(1)), false)
    );
}

#[test]
fn nested_presses_and_escape_dismiss_one_interactive_layer_at_a_time() {
    let mut overlays = OverlayManager::new();
    let modal = overlays.open_modal(id(1), request(Center, 60., 60.));
    overlays.open_popover(id(2), request(BottomStart, 60., 80.));
    overlays.open_popover(id(3), request(RightStart, 60., 80.));
    overlays.open_tooltip(id(4), request(TopStart, 60., 80.));
    assert_eq!(
        overlays.handle_pointer_down(Point::ZERO),
        (Some(id(3)), true)
    );
    assert_eq!(overlays.handle_escape(), Some(id(2)));
    assert_eq!(
        overlays.handle_pointer_down(modal.bounds.center()),
        (None, false)
    );
    assert_eq!(
        overlays.handle_pointer_down(Point::ZERO),
        (Some(id(1)), true)
    );
    assert_eq!(overlays.handle_escape(), None);
    assert_eq!(overlays.handle_pointer_down(Point::ZERO), (None, false));
    assert!(overlays.close(id(4)));
    assert!(!overlays.close(id(4)));
}

#[test]
fn passive_tooltip_does_not_make_a_single_popover_consume_outside_clicks() {
    let mut overlays = OverlayManager::new();
    overlays.open_popover(id(1), request(BottomStart, 60., 80.));
    let tip = overlays.open_tooltip(id(2), request(TopStart, 220., 180.));
    assert_eq!(
        overlays.handle_pointer_down(tip.bounds.center()),
        (Some(id(1)), false)
    );
    assert_eq!(
        overlays.handle_pointer_down(tip.bounds.center()),
        (None, false)
    );
}

#[test]
fn nondismissible_modal_blocks_underlying_escape_and_presses() {
    let mut overlays = OverlayManager::new();
    overlays.open_modal(id(1), request(Center, 60., 60.));
    let mut locked = OverlayPortal::new(id(2), LayerKind::Modal, request(Center, 60., 60.));
    locked.dismiss_on_escape = false;
    locked.dismiss_on_outside = false;
    overlays.open(locked);
    assert_eq!(overlays.handle_escape(), None);
    assert_eq!(overlays.handle_pointer_down(Point::ZERO), (None, true));
    assert!(overlays.close(id(2)));
    assert_eq!(overlays.handle_escape(), Some(id(1)));
}

fn with_focus() -> OverlayManager {
    let mut overlays = OverlayManager::new();
    for (n, scope) in [
        (1, None),
        (2, Some(id(10))),
        (3, Some(id(10))),
        (4, Some(id(11))),
    ] {
        overlays.focus_mut().register(FocusableEntry {
            id: id(n),
            enabled: true,
            scope,
        });
    }
    overlays.focus_mut().focus(id(1));
    overlays
}

#[test]
fn modal_focus_survives_popovers_and_restores_on_escape_and_outside_click() {
    let mut overlays = with_focus();
    let req = request(Center, 60., 60.);
    overlays.open_modal(id(10), req);
    assert_eq!(overlays.focus().focused(), Some(id(2)));
    assert_eq!(overlays.focus_mut().tab_prev(), Some(id(3)));
    overlays.open_popover(id(20), request(TopEnd, 140., 150.));
    assert_eq!(overlays.handle_escape(), Some(id(20)));
    assert_eq!(overlays.focus().focused(), Some(id(3)));
    overlays.open_modal(id(11), req);
    assert_eq!(overlays.focus_mut().tab_next(), Some(id(4)));
    assert!(!overlays.focus_mut().focus(id(1)));
    assert_eq!(overlays.handle_escape(), Some(id(11)));
    assert_eq!(overlays.focus().focused(), Some(id(3)));
    assert_eq!(
        overlays.handle_pointer_down(Point::ZERO),
        (Some(id(10)), true)
    );
    assert_eq!(overlays.focus().focused(), Some(id(1)));
}

#[test]
fn repeated_open_and_out_of_order_close_preserve_active_modal_and_restore_chain() {
    let mut overlays = with_focus();
    let req = request(Center, 60., 60.);
    overlays.open_modal(id(10), req);
    overlays.open_modal(id(10), req);
    overlays.open_modal(id(11), req);
    assert!(overlays.close(id(10)));
    assert_eq!(overlays.focus().focused(), Some(id(4)));
    assert_eq!(overlays.focus_mut().tab_next(), Some(id(4)));
    assert!(overlays.close(id(11)));
    assert_eq!(overlays.focus().focused(), Some(id(1)));
}

#[test]
fn removal_clears_portals_and_does_not_restore_a_removed_trigger() {
    let mut overlays = with_focus();
    overlays.open_modal(id(10), request(Center, 60., 60.));
    overlays.open_popover(id(20), request(TopEnd, 140., 150.));
    overlays.on_widgets_removed(&[id(1), id(10), id(20)]);
    assert_eq!(overlays.focus().focused(), None);
    assert_eq!(overlays.handle_escape(), None);
    assert_eq!(overlays.handle_pointer_down(Point::ZERO), (None, false));
}

#[test]
fn locked_popover_above_a_modal_cannot_expose_the_background() {
    let mut overlays = OverlayManager::new();
    let modal = overlays.open_modal(id(1), request(Center, 60., 60.));
    let mut popup = OverlayPortal::new(id(2), LayerKind::Popover, request(BottomStart, 60., 60.));
    popup.dismiss_on_outside = false;
    let menu = overlays.open(popup);
    overlays.open_tooltip(id(3), request(RightStart, 190., 180.));
    assert_eq!(
        overlays.handle_pointer_down(menu.bounds.center()),
        (None, false)
    );
    assert_eq!(
        overlays.handle_pointer_down(modal.bounds.center()),
        (None, false)
    );
    assert_eq!(overlays.handle_pointer_down(Point::ZERO), (None, true));
    assert_eq!(overlays.top_interactive(), Some(id(2)));
}
#[test]
fn locked_popover_does_not_pass_modal_border_clicks_through() {
    let mut overlays = OverlayManager::new();
    let modal = overlays.open_modal(id(1), request(Center, 0., 0.));
    let mut pop = OverlayPortal::new(id(2), LayerKind::Popover, request(BottomStart, 48., 60.));
    pop.dismiss_on_outside = false;
    overlays.open(pop);
    let p = Point::new(modal.bounds.right(), modal.bounds.center().y);
    assert_eq!(overlays.handle_pointer_down(p), (None, true));
    assert_eq!(
        overlays.handle_pointer_down(Point::new(p.x - 0.25, p.y)),
        (None, false)
    );
}
