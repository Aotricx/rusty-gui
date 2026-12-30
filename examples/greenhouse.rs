//! A rolling view of a simulated sensor. Run with --light or --compact.
use rusty_gui::{platform::headless::HeadlessHost, prelude::*};

fn sample(n: usize) -> (f32, f32) {
    let x = n as f32;
    (
        18. + 3. * (x / 6.).sin(),
        65. + 8. * (x / 8.).cos() + (x * 2.).sin(),
    )
}

/// Builds the window with the requested initial appearance.
pub fn page(dark: bool) -> WindowRoot<Column> {
    // Use the reading number as its ID, even as it moves down the table.
    let mut latest = 10_000;
    let rows = |end| {
        (end - 9999..=end)
            .rev()
            .map(|n| {
                let (air, humidity) = sample(n);
                TableRow::new(
                    n.to_string(),
                    vec![
                        format!("{n:05}"),
                        format!("{air:.1}"),
                        format!("{humidity:.1}"),
                    ],
                )
            })
            .collect()
    };
    let columns = vec![
        TableColumn::new("id", "Reading"),
        TableColumn::new("air", "Air °C"),
        TableColumn::new("humidity", "RH %"),
    ];
    let table = shared(Table::new(columns, rows(latest)).with_label("Last 10,000 readings"));
    let trends = |end| {
        (end - 39..=end)
            .map(sample)
            .map(|(a, b)| (Some(a), Some(b)))
            .unzip()
    };
    let (air, humidity) = trends(latest);
    let temp = shared(Sparkline::new(air).with_label("Air temperature"));
    let rh = shared(Sparkline::new(humidity).with_label("Relative humidity"));
    let start = shared(Button::new("Start").with_variant(ButtonVariant::Primary));
    let page = Column::new()
        .push(
            Row::new()
                .with_align(Alignment::Center)
                .push_sized(
                    Text::new("Greenhouse")
                        .with_scale(1.5)
                        .weight(FontWeight::SemiBold),
                    Sizing::new(Length::Fill, Length::Shrink),
                )
                .push(start.clone()),
        )
        .push(SectionTitle::new("Air temperature · °C"))
        .push_sized(temp.clone(), Sizing::new(Length::Fill, Length::Shrink))
        .push(SectionTitle::new("Relative humidity · %"))
        .push_sized(rh.clone(), Sizing::new(Length::Fill, Length::Shrink))
        .push_sized(table.clone(), Sizing::fill());
    let mut running = false;
    let mut elapsed = 0.;
    WindowRoot::new(page)
        .with_theme(Theme::dark_if(dark))
        .on_event(move |screen, event| {
            if start.borrow_mut().was_clicked() {
                running = !running;
                start
                    .borrow_mut()
                    .set_label(if running { "Pause" } else { "Start" });
            }
            if !running {
                return;
            }
            // Ask for time while running. Repaint only when a sample arrives.
            screen.request_tick();
            if let Event::Tick { dt_ms } = event {
                elapsed += dt_ms;
                if elapsed >= 1000. {
                    elapsed %= 1000.;
                    latest += 1;
                    let (a, b) = trends(latest);
                    temp.borrow_mut().set_values(a);
                    rh.borrow_mut().set_values(b);
                    table.borrow_mut().set_rows(rows(latest));
                    screen.repaint();
                }
            }
        })
}

fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args().collect();
    let dark = !args.iter().any(|a| a == "--light");
    let compact = args.iter().any(|a| a == "--compact");
    let (width, height) = if compact { (390, 720) } else { (640, 560) };
    let theme = Theme::dark_if(dark);
    if let Some(i) = args.iter().position(|a| a == "--snapshot") {
        let file = args.get(i + 1).ok_or("--snapshot needs a file name")?;
        let mut host = HeadlessHost::new(page(dark), theme, width, height, 2., compact);
        host.render_to_png(file).map_err(|e| e.to_string())?;
        return Ok(());
    }
    run_window(
        WindowConfig::desktop("Greenhouse", width, height, theme),
        page(dark),
    )
}
