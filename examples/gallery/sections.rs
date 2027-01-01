// Stable route, full caption and narrow caption.
pub(crate) const SECTIONS: [(&str, &str, &str); 32] = [
    ("themes", "Themes", "Style"),
    ("controls", "Controls", "Input"),
    ("surfaces", "Surfaces", "Cards"),
    ("data", "Activity", "Data"),
    ("overlays", "Overlays", "Float"),
    ("composers", "Composers", "Chat"),
    ("files", "Files", "Files"),
    ("calendar", "Calendar", "Dates"),
    ("email", "Email", "Mail"),
    ("runs", "Runs", "Runs"),
    ("desktop", "Desktop", "Desk"),
    ("code", "Code", "Code"),
    ("browser", "Browser", "Tree"),
    ("characters", "Characters", "Pals"),
    ("workbench", "AI", "AI"),
    ("media", "Media", "Play"),
    ("voice", "Voice", "Voice"),
    ("figures", "Figures", "Dials"),
    ("fields", "Fields", "Fields"),
    ("guides", "Guides", "Tour"),
    ("studio", "Studio", "Make"),
    ("agents", "Agents at work", "Agents"),
    ("charts", "Charts", "Plots"),
    ("scenes", "Scenes", "Sky"),
    ("glance", "Glance", "Look"),
    ("parts", "App parts", "Parts"),
    ("booking", "Booking app", "Book"),
    ("craft", "Creative tools", "Create"),
    ("film", "Film studio", "Film"),
    ("day", "Daily app", "Day"),
    ("desks", "Data tools", "Tools"),
    ("scene3d", "3D view", "3D"),
];

/// The gallery in parts, for a page that shows one section and should not load all others with it.
/// `scripts/docs.sh` builds one program for each. What is not named here is in `base`.
#[allow(dead_code)]
pub(crate) const PARTS: [(&str, &[&str]); 7] = [
    ("base", &[]),
    ("desks", &["desks"]),
    ("cards", &["glance", "day"]),
    // Shelves of the cards. Those not named here stay with `glance`.
    (
        "feeds",
        &[
            "glance-watch",
            "glance-science",
            "glance-music",
            "glance-play",
            "glance-field",
            "glance-worlds",
            "glance-updates",
        ],
    ),
    ("tools", &["craft", "film"]),
    ("work", &["workbench", "agents", "voice", "guides"]),
    (
        "shows",
        &[
            "characters",
            "figures",
            "fields",
            "studio",
            "charts",
            "scenes",
            "scene3d",
            "parts",
            "booking",
        ],
    ),
];
/// The part that holds a section or a shelf of the cards.
#[allow(dead_code)]
pub(crate) fn part(section: &str) -> &'static str {
    let found = PARTS.iter().find(|(_, all)| all.contains(&section));
    match found {
        Some((name, _)) => name,
        None if section.starts_with("desks-") => "desks",
        None if section.starts_with("glance-") => "cards",
        None => "base",
    }
}
