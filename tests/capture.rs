//! Screen capture composition, cropping and errors against a fake source, plus a live check.
use rusty_gui::Pixmap;
use rusty_gui::Rect;
use rusty_gui::platform::capture::*;

struct Fake {
    displays: Vec<(DisplayInfo, [u8; 4])>,
    deny: bool,
}

fn display(id: u32, x: f32, y: f32, w: f32, h: f32, scale: f32) -> DisplayInfo {
    DisplayInfo {
        id,
        name: format!("D{id}"),
        bounds: Rect::new(x, y, w, h),
        scale,
        primary: id == 1,
    }
}

impl ScreenSource for Fake {
    fn displays(&self) -> Result<Vec<DisplayInfo>, CaptureError> {
        Ok(self.displays.iter().map(|(d, _)| d.clone()).collect())
    }
    fn windows(&self) -> Result<Vec<WindowInfo>, CaptureError> {
        Ok(Vec::new())
    }
    fn capture_one(&self, target: &CaptureTarget) -> Result<Pixmap, CaptureError> {
        if self.deny {
            return Err(CaptureError::PermissionDenied);
        }
        let CaptureTarget::Display(id) = target else {
            return Err(CaptureError::NotFound);
        };
        let (d, color) = self
            .displays
            .iter()
            .find(|(d, _)| d.id == *id)
            .ok_or(CaptureError::NotFound)?;
        let mut p = Pixmap::new(d.bounds.width as u32, d.bounds.height as u32, d.scale);
        // Left half is the colour, right half is darker, so crops can be told apart.
        for y in 0..p.height {
            for x in 0..p.width {
                let i = ((y * p.width + x) * 4) as usize;
                let shade = if x < p.width / 2 { 0 } else { 100 };
                p.data[i] = color[0].saturating_sub(shade);
                p.data[i + 1] = color[1];
                p.data[i + 2] = color[2];
                p.data[i + 3] = 255;
            }
        }
        Ok(p)
    }
}

fn two_displays() -> Fake {
    Fake {
        displays: vec![
            (display(1, 0.0, 0.0, 100.0, 50.0, 1.0), [200, 10, 10, 255]),
            (display(2, 100.0, 0.0, 60.0, 50.0, 1.0), [10, 10, 200, 255]),
        ],
        deny: false,
    }
}

fn px(p: &Pixmap, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * p.width + x) * 4) as usize;
    [p.data[i], p.data[i + 1], p.data[i + 2], p.data[i + 3]]
}

#[test]
fn screen_composes_every_display_in_desktop_space() {
    let shot = capture_with(&two_displays(), &CaptureTarget::Screen).unwrap();
    assert_eq!((shot.width, shot.height), (160, 50));
    assert_eq!(px(&shot, 0, 0)[0], 200);
    assert_eq!(px(&shot, 60, 10)[0], 100);
    assert_eq!(px(&shot, 100, 0)[2], 200, "second display starts at x=100");
    assert_eq!(px(&shot, 159, 49)[3], 255);
}

#[test]
fn region_crops_across_displays_and_clips_to_the_desktop() {
    let src = two_displays();
    let shot = capture_with(
        &src,
        &CaptureTarget::Region(Rect::new(90.0, 10.0, 20.0, 10.0)),
    )
    .unwrap();
    assert_eq!((shot.width, shot.height), (20, 10));
    assert_eq!(px(&shot, 0, 0)[0], 100, "right half of display 1");
    assert_eq!(
        px(&shot, 10, 0)[2],
        200,
        "half-open edge: x=100 belongs to display 2"
    );
    // Hanging off the right edge: only the covered part remains.
    let clipped = capture_with(
        &src,
        &CaptureTarget::Region(Rect::new(150.0, 0.0, 50.0, 50.0)),
    )
    .unwrap();
    assert_eq!((clipped.width, clipped.height), (10, 50));
}

#[test]
fn region_outside_every_display_is_not_found() {
    let src = two_displays();
    for r in [
        Rect::new(500.0, 500.0, 10.0, 10.0),
        Rect::new(0.0, 0.0, 0.0, 10.0),
    ] {
        assert_eq!(
            capture_with(&src, &CaptureTarget::Region(r)).unwrap_err(),
            CaptureError::NotFound
        );
    }
}

