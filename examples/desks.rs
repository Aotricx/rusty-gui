//! Run with --widget records, --proof records, or --timing.
#[path = "gallery/desks.rs"]
mod samples;
#[path = "gallery/sheet.rs"]
mod sheet;
use rusty_gui::{platform::headless::HeadlessHost, *};
use std::time::Instant;
type Host = HeadlessHost<sheet::Sample>;
fn start(h: &mut Host, from: &str, to: &str) {
    let t = h.accessibility_tree();
    let pos = |name| {
        t.find_by_name(name)
            .unwrap_or_else(|| panic!("Missing {name}"))
            .bounds
            .center()
    };
    h.dispatch(&Event::PointerDown {
        pos: pos(from),
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    });
    h.dispatch(&Event::PointerMove(pos(to)));
}
fn stage(
    key: &str,
    state: &str,
    width: u32,
    light: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let phone = width < 600;
    let w: Box<dyn Widget> = match key {
        "pivot" => {
            let mut table = samples::pivot(state);
            if state == "single" {
                table.assign(1, 3);
            }
            Box::new(table)
        }
        "shifts" => Box::new(samples::shifts(state)),
        "sheetcalc" => Box::new(samples::sheetcalc(state)),
        "inspect" => Box::new(samples::inspect(state)),
        "plan" => Box::new(samples::plan(state)),
        "records" => Box::new(samples::orders(state, 32)),
        _ => return Err("Unknown widget".into()),
    };
    let theme = if light {
        Theme::default_light()
    } else {
        Theme::default_dark()
    };
    let pad = if phone {
        theme.spacing.s3
    } else {
        theme.spacing.s6
    };
    let mut h = Host::new(
        sheet::Sample(w),
        theme,
        width,
        if phone { 780 } else { 640 },
        2.,
        phone,
    )
    .with_padding(Insets::all(pad));
    h.layout();
    match (key, state) {
        ("pivot", "drag") => start(&mut h, "Field Units", "Values"),
        ("pivot", "drill") => {
            h.click_on("Furniture · Central · 922")?;
        }
        ("pivot", "menu") => {
            h.click_on("Pivot settings")?;
        }
        ("pivot", "edit") => {
            h.click_on("Pivot settings")?;
            h.click_on("Filter records")?;
            h.type_text("Lighting");
        }

        ("shifts", "drag") => start(&mut h, "Open · Mon 12 · Events", "Aya West · Mon 12 · Free"),
        ("shifts", "edit") => {
            h.click_on("Aya West · Mon 12 · Free")?;
        }
        ("shifts", "menu") => {
            h.click_on("Shift actions")?;
        }

        ("sheetcalc", "drag") => start(&mut h, "B2 · 8", "C5 · 120"),
        ("sheetcalc", "menu") => {
            h.click_on("C2 · 42")?;
            h.click_on("Number format")?;
        }
        ("sheetcalc", "edit") => {
            h.click_on("C3 · 30")?;
            h.press_key(Key::Enter);
            h.type_text("=C2+B3");
        }

        ("inspect", "drag") => start(&mut h, "live · true", "city · \"York\""),
        ("inspect", "menu") => {
            h.click_on("Tree actions")?;
        }
        ("inspect", "edit") => {
            h.click_on("Search JSON")?;
            h.type_text("studio");
        }
        ("inspect", "") => {}
        ("inspect", "default") => {
            h.click_on("Search JSON")?;
            h.type_text("city");
            h.press_key(Key::Enter);
        }

        ("plan", "drag") => {
            let mut pos = h
                .accessibility_tree()
                .find_by_name("Move Drawings")
                .ok_or("No bar")?
                .bounds
                .center();
            h.dispatch(&Event::PointerDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
            });
            pos.x += if phone { 32. } else { 72. };
            h.dispatch(&Event::PointerMove(pos));
        }
        ("plan", "menu") => {
            h.click_on("Plan settings")?;
        }
        ("plan", "edit") => {
            for k in [Key::Tab, Key::ArrowDown, Key::ArrowDown, Key::Enter] {
                h.press_key(k);
            }
        }

        ("records", "drag") if phone => start(&mut h, "Walnut shelving", "Oak credenza"),
        ("records", "drag") => start(&mut h, "Sort Owner", "Sort Units"),
        ("records", "grouped") => {
            if phone {
                h.click_on("Walnut shelving")?;
                h.click_on("Owner options")?;
            } else {
                h.click_on("Owner options")?;
            }
            h.click_on("Group rows")?;
            h.click_on("Fold Ava Chen")?;
        }
        ("records", "filtered") => {
            h.click_on(if phone {
                "Column actions"
            } else {
                "Item options"
            })?;
            h.click_on("Filter")?;
            h.type_text("Mailbox");
            h.press_key(Key::Enter);
        }
        ("records", "menu") => {
            h.click_on(if phone {
                "Column actions"
            } else {
                "Owner options"
            })?;
        }
        ("records", "edit") => {
            if phone {
                h.click_on("Walnut shelving")?;
                h.click_on("Item")?;
            } else {
                h.press_key(Key::Tab);
                h.press_key(Key::Enter);
            }
        }
        _ => {}
    }
    let findings = h.audit();
    if !findings.is_empty() {
        return Err(format!("{key} {state} {width}: {findings:?}").into());
    }
    let mode = if light { "light" } else { "dark" };
    h.render_to_png(format!(
        ".private/evidence/{key}/{width}-{mode}-{state}.png"
    ))?;
    Ok(())
}
fn timing() {
    let mut h = HeadlessHost::new(
        samples::orders("", 100_000),
        Theme::default_dark(),
        1440,
        800,
        2.,
        false,
    );
    h.layout();
    h.record_scene();
    h.render();
    for step in [17., 36., 52., 21., 43.] {
        let now = Instant::now();
        h.dispatch(&Event::Scroll {
            pos: Point::new(250., 320.),
            delta_x: 0.,
            delta_y: step,
            modifiers: Modifiers::default(),
        });
        h.layout();
        h.record_scene();
        let scene = now.elapsed();
        let now = Instant::now();
        h.render();
        println!(
            "100k rows · wheel + layout + record {scene:?} · headless layout + raster {:?}",
            now.elapsed()
        )
    }
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some("--timing") => timing(),
        Some("--stage") => {
            let key = args.next().ok_or("Missing widget")?;
            let state = args.next().ok_or("Missing state")?;
            if !samples::SAMPLES.iter().any(|(k, _)| *k == key)
                || !state.chars().all(|c| c.is_ascii_alphabetic())
            {
                return Err("Unknown stage".into());
            }
            std::fs::create_dir_all(format!(".private/evidence/{key}"))?;
            for width in [1440, 900, 390] {
                for light in [false, true] {
                    stage(&key, &state, width, light)?
                }
            }
        }
        Some("--proof") => {
            for key in args {
                std::fs::create_dir_all(format!(".private/evidence/{key}"))?;
                for state in [
                    "default", "drag", "menu", "edit", "long", "empty", "loading",
                ] {
                    for width in [1440, 900, 390] {
                        for light in [false, true] {
                            stage(&key, state, width, light)?
                        }
                    }
                    println!("{key} {state}");
                }
            }
        }
        _ => return sheet::run_wide("Data tools", samples::SAMPLES, 1440),
    }
    Ok(())
}
