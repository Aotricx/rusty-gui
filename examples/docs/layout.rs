//! The frame around every page: head, header, menus, outline and footer.
use crate::markdown::{Heading, escaped};
use crate::site::Page;
use crate::tokens;
use crate::{Rendered, Site};
use rusty_gui::{BUILTIN_PRESETS, IconName, Theme};
use std::fmt::Write;

/// Name shown in titles and the header.
pub const NAME: &str = "rusty-gui";

/// The project mark: one rounded tile inside another, drawn with concentric corners.
pub fn mark(class: &str) -> String {
    format!(
        "<svg class=\"{class}\" viewBox=\"0 0 32 32\" aria-hidden=\"true\" focusable=\"false\">\
         <rect class=\"mark__frame\" x=\"2\" y=\"2\" width=\"28\" height=\"28\" rx=\"8\"/>\
         <rect class=\"mark__tile\" x=\"8\" y=\"8\" width=\"16\" height=\"16\" rx=\"2\"/></svg>"
    )
}

/// A standalone icon file in the default accent, for browser tabs.
pub fn favicon() -> String {
    let theme = Theme::default_dark();
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 32 32\">\
         <rect x=\"2\" y=\"2\" width=\"28\" height=\"28\" rx=\"8\" fill=\"{}\"/>\
         <rect x=\"8\" y=\"8\" width=\"16\" height=\"16\" rx=\"2\" fill=\"{}\"/></svg>\n",
        theme.palette.surface.to_hex(),
        theme.palette.accent.to_hex()
    )
}

fn nav_current(page: &Page, address: &str) -> bool {
    if address == "/" {
        return page.path == "/";
    }
    // The reference is generated separately and has no page here.
    page.path.starts_with(address)
}

fn header(site: &Site, page: &Page, root: &str, html: &mut String) {
    let _ = write!(
        html,
        "<header class=\"top\"><div class=\"top__in\">\
         <a class=\"brand\" href=\"{root}\">{}<span class=\"brand__name\">{NAME}</span>\
         <span class=\"brand__version\">v{}</span></a>\
         <nav class=\"top__nav\" id=\"site-nav\" aria-label=\"Site\"><ul>",
        mark("mark"),
        escaped(&site.package.version)
    );
    for (label, address) in &site.manifest.nav {
        let current = if nav_current(page, address) {
            " aria-current=\"page\""
        } else {
            ""
        };
        let _ = write!(
            html,
            "<li><a href=\"{root}{}\"{current}>{}</a></li>",
            escaped(address.trim_start_matches('/')),
            escaped(label)
        );
    }
    let _ = write!(
        html,
        "<li class=\"top__repo\"><a class=\"ext\" href=\"{}\">GitHub</a></li></ul></nav>\
         <div class=\"top__tools\">\
         <button type=\"button\" class=\"find\" data-search-open aria-keyshortcuts=\"/\">{}\
         <span class=\"find__label\">Search</span><kbd>/</kbd></button>\
         <button type=\"button\" class=\"tool\" data-theme-open aria-expanded=\"false\" \
         aria-controls=\"theme-panel\" aria-label=\"Theme\">{}</button>\
         <a class=\"tool tool--text\" href=\"{}\">GitHub</a>\
         <button type=\"button\" class=\"tool tool--menu\" data-menu-open aria-expanded=\"false\" \
         aria-controls=\"site-nav\" aria-label=\"Menu\">{}</button>\
         </div></div>",
        escaped(&site.package.repository),
        tokens::icon(IconName::Search),
        tokens::icon(IconName::Palette),
        escaped(&site.package.repository),
        tokens::icon(IconName::Menu),
    );
    theme_panel(html);
    html.push_str("</header>\n");
}

