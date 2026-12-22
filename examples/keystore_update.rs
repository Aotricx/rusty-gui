//! Saves and reads secrets the way an app does before and after an update. It never shows a
//! prompt: what would need one fails. `scripts/check-keystore-update.sh` builds it twice, signs
//! both with a throwaway certificate and runs them on a throwaway keychain.
//!
//! `keystore_update item save|read SERVICE KEY [VALUE]` uses one Keychain item per secret and
//! `keystore_update DIR save|read|delete|waiting|move [SERVICE KEY VALUE]` uses `AppSecrets`.
//! `move` reads the keychain's password from standard input.

#[cfg(target_os = "macos")]
fn run() -> Result<String, String> {
    use rusty_gui::platform::keystore::{AppSecrets, os_keystore};
    use std::io::Read;

    #[link(name = "Security", kind = "framework")]
    unsafe extern "C" {
        fn SecKeychainSetUserInteractionAllowed(state: u8) -> i32;
    }
    // SAFETY: a plain process-wide flag.
    unsafe { SecKeychainSetUserInteractionAllowed(0) };

    let args: Vec<String> = std::env::args().skip(1).collect();
    let arg = |n: usize| args.get(n).map_or("", String::as_str);
    let (service, key, value) = (arg(2), arg(3), arg(4));
    let failed = |e: rusty_gui::platform::keystore::KeyStoreError| e.to_string();
    let secrets = AppSecrets::system("dev.example.keystore-update key", arg(0), |service| {
        service.starts_with("example.")
    });
    let store = match arg(0) {
        "item" => os_keystore(service).map_err(failed)?,
        _ => secrets.store(service),
    };
    match arg(1) {
        "save" => store.set(key, value).map(|()| "saved".into()),
        "read" => store
            .get(key)
            .map(|found| found.unwrap_or_else(|| "(none)".into())),
        "delete" => store.delete(key).map(|()| "deleted".into()),
        "waiting" => secrets.waiting().map(|items| items.len().to_string()),
        "move" => {
            let mut password = String::new();
            std::io::stdin()
                .read_to_string(&mut password)
                .map_err(|e| e.to_string())?;
            let password = password.trim_end_matches('\n');
            secrets
                .move_earlier((!password.is_empty()).then_some(password))
                .map(|done| format!("moved {} left {}", done.moved.len(), done.left.len()))
        }
        _ => return Err("see the top of examples/keystore_update.rs".into()),
    }
    .map_err(failed)
}

#[cfg(not(target_os = "macos"))]
fn run() -> Result<String, String> {
    Err("this example is about the macOS Keychain".into())
}

fn main() {
    // Two builds with different names have different code hashes, like two releases.
    let build = option_env!("KEYSTORE_BUILD").unwrap_or("dev");
    match run() {
        Ok(text) => println!("{build}: {text}"),
        Err(why) => println!("{build}: REFUSED ({why})"),
    }
}