#[test]
fn mixed_scales_compose_at_the_highest_scale() {
    let src = Fake {
        displays: vec![
            (display(1, 0.0, 0.0, 40.0, 20.0, 2.0), [200, 0, 0, 255]),
            (display(2, 40.0, 0.0, 40.0, 20.0, 1.0), [0, 0, 200, 255]),
        ],
        deny: false,
    };
    let shot = capture_with(&src, &CaptureTarget::Screen).unwrap();
    assert_eq!(shot.scale_factor, 2.0);
    assert_eq!((shot.width, shot.height), (160, 40));
    assert_eq!(px(&shot, 10, 10)[0], 200);
    assert!(px(&shot, 140, 20)[2] > 150, "1x display is scaled up");
}

#[test]
fn errors_pass_through_and_display_text() {
    let mut src = two_displays();
    src.deny = true;
    assert_eq!(
        capture_with(&src, &CaptureTarget::Screen).unwrap_err(),
        CaptureError::PermissionDenied
    );
    assert_eq!(
        capture_with(&two_displays(), &CaptureTarget::Display(9)).unwrap_err(),
        CaptureError::NotFound
    );
    assert!(
        CaptureError::PermissionDenied
            .to_string()
            .contains("permission")
    );
    let none = Fake {
        displays: vec![],
        deny: false,
    };
    assert_eq!(
        capture_with(&none, &CaptureTarget::Screen).unwrap_err(),
        CaptureError::NotFound
    );
}

/// Lists the real displays and windows and, when the OS grants it, captures real pixels.
/// Writes the evidence PNG when `RUSTY_GUI_CAPTURE_EVIDENCE` names a path.
#[test]
fn system_screen_lists_and_captures_when_permitted() {
    let screen = SystemScreen::new();
    let Ok(displays) = screen.displays() else {
        eprintln!("skipped: no display server");
        return;
    };
    assert!(!displays.is_empty());
    assert!(displays[0].primary && displays[0].bounds.width > 0.0 && displays[0].scale >= 1.0);
    for d in &displays {
        let free = screen.work_area(d);
        assert_eq!(free.intersection(&d.bounds), Some(free));
        assert!(free.width > 0.0 && free.height > 0.0);
    }
    if let Ok(windows) = screen.windows() {
        for w in &windows {
            assert!(w.bounds.width >= 0.0 && !w.owner.is_empty() || w.owner_pid == 0);
        }
    }
    if !screen_capture_permitted() {
        eprintln!("skipped capture: screen capture is not permitted for this process");
        assert_eq!(
            screen.capture(&CaptureTarget::Screen).err(),
            Some(CaptureError::PermissionDenied)
        );
        return;
    }
    let shot = screen.capture(&CaptureTarget::Screen).unwrap();
    assert!(shot.width > 0 && shot.data.iter().any(|b| *b != 0));
    let d = &displays[0];
    let region = screen
        .capture(&CaptureTarget::Region(Rect::new(
            d.bounds.x, d.bounds.y, 64.0, 64.0,
        )))
        .unwrap();
    assert_eq!(region.width, (64.0 * region.scale_factor) as u32);
    if let Ok(windows) = screen.windows() {
        let big = windows.iter().find(|w| {
            w.layer == 0 && w.on_screen && w.bounds.width > 100.0 && w.bounds.height > 100.0
        });
        if let Some(w) = big {
            let one = screen.capture(&CaptureTarget::Window(w.id)).unwrap();
            assert!(one.width as f32 >= w.bounds.width * 0.9 && one.data.iter().any(|b| *b != 0));
        }
    }
    if let Some(path) = std::env::var_os("RUSTY_GUI_CAPTURE_EVIDENCE") {
        let area = Rect::new(d.bounds.x, d.bounds.y, 640.0, 360.0);
        let crop = screen.capture(&CaptureTarget::Region(area)).unwrap();
        rusty_gui::png::write_png(path, &crop).unwrap();
    }
}