/// The appearance and preset chooser. It stays hidden until the script opens it.
fn theme_panel(html: &mut String) {
    html.push_str(
        "<div class=\"theme-panel\" id=\"theme-panel\" role=\"dialog\" aria-label=\"Theme\" hidden>\
         <p class=\"theme-panel__label\" id=\"mode-label\">Appearance</p>\
         <div class=\"seg\" role=\"group\" aria-labelledby=\"mode-label\">",
    );
    for (mode, label, icon) in [
        ("system", "System", IconName::Laptop),
        ("light", "Light", IconName::Sun),
        ("dark", "Dark", IconName::Moon),
    ] {
        let _ = write!(
            html,
            "<button type=\"button\" data-set-mode=\"{mode}\" aria-pressed=\"false\">{}{label}</button>",
            tokens::icon(icon)
        );
    }
    html.push_str(
        "</div><p class=\"theme-panel__label\" id=\"preset-label\">Preset</p>\
         <div class=\"theme-panel__presets\" role=\"group\" aria-labelledby=\"preset-label\">",
    );
    for preset in BUILTIN_PRESETS {
        let _ = write!(
            html,
            "<button type=\"button\" class=\"chip seed-{id}\" data-set-preset=\"{id}\" \
             aria-pressed=\"false\"><i></i>{}</button>",
            escaped(preset.name),
            id = preset.id
        );
    }
    html.push_str(
        "</div><p class=\"theme-panel__note\">Every color and corner on this site comes from the \
         library's theme generator. Live demos follow your choice.</p></div>",
    );
}

fn sidebar(site: &Site, page: &Page, root: &str, titles: &[String], html: &mut String) {
    html.push_str("<nav class=\"side\" id=\"side\" aria-label=\"Documentation\">");
    for group in &site.manifest.groups {
        let _ = write!(html, "<section><h2>{}</h2><ul>", escaped(&group.title));
        for &index in &group.pages {
            let entry = &site.manifest.pages[index];
            let label = entry.label.as_deref().unwrap_or(&titles[index]);
            let current = if entry.path == page.path {
                " aria-current=\"page\""
            } else {
                ""
            };
            let _ = write!(
                html,
                "<li><a href=\"{root}{}\"{current}>{}</a></li>",
                escaped(entry.path.trim_start_matches('/')),
                escaped(label)
            );
        }
        html.push_str("</ul></section>");
    }
    html.push_str("</nav>\n");
}

fn outline(headings: &[Heading], html: &mut String) {
    let entries: Vec<&Heading> = headings
        .iter()
        .filter(|heading| (2..=3).contains(&heading.level))
        .collect();
    html.push_str("<aside class=\"toc\" aria-label=\"On this page\">");
    if entries.len() > 1 {
        html.push_str("<h2>On this page</h2><ul>");
        for heading in entries {
            let _ = write!(
                html,
                "<li class=\"toc__l{}\"><a href=\"#{}\">{}</a></li>",
                heading.level,
                escaped(&heading.id),
                escaped(&heading.text)
            );
        }
        html.push_str("</ul>");
    }
    html.push_str("</aside>\n");
}

fn pager(site: &Site, page: &Page, root: &str, titles: &[String], html: &mut String) {
    let order: Vec<usize> = site
        .manifest
        .groups
        .iter()
        .flat_map(|group| group.pages.iter().copied())
        .collect();
    let Some(at) = order
        .iter()
        .position(|&index| site.manifest.pages[index].path == page.path)
    else {
        return;
    };
    html.push_str("<nav class=\"pager\" aria-label=\"More pages\">");
    let mut link = |index: Option<&usize>, rel: &str, word: &str| {
        let Some(&index) = index else {
            html.push_str("<span></span>");
            return;
        };
        let entry = &site.manifest.pages[index];
        let _ = write!(
            html,
            "<a class=\"pager__{rel}\" rel=\"{rel}\" href=\"{root}{}\"><span>{word}</span>\
             <strong>{}</strong></a>",
            escaped(entry.path.trim_start_matches('/')),
            escaped(entry.label.as_deref().unwrap_or(&titles[index]))
        );
    };
    link(
        at.checked_sub(1).and_then(|i| order.get(i)),
        "prev",
        "Previous",
    );
    link(order.get(at + 1), "next", "Next");
    html.push_str("</nav>\n");
}

fn footer(site: &Site, root: &str, html: &mut String) {
    let repo = escaped(&site.package.repository);
    let _ = writeln!(
        html,
        "<footer class=\"foot\"><div class=\"foot__in\">\
         <p class=\"foot__brand\">{}<span>{NAME} v{} · Rust {}+ · {}</span></p>\
         <ul class=\"foot__links\">\
         <li><a href=\"{root}docs/\">Documentation</a></li>\
         <li><a href=\"{root}docs/changelog/\">Changelog</a></li>\
         <li><a href=\"{root}docs/contributing/\">Contributing</a></li>\
         <li><a class=\"ext\" href=\"{repo}\">Source</a></li>\
         <li><a class=\"ext\" href=\"{repo}/issues\">Issues</a></li>\
         </ul></div></footer>",
        mark("mark"),
        escaped(&site.package.version),
        escaped(&site.package.rust),
        escaped(&site.package.license.replace(" OR ", " or ")),
    );
}

