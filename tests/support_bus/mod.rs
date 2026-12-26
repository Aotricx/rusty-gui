//! A private, throw-away `dbus-daemon` for tests that need a real bus (never the desktop's).
//! Tests using it skip themselves when `dbus-daemon` is not installed.
#![cfg(unix)]
#![allow(dead_code)]

use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};

/// A private session bus that is killed on drop.
pub struct PrivateBus {
    child: Child,
    pub address: String,
    dir: std::path::PathBuf,
}

const CONFIG: &str = r#"<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN"
 "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig>
  <type>session</type>
  <listen>unix:path=BUS</listen>
  <auth>EXTERNAL</auth>
  <policy context="default">
    <allow send_destination="*" eavesdrop="true"/>
    <allow eavesdrop="true"/>
    <allow own="*"/>
  </policy>
</busconfig>
"#;

impl PrivateBus {
    pub fn start() -> Option<PrivateBus> {
        let dir = std::env::temp_dir().join(format!(
            "rg-realbus-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.subsec_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).ok()?;
        let config = dir.join("bus.conf");
        // A killed bus leaves its socket behind, so it belongs into the folder that goes.
        let socket = dir.join("bus").display().to_string();
        std::fs::write(&config, CONFIG.replace("BUS", &socket)).ok()?;
        let mut child = Command::new("dbus-daemon")
            .args(["--nofork", "--print-address=1", "--config-file"])
            .arg(&config)
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let mut line = String::new();
        BufReader::new(child.stdout.take()?)
            .read_line(&mut line)
            .ok()?;
        let address = line.trim().to_string();
        if address.is_empty() {
            let _ = child.kill();
            return None;
        }
        Some(PrivateBus {
            child,
            address,
            dir,
        })
    }
}

impl Drop for PrivateBus {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// `busctl` against `bus`, or `None` when it is not installed.
pub fn busctl(bus: &PrivateBus, args: &[&str]) -> Option<String> {
    let out = Command::new("busctl")
        .env("DBUS_SESSION_BUS_ADDRESS", &bus.address)
        .arg("--user")
        .args(args)
        .output()
        .ok()?;
    Some(format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    ))
}
