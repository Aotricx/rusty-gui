//! Reading back pixels of the last presented frame (eyedropper support).
use rusty_gui::platform::headless::HeadlessHost;
use rusty_gui::prelude::*;

fn host(scale: f32) -> HeadlessHost<Button> {
    let mut h = HeadlessHost::new(
        Button::new("Pick").with_variant(ButtonVariant::Primary),
        Theme::default_dark(),
        160,
        80,
        scale,
        false,
    );
    h.layout();
    h
}

#[test]
fn headless_host_keeps_the_last_rendered_frame() {
    let mut h = host(2.);
    assert!(h.last_frame().is_none(), "nothing rendered yet");
    let shot = h.render();
    let frame = h.last_frame().map(|f| f.data.clone());
    assert_eq!(frame.as_deref(), Some(shot.data.as_slice()));
    // Logical coordinates are scaled to physical pixels.
    assert_eq!(h.read_pixel(Point::new(1., 1.)), Some(shot.pixel(2, 2)));
    assert_eq!(h.read_pixel(Point::new(1., 1.)), Some(h.theme.palette.bg));
    // Outside the frame is None, not a transparent colour.
    assert_eq!(h.read_pixel(Point::new(160., 10.)), None);
    assert_eq!(h.read_pixel(Point::new(-1., 10.)), None);
    assert_eq!(h.read_pixel(Point::new(f32::NAN, 10.)), None);
}

#[test]
fn window_handle_publishes_frames_only_when_capture_is_enabled() {
    let mut h = host(2.);
    let handle = h.handle();
    assert!(!handle.frame_capture());
    h.render();
    assert!(handle.last_frame().is_none(), "capture is off by default");

    handle.set_frame_capture(true);
    assert!(handle.frame_capture());
    // Enabling capture asks the loop for a redraw so a frame arrives promptly.
    assert!(h.pump_wakes().is_some_and(|r| r.needs_repaint));
    let shot = h.render();
    let frame = handle.last_frame();
    assert_eq!(
        frame.as_ref().map(|f| f.data.as_slice()),
        Some(shot.data.as_slice())
    );
    let button = h.layout().bounds.center();
    let from_handle = handle.read_pixel(button);
    assert_eq!(
        from_handle,
        Some(shot.pixel((button.x * 2.) as u32, (button.y * 2.) as u32))
    );
    assert_ne!(from_handle, Some(h.theme.palette.bg));

    // A later frame replaces the snapshot; earlier snapshots are unaffected.
    h.theme = Theme::default_light();
    let light = h.render();
    assert_ne!(light.data, shot.data);
    assert_eq!(handle.last_frame().map(|f| f.data), Some(light.data));
    assert_eq!(frame.map(|f| f.data), Some(shot.data));

    handle.set_frame_capture(false);
    assert!(
        handle.last_frame().is_none(),
        "disabling drops the retained frame"
    );
}

#[test]
fn canvas_reads_back_what_it_painted() {
    let mut pixmap = Pixmap::new(40, 40, 2.);
    let mut canvas = pixmap.canvas_at(Point::new(100., 100.));
    let ink = Color::rgb(12, 200, 99);
    canvas.fill_rect(Rect::new(100., 100., 20., 20.), ink);
    assert_eq!(canvas.read_pixel(Point::new(110., 110.)), Some(ink));
    assert_ne!(canvas.read_pixel(Point::new(130., 130.)), Some(ink));
    assert_eq!(
        canvas.read_pixel(Point::new(99., 99.)),
        None,
        "outside the pixmap"
    );
}
