//! The project people copy to start from works with this version of the library.
#[allow(dead_code)] // `open` reads what the person at this computer saved.
#[path = "../template/src/lib.rs"]
mod my_app;

include!("../template/tests/app.rs");

#[test]
fn it_needs_nothing_but_this_library() {
    // A checkout on Windows may end its lines with CRLF.
    let manifest = include_str!("../template/Cargo.toml").replace("\r\n", "\n");
    let after = manifest.split("[dependencies]\n").nth(1).unwrap();
    let names: Vec<_> = after
        .lines()
        .take_while(|line| !line.starts_with('['))
        .filter_map(|line| line.split_once(" = "))
        .map(|(name, _)| name)
        .collect();
    assert_eq!(names, ["rusty-gui"]);
    assert!(
        !manifest.contains("crate-type"),
        "a cdylib does not link for Windows with GNU tools"
    );
}
