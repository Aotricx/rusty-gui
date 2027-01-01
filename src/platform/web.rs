//! Builds an application for browsers and shows it, without any tool besides Cargo.
//!
//! Export the root widget from the library of your package with
//! [`export_portable!`](crate::export_portable), and add a second program, `src/bin/web.rs`:
//!
//! ```no_run
//! fn main() -> Result<(), String> {
//!     rusty_gui::platform::web::main(env!("CARGO_MANIFEST_DIR"), "Reading room")
//! }
//! ```
//!
//! `cargo run --bin web` writes a folder that any web server can deliver, and
//! `cargo run --bin web -- --serve` also shows it on this computer.

use std::{
    fs, io,
    net::{Ipv4Addr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

/// The part of the page that runs in the browser. It belongs to this version of the library, so it
/// always fits the module.
const HOST: [(&str, &str); 8] = [
    ("host.mjs", include_str!("../../web/host.mjs")),
    ("scene3d.mjs", include_str!("../../web/scene3d.mjs")),
    ("scene.mjs", include_str!("../../web/scene.mjs")),
    ("access.mjs", include_str!("../../web/access.mjs")),
    ("files.mjs", include_str!("../../web/files.mjs")),
    ("media.mjs", include_str!("../../web/media.mjs")),
    ("app.mjs", include_str!("../../web/app.mjs")),
    ("_headers", include_str!("../../web/_headers")),
];
const PAGE: &str = include_str!("../../web/app.html");
const STYLES: &str = include_str!("../../web/gallery.css");
const TARGET: &str = "wasm32-unknown-unknown";

/// The program that builds the package at `package` for browsers. `title` stands in the tab.
///
/// | Option | |
/// | --- | --- |
/// | `--out <folder>` | Where the result goes, `target/web` without it |
/// | `--debug` | Builds quickly instead of small |
/// | `--serve [port]` | Shows it on `http://127.0.0.1:8080` until Ctrl+C |
///
/// Files in a folder `web` of the package are added, and replace those of the same name: an
/// `index.html` of your own, an icon, a font.
///
/// # Errors
/// What went wrong, in words for the person at the terminal.
pub fn main(package: &str, title: &str) -> Result<(), String> {
    let mut options = Options::parse(std::env::args().skip(1))?;
    let package = Path::new(package);
    let out = options
        .out
        .take()
        .unwrap_or_else(|| package.join("target/web"));
    build(package, title, &out, options.debug)?;
    println!("The app is in {}", out.display());
    match options.serve {
        Some(port) => serve(&out, port).map_err(|e| format!("Cannot serve on port {port}: {e}")),
        None => Ok(()),
    }
}

#[derive(Debug, Default, PartialEq)]
struct Options {
    out: Option<PathBuf>,
    debug: bool,
    serve: Option<u16>,
}
impl Options {
    fn parse(args: impl Iterator<Item = String>) -> Result<Self, String> {
        let mut options = Self::default();
        let mut args = args.peekable();
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--debug" => options.debug = true,
                "--out" => {
                    let folder = args.next().ok_or("--out needs a folder")?;
                    options.out = Some(folder.into());
                }
                "--serve" => {
                    let port = args.next_if(|next| !next.starts_with('-'));
                    options.serve = Some(match port {
                        Some(port) => port.parse().map_err(|_| format!("{port} is no port"))?,
                        None => 8080,
                    });
                }
                _ => {
                    return Err(format!(
                        "Unknown option {arg}. There are --out <folder>, --debug and --serve [port]"
                    ));
                }
            }
        }
        Ok(options)
    }
}

/// Compiles the library at `package` to WebAssembly and writes it to `out` with its page.
///
/// # Errors
/// What went wrong, in words for the person at the terminal.
pub fn build(package: &Path, title: &str, out: &Path, debug: bool) -> Result<(), String> {
    let module = compile(package, debug)?;
    let written = write_page(title, out)
        .and_then(|()| fs::copy(&module, out.join("app.wasm")))
        .and_then(|_| add_own(&package.join("web"), out));
    written.map_err(|e| format!("Cannot write to {}: {e}", out.display()))
}

