//! In-memory project shared by portable and desktop hosts.
use rusty_gui::{markdown::Language, scene::ImageData, *};

fn landscape(t: &Theme, variant: usize) -> FileContent {
    let [sky, sun, hill, water] = [0, 1, 6, 2].map(|i| data_color(t, i + variant));
    let (width, height) = (480, 300);
    let mut pixels = Vec::with_capacity(width * height * 4);
    let disc = t.palette.surface.mix(sun, 0.4);
    let (far, shore) = (hill.mix(sky, 0.5), water.mix(t.palette.surface, 0.48));
    // Where the two hills begin depends on the column.
    let columns: Vec<(f32, [f32; 2])> = (0..width)
        .map(|i| {
            let x = i as f32 / width as f32;
            let phase = x * 8. + variant as f32;
            let hills = [
                0.47 + 0.12 * phase.sin(),
                0.53 + 0.08 * (phase * 1.55).cos(),
            ];
            (x, hills)
        })
        .collect();
    for j in 0..height {
        let y = j as f32 / height as f32;
        let horizon = sky.mix(sun, y * 1.5);
        let lake = water.mix(sky, (y - 0.61) * 2.);
        for &(x, hills) in &columns {
            let mut color = horizon;
            if ((x - 0.67) * 1.6).powi(2) + (y - 0.33).powi(2) < 0.016 {
                color = disc;
            }
            if y > hills[0] {
                color = hill;
            }
            if y > hills[1] {
                color = far;
            }
            if y > 0.61 {
                color = lake;
            }
            if y > 0.38 + x * 0.83 || y > 0.49 + (1. - x) * 1.3 {
                color = shore;
            }
            pixels.extend_from_slice(&[color.r, color.g, color.b, color.a]);
        }
    }
    ImageData::new(width as u32, height as u32, pixels).map_or(FileContent::Unknown, |image| {
        FileContent::Image(image.into())
    })
}

pub(crate) fn sample(t: &Theme) -> FileBrowser {
    use BrowserEntry as Entry;
    let text = |name: &str, content: &str| {
        Entry::file(
            name,
            format!("{} B", content.len()),
            FileContent::Text(content.into()),
        )
        .with_modified("Jun 14")
    };
    let mut view=FileBrowser::new("Workspace",vec![
        Entry::folder("Atlas",vec![
            Entry::folder("Design",vec![
                Entry::folder("Drafts",vec![text("Palette.txt","Lagoon, sand and deep water")]),
                Entry::file("Summit.png","94 KB",landscape(t,3)).with_modified("Jun 17"),
            ]).with_modified("Jun 18"),
            Entry::folder("Research",vec![text("Stations.txt","North pier\nMarina\nInlet"),text("Survey.txt","Check depths at low tide.")]).with_modified("Jun 16"),
            Entry::file("Lagoon.png","108 KB",landscape(t,0)).with_modified("Today"),
            Entry::file("Notes.md","1 KB",FileContent::Markdown("# Field notes\n\n## North shore\n\nWe mapped the inlet at low tide. The team logged **84 observations** at three stations.\n\n- Merge the latest depth readings\n- Compare the two survey routes\n- Export the final map".into())).with_modified("Today"),
            Entry::file("Reef.png","86 KB",landscape(t,4)).with_modified("Jun 18"),
            text("stations.csv","Station,Depth (m),Samples\nNorth pier,4.2,32\nMarina,5.3,30\nInlet,8.5,22"),
            Entry::file("tide.rs","216 B",FileContent::Code(Language::Rust,"/// Depth above the survey datum.\nfn depth(level: f32, offset: f32) -> f32 {\n    (level - offset).max(0.0)\n}".into())).with_modified("Jun 17"),
            Entry::file("Survey.zip","3.6 MB",FileContent::Unknown).with_modified("Jun 16")
        ]),
        Entry::folder("Downloads",vec![text("Welcome.txt","Your downloads appear here.")]),
        Entry::folder("Pictures",vec![Entry::file("Cliffs.png","98 KB",landscape(t,2))]),
        Entry::folder("Archive",vec![]),
    ]);
    view.open("Workspace/Atlas");
    view
}
