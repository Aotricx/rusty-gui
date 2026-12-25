//! Plays a video or a sound. Without a file it shows a day at a lagoon.
//!
//! `cargo run --example media_player -- [FILE | https://ADDRESS] [--light] [--compact] [--sound]`
//!
//! `--snapshot PATH` saves a picture with a film that stands still, `--failed` with one that cannot be
//! played. `--check` plays without a window or sound and prints what the player of the system does.
use rusty_gui::{
    Theme, WindowConfig,
    files::PickedFile,
    media::{Playback, Player, PlayerCommand, PlayerStage},
    platform::headless::HeadlessHost,
    widgets::MediaPlayer,
};
use std::time::{Duration, Instant};

#[path = "media_player/sample.rs"]
mod sample;

fn open(file: Option<&str>) -> Result<Player, String> {
    match file {
        Some(address) if address.contains("://") => Ok(Player::open_address(address)),
        Some(path) => {
            let file = PickedFile::from_path(path).map_err(|e| format!("{path}: {e}"))?;
            Ok(Player::open(&file))
        }
        None => Ok(Player::open(&sample::film())),
    }
}

/// Lets the system work for a moment, as the loop of a window does.
fn rest() {
    #[cfg(target_os = "macos")]
    {
        use std::ffi::c_void;
        #[link(name = "CoreFoundation", kind = "framework")]
        unsafe extern "C" {
            static kCFRunLoopDefaultMode: *const c_void;
            fn CFRunLoopRunInMode(mode: *const c_void, seconds: f64, once: u8) -> i32;
        }
        // SAFETY: runs what waits on this thread for a hundredth of a second.
        unsafe { CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.01, 0) };
    }
    #[cfg(not(target_os = "macos"))]
    std::thread::sleep(Duration::from_millis(10));
}
/// Waits until `done`, at most ten seconds.
fn until(
    player: &mut Player,
    what: &str,
    done: impl Fn(&mut Player) -> bool,
) -> Result<(), String> {
    let start = Instant::now();
    while !done(player) {
        if let PlayerStage::Failed(why) = player.status().stage {
            return Err(why);
        }
        if start.elapsed() > Duration::from_secs(10) {
            return Err(format!(
                "{what}: not within ten seconds, {:?}",
                player.status()
            ));
        }
        rest();
    }
    println!("{what}: {:?}", player.status());
    Ok(())
}
fn check(mut player: Player) -> Result<(), String> {
    player.command(PlayerCommand::Volume(0.));
    player.command(PlayerCommand::Shown(240, 240));
    until(&mut player, "opened", |p| {
        let now = p.status();
        now.stage == PlayerStage::Paused && (now.size.is_none() || p.picture().is_some())
    })?;
    let first = player.picture();
    if let Some(picture) = &first {
        println!("picture of {} by {}", picture.width(), picture.height());
    }
    player.command(PlayerCommand::Play);
    until(&mut player, "one second later", |p| {
        p.status().at >= Duration::from_secs(1)
    })?;
    let changed = first.map(|first| player.picture().is_some_and(|now| *now != *first));
    println!("the picture moved: {changed:?}");
    let length = player.status().length.unwrap_or_default();
    player.command(PlayerCommand::Pause);
    player.command(PlayerCommand::Seek(length / 2));
    until(&mut player, "in the middle", |p| {
        let now = p.status();
        !now.waiting
            && now.stage == PlayerStage::Paused
            && now.at.abs_diff(length / 2) < Duration::from_millis(100)
    })?;
    player.command(PlayerCommand::Rate(2.));
    player.command(PlayerCommand::Seek(
        length.saturating_sub(Duration::from_secs(1)),
    ));
    player.command(PlayerCommand::Play);
    until(&mut player, "at the end", |p| {
        p.status().stage == PlayerStage::Ended
    })?;
    player.command(PlayerCommand::Play);
    until(&mut player, "again from the start", |p| {
        let now = p.status();
        now.stage == PlayerStage::Playing && now.at < length / 2
    })
}

fn main() -> Result<(), String> {
    let mut theme = Theme::default_dark();
    let (mut compact, mut sound, mut failed, mut checks) = (false, false, false, false);
    let (mut snapshot, mut file) = (None, None);
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--light" => theme = Theme::default_light(),
            "--compact" => compact = true,
            "--sound" => sound = true,
            "--failed" => failed = true,
            "--check" => checks = true,
            "--snapshot" => snapshot = Some(args.next().ok_or("Missing snapshot path")?),
            _ if arg.starts_with("--") => return Err(format!("Unknown argument {arg}")),
            _ => file = Some(arg),
        }
    }
    if checks {
        return check(open(file.as_deref())?);
    }
    let (width, height) = match (compact, sound) {
        (true, true) => (390, 208),
        (true, false) => (390, 336),
        (false, true) => (640, 144),
        (false, false) => (720, 466),
    };
    if let Some(path) = snapshot {
        let still = sample::Still::new(sound, failed);
        let mut view = MediaPlayer::new("A day at the lagoon", still).with_full_screen();
        if sound {
            view = view.sound_only();
        }
        let mut h = HeadlessHost::new(view, theme, width, height, 2., compact);
        let findings = h.audit();
        if !findings.is_empty() {
            return Err(format!("Media player audit {findings:#?}"));
        }
        h.render_to_png(path).map_err(|e| e.to_string())?;
        return Ok(());
    }
    let view = MediaPlayer::new(
        file.as_deref().unwrap_or("A day at the lagoon"),
        open(file.as_deref())?,
    );
    let mut config = WindowConfig::desktop("Media player", width, height, theme);
    config.compact = compact;
    rusty_gui::run_window(config, view)
}