/// Says what to install before Cargo fails for a reason that is hard to read.
fn check_target() -> Result<(), String> {
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    let asked = Command::new(rustc)
        .args(["--print", "target-libdir", "--target", TARGET])
        .output();
    let missing = asked.is_ok_and(|answer| {
        let folder = String::from_utf8_lossy(&answer.stdout);
        answer.status.success() && !Path::new(folder.trim()).is_dir()
    });
    if missing {
        return Err(format!(
            "Rust cannot build for browsers here yet. Install it once with: rustup target add {TARGET}"
        ));
    }
    Ok(())
}

fn compile(package: &Path, debug: bool) -> Result<PathBuf, String> {
    check_target()?;
    let mut cargo = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
    cargo
        .current_dir(package)
        .args(["rustc", "--lib", "--crate-type", "cdylib"])
        .args(["--target", TARGET])
        .args(["--message-format", "json-render-diagnostics"])
        .stderr(Stdio::inherit());
    if !debug {
        // Every visitor downloads it, so it is built for size.
        cargo
            .arg("--release")
            .env("CARGO_PROFILE_RELEASE_OPT_LEVEL", "s")
            .env("CARGO_PROFILE_RELEASE_LTO", "fat")
            .env("CARGO_PROFILE_RELEASE_CODEGEN_UNITS", "1")
            .env("CARGO_PROFILE_RELEASE_STRIP", "true");
    }
    let output = cargo
        .output()
        .map_err(|e| format!("Cannot start Cargo: {e}"))?;
    if !output.status.success() {
        return Err("The build for browsers failed. Cargo said why above.".into());
    }
    module_in(&String::from_utf8_lossy(&output.stdout))
        .ok_or_else(|| "Cargo built no WebAssembly module. Has the package a library?".into())
}

/// The module among the messages of Cargo. The one of the package itself comes last.
fn module_in(messages: &str) -> Option<PathBuf> {
    let wasm = |line: &str| {
        let message = crate::ipc::parse_json(line).ok()?;
        let files = message.get("filenames")?.as_array()?;
        let mut files = files.iter().filter_map(|file| file.as_str());
        files
            .find(|file| file.ends_with(".wasm"))
            .map(PathBuf::from)
    };
    messages.lines().rev().find_map(wasm)
}

fn write_page(title: &str, out: &Path) -> io::Result<()> {
    fs::create_dir_all(out)?;
    for (name, text) in HOST {
        fs::write(out.join(name), text)?;
    }
    // The styles above this line are those of the page with the gallery.
    let styles = STYLES
        .find("/* Host styles")
        .map_or(STYLES, |at| &STYLES[at..]);
    let page = "html, body { margin:0; height:100%; overflow:hidden; font:1rem system-ui,sans-serif }\n\
        #app { position:absolute; inset:0 }\n";
    fs::write(out.join("app.css"), format!("{page}{styles}"))?;
    let title = title
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('"', "&quot;");
    fs::write(out.join("index.html"), PAGE.replace("{{title}}", &title))
}

/// Copies what the package brings for its page.
fn add_own(from: &Path, to: &Path) -> io::Result<()> {
    if !from.is_dir() {
        return Ok(());
    }
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let path = entry?.path();
        let Some(name) = path.file_name() else {
            continue;
        };
        if path.is_dir() {
            add_own(&path, &to.join(name))?;
        } else {
            fs::copy(&path, to.join(name))?;
        }
    }
    Ok(())
}

/// Delivers the files in `folder` to browsers on this computer until the program ends.
///
/// This is for looking at an app while writing it. Others cannot reach it, and it is no web server
/// for the public.
///
/// # Errors
/// When the port is taken.
pub fn serve(folder: &Path, port: u16) -> io::Result<()> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))?;
    println!(
        "Open http://{} and stop with Ctrl+C",
        listener.local_addr()?
    );
    for stream in listener.incoming().flatten() {
        let folder = folder.to_path_buf();
        // A browser opens connections ahead of time and says nothing on them for a while.
        std::thread::spawn(move || answer(stream, &folder));
    }
    Ok(())
}

fn answer(mut stream: TcpStream, folder: &Path) -> io::Result<()> {
    use io::{BufRead, Read, Write};
    stream.set_read_timeout(Some(std::time::Duration::from_secs(30)))?;
    let mut lines = io::BufReader::new(stream.try_clone()?.take(1 << 16)).lines();
    let request = lines.next().transpose()?.unwrap_or_default();
    // The rest of the request, up to the empty line.
    for line in lines {
        if line?.is_empty() {
            break;
        }
    }
    let file = wanted(&request).and_then(|name| Some((fs::read(folder.join(&name)).ok()?, name)));
    let (status, kind, body) = match file {
        Some((body, name)) => ("200 OK", kind_of(&name), body),
        None => (
            "404 Not Found",
            "text/plain",
            b"There is no such file".to_vec(),
        ),
    };
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n\
         Cache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    )?;
    stream.write_all(&body)
}

