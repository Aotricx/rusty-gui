// Without this Windows opens a console beside the window.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use rusty_gui::prelude::*;

fn main() -> Result<(), String> {
    let config = WindowConfig::desktop("Tasks", 640, 560, Theme::default_dark());
    run_window(config, my_app::open(true))
}
