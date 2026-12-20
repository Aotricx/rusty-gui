//! Export a no-script website alongside the interactive gallery.
use rusty_gui::{
    IconName,
    platform::site::{Block as B, Field, InvalidUrl, Method, Page},
};
use std::{env, fs, path::PathBuf};

/// The website can be served from any subdirectory with its assets and the gallery.
pub fn site() -> Result<Page, InvalidUrl> {
    const SECTIONS: [(&str, &str); 9] = [
        ("controls", "Controls"),
        ("themes", "Themes"),
        ("surfaces", "Surfaces"),
        ("data", "Data & activity"),
        ("overlays", "Overlays"),
        ("composers", "Composers"),
        ("files", "Files"),
        ("calendar", "Calendar"),
        ("email", "Email"),
    ];
    let intro = B::grid([
        B::stack([
            B::eyebrow("Rusty GUI / Component library"),
            B::heading(1, "A field guide to Rust widgets"),
            B::paragraph(
                "Explore the controls, layouts and interactions that make up a Rusty GUI app. Try each one in your browser.",
            ),
        ]),
        B::card([
            B::icon(IconName::Sliders),
            B::heading(2, "Interactive gallery"),
            B::form(
                Method::Get,
                "./index.html",
                [Field::select("section", "Start with", SECTIONS)],
                "Open gallery →",
            )?,
        ]),
    ]);
    let examples = B::section(
        "examples",
        [
            B::heading(2, "Try a workflow"),
            B::grid([
                B::card([
                    B::icon(IconName::Edit),
                    B::heading(3, "Write a message"),
                    B::paragraph(
                        "Compare compact chat inputs with larger editors and attachment controls.",
                    ),
                    B::link("Explore composers →", "./index.html?section=composers")?,
                ]),
                B::card([
                    B::icon(IconName::Calendar),
                    B::heading(3, "Plan a meeting"),
                    B::paragraph(
                        "Move between dates and review a team’s schedule in the calendar.",
                    ),
                    B::link("Explore calendars →", "./index.html?section=calendar")?,
                ]),
                B::card([
                    B::icon(IconName::Folder),
                    B::heading(3, "Review a file"),
                    B::paragraph(
                        "See how previews, file cards and attachment pills fit different spaces.",
                    ),
                    B::link("Explore files →", "./index.html?section=files")?,
                ]),
            ]),
        ],
    );
    Ok(Page::new("Rusty GUI · Component library","Browse the Rusty GUI widget gallery and try forms, file previews, calendars and message editors.",[
        intro,examples,
        B::section("build",[
            B::heading(2,"Build locally"),
            B::details("Run the desktop gallery",[
                B::paragraph("From the repository root, run the gallery with the Controls section selected."),
                B::code("./scripts/dev.sh preview gallery -- --section controls"),
            ]),
            B::details("Generate this HTML page",[
                B::paragraph("Export the page and stylesheet to a static directory. Place the interactive gallery alongside them as index.html."),
                B::code("RUSTY_GUI_LOCAL=1 ./scripts/dev.sh cargo run --example site -- .private/www/site.html"),
            ]),
        ]),
    ]).with_header([
        B::paragraph("Rusty GUI"),
        B::navigation("Guide",[
            B::link("Examples","#examples")?,
            B::link("Build","#build")?,
            B::link("Source ↗","https://github.com/Aotricx/rusty-gui")?,
        ]),
    ]).with_footer([
        B::paragraph("Built with Rusty GUI"),
        B::link("Back to top ↑","#content")?,
    ]))
}

/// Write the HTML file and its same-directory stylesheet.
pub fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = PathBuf::from(
        env::args_os()
            .nth(1)
            .ok_or("Provide an output path ending in .html")?,
    );
    if path.extension().and_then(|s| s.to_str()) != Some("html") {
        return Err("Expected an .html output path".into());
    }
    let page = site()?;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    fs::write(path.with_file_name("site.css"), page.stylesheet())?;
    fs::write(&path, page.render_external("./site.css")?)?;
    Ok(())
}