/// The file a request asks for. A path that leads out of the folder is none.
fn wanted(request: &str) -> Option<String> {
    let path = request.strip_prefix("GET /")?.split(' ').next()?;
    let path = path.split(['?', '#']).next()?;
    let inside = !path.contains(['\\', ':', '%']) && !path.split('/').any(|part| part == "..");
    let absolute = path.starts_with('/');
    (inside && !absolute).then(|| if path.is_empty() { "index.html" } else { path }.into())
}

fn kind_of(name: &str) -> &'static str {
    match name.rsplit('.').next().unwrap_or_default() {
        "html" => "text/html; charset=utf-8",
        "mjs" | "js" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "wasm" => "application/wasm",
        "json" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folder_has_a_page_with_everything_it_loads() {
        let out = std::env::temp_dir().join(format!("rusty-gui-web-{}", std::process::id()));
        let _ = fs::remove_dir_all(&out);
        let own = out.join("own");
        fs::create_dir_all(own.join("icons")).unwrap();
        fs::write(own.join("icons/app.svg"), "<svg/>").unwrap();
        write_page("Books & <more>", &out).unwrap();
        add_own(&own, &out).unwrap();
        let read = |name: &str| fs::read_to_string(out.join(name)).unwrap();
        let page = read("index.html");
        assert!(page.contains("<title>Books &amp; &lt;more></title>"));
        assert!(!page.contains("{{"));
        assert_eq!(read("icons/app.svg"), "<svg/>");
        // Whatever a file of the page names has to be there. The build adds the module.
        for file in [
            "index.html",
            "app.mjs",
            "host.mjs",
            "scene.mjs",
            "scene3d.mjs",
            "access.mjs",
        ] {
            for part in read(file).split("./").skip(1) {
                let name: String = part
                    .chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '.')
                    .collect();
                if [".mjs", ".css"].iter().any(|end| name.ends_with(end)) {
                    assert!(out.join(&name).exists(), "{file} loads {name}");
                }
            }
        }
        fs::remove_dir_all(&out).unwrap();
    }

    #[test]
    fn options_say_what_to_do() {
        let parse = |line: &str| Options::parse(line.split_whitespace().map(str::to_owned));
        let serve = |port| Options {
            serve: Some(port),
            ..Options::default()
        };
        assert_eq!(parse(""), Ok(Options::default()));
        assert_eq!(parse("--serve"), Ok(serve(8080)));
        assert_eq!(parse("--serve 9000"), Ok(serve(9000)));
        let all = parse("--serve --debug --out site").unwrap();
        assert_eq!((all.serve, all.debug), (Some(8080), true));
        assert_eq!(all.out, Some("site".into()));
        assert!(parse("--port 1").unwrap_err().contains("--serve"));
        assert!(parse("--serve many").is_err());
    }

    #[test]
    fn a_browser_gets_files_of_the_folder_only() {
        for (request, file) in [
            ("GET / HTTP/1.1", Some("index.html")),
            ("GET /app.wasm HTTP/1.1", Some("app.wasm")),
            ("GET /icons/app.svg?v=2 HTTP/1.1", Some("icons/app.svg")),
            ("GET /../secret HTTP/1.1", None),
            ("GET //etc/passwd HTTP/1.1", None),
            ("GET /C:/secret HTTP/1.1", None),
            ("POST / HTTP/1.1", None),
        ] {
            assert_eq!(wanted(request).as_deref(), file, "{request}");
        }
        assert_eq!(kind_of("app.wasm"), "application/wasm");
    }

    #[test]
    fn the_module_is_found_among_the_messages_of_cargo() {
        let messages = r#"{"reason":"compiler-artifact","filenames":["/t/librusty_gui.rlib"]}
{"reason":"compiler-artifact","filenames":["/t/debug/reading_room.wasm"]}
{"reason":"build-finished","success":true}"#;
        let module = module_in(messages);
        assert_eq!(module, Some("/t/debug/reading_room.wasm".into()));
        assert_eq!(module_in(""), None);
    }
}