/// Wraps rendered content in the complete document for `page`.
pub fn document(
    site: &Site,
    page: &Page,
    root: &str,
    rendered: &Rendered,
    titles: &[String],
) -> String {
    let home = page.path == "/";
    let title = if home {
        format!("{NAME} · {}", rendered.title)
    } else {
        format!("{} · {NAME}", rendered.title)
    };
    let description = escaped(&rendered.description);
    let mut html = String::with_capacity(rendered.body.len() + 8192);
    let _ = write!(
        html,
        "<!doctype html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n\
         <meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\n\
         <meta name=\"color-scheme\" content=\"light dark\">\n\
         <title>{}</title>\n<meta name=\"description\" content=\"{description}\">\n",
        escaped(&title)
    );
    if page.path == crate::NOT_FOUND {
        // Served for every address that has no page. None of them should be indexed.
        html.push_str("<meta name=\"robots\" content=\"noindex\">\n");
    } else if let Some(url) = &site.url {
        let address = format!("{url}{}", page.path.trim_start_matches('/'));
        let _ = write!(
            html,
            "<link rel=\"canonical\" href=\"{address}\">\n\
             <meta property=\"og:type\" content=\"website\">\n\
             <meta property=\"og:site_name\" content=\"{NAME}\">\n\
             <meta property=\"og:title\" content=\"{}\">\n\
             <meta property=\"og:description\" content=\"{description}\">\n\
             <meta property=\"og:url\" content=\"{address}\">\n",
            escaped(&rendered.title),
            address = escaped(&address)
        );
        if site.out.join("assets/card.png").is_file() {
            let _ = write!(
                html,
                "<meta property=\"og:image\" content=\"{}assets/card.png\">\n\
                 <meta name=\"twitter:card\" content=\"summary_large_image\">\n",
                escaped(url)
            );
        }
    }
    let _ = write!(
        html,
        "<link rel=\"icon\" type=\"image/svg+xml\" href=\"{root}assets/favicon.svg\">\n\
         <script src=\"{root}assets/boot.js\"></script>\n\
         <link rel=\"stylesheet\" href=\"{root}assets/tokens.css\">\n\
         <link rel=\"stylesheet\" href=\"{root}assets/site.css\">\n"
    );
    if rendered.body.contains("data-demo") || rendered.body.contains("data-gallery") {
        let _ = writeln!(
            html,
            "<link rel=\"stylesheet\" href=\"{root}assets/host.css\">"
        );
    }
    let layout = if rendered.app {
        "app"
    } else if rendered.wide {
        "wide"
    } else if page.group.is_some() {
        "docs"
    } else {
        "page"
    };
    let _ = write!(
        html,
        "<script type=\"module\" src=\"{root}assets/site.js\"></script>\n</head>\n\
         <body class=\"is-{layout}\">\n<a class=\"skip\" href=\"#content\">Skip to content</a>\n"
    );
    header(site, page, root, &mut html);
    if rendered.wide {
        let _ = write!(
            html,
            "<main id=\"content\" class=\"wide\">\n{}</main>\n",
            rendered.body
        );
    } else {
        let _ = writeln!(html, "<div class=\"shell shell--{layout}\">");
        if let Some(group) = page.group {
            sidebar(site, page, root, titles, &mut html);
            let _ = write!(
                html,
                "<main id=\"content\" class=\"doc\">\n<p class=\"crumb\">{}</p>\n",
                escaped(&site.manifest.groups[group].title)
            );
        } else {
            html.push_str("<main id=\"content\" class=\"doc\">\n");
        }
        let _ = write!(
            html,
            "<h1>{}</h1>\n<div class=\"prose\">\n{}</div>\n",
            escaped(&rendered.title),
            rendered.body
        );
        pager(site, page, root, titles, &mut html);
        let _ = write!(
            html,
            "<p class=\"doc__source\"><a class=\"ext\" href=\"{}/blob/main/{}\">View the source of \
             this page</a></p>\n</main>\n",
            escaped(&site.package.repository),
            escaped(&page.source)
        );
        outline(&rendered.headings, &mut html);
        html.push_str("</div>\n");
    }
    if !rendered.app {
        footer(site, root, &mut html);
    }
    html.push_str("</body>\n</html>\n");
    html
}
