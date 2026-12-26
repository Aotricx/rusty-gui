//! Live checks of `platform::metrics` on the hosts that have a backend in this module
//! (Linux and Windows). Values are asserted for plausibility, not exact numbers.
#![cfg(any(target_os = "linux", target_os = "macos", windows))]
#![allow(clippy::expect_used)]
use rusty_gui::platform::metrics::Sampler;
use std::time::Duration;

fn busy(ms: u64) {
    let end = std::time::Instant::now() + Duration::from_millis(ms);
    let mut x = 0u64;
    while std::time::Instant::now() < end {
        x = std::hint::black_box(x.wrapping_add(1));
    }
}

#[test]
fn machine_reports_plausible_values_and_rates_from_the_second_sample() {
    let mut s = Sampler::new();
    let first = s.machine();
    assert!(first.cpu.percent.is_none(), "no rate on the first sample");
    busy(300);
    let m = s.machine();
    assert_eq!(
        m.platform,
        if cfg!(windows) {
            "windows"
        } else if cfg!(target_os = "macos") {
            "macos"
        } else {
            "linux"
        }
    );
    assert_eq!(m.arch, std::env::consts::ARCH);
    assert!(m.cpu.logical.is_some_and(|n| n > 0));
    assert_eq!(m.cpu.cores.len(), m.cpu.logical.unwrap_or(0) as usize);
    assert!(m.cpu.percent.is_some_and(|p| (0.0..=100.0).contains(&p)));
    assert!(m.cpu.cores.iter().all(|p| (0.0..=100.0).contains(p)));
    let (total, used) = (
        m.memory.total_bytes.expect("total"),
        m.memory.used_bytes.expect("used"),
    );
    assert!(total > 0 && used > 0 && used <= total);
    assert!(m.uptime_seconds.is_some_and(|u| u > 0));
    assert!(m.hostname.is_some());
    assert!(m.os_version.is_some());
    assert!(!m.disks.is_empty());
    assert!(
        m.disks
            .iter()
            .all(|d| d.used_bytes <= d.total_bytes && d.total_bytes > 0)
    );
    // A group with no reading says why.
    if m.temps.is_empty() {
        assert!(m.unavailable.contains_key("temps"));
    }
    if m.gpus.is_empty() {
        assert!(m.unavailable.contains_key("gpu"));
    }
    if m.battery.is_none() {
        assert!(m.unavailable.contains_key("battery"));
    }
}

#[test]
fn own_process_is_found_with_memory_and_a_cpu_rate() {
    let mut s = Sampler::new();
    let pid = std::process::id();
    let first = s.process(pid).expect("own process");
    assert_eq!(first.pid, pid);
    assert!(first.cpu_percent.is_none());
    assert!(first.rss_bytes.is_some_and(|r| r > 0));
    assert!(!first.name.is_empty() && !first.command.is_empty());
    assert!(first.start_unix_ms > 1_500_000_000_000);
    busy(300);
    let second = s.process(pid).expect("own process");
    assert!(
        second.cpu_percent.is_some_and(|c| c > 10.0),
        "busy loop: {:?}",
        second.cpu_percent
    );
    assert_eq!(second.start_unix_ms, first.start_unix_ms);
    assert!(s.process(u32::MAX - 1).is_none());
}

#[test]
fn process_list_contains_this_process_and_its_parent_links() {
    let mut s = Sampler::new();
    let all = s.processes();
    let pid = std::process::id();
    let me = all.iter().find(|p| p.pid == pid).expect("self in list");
    assert!(all.len() > 3);
    assert!(me.ppid > 0 || cfg!(windows));
}

#[cfg(target_os = "linux")]
#[test]
fn linux_reports_load_and_network_rates() {
    let mut s = Sampler::new();
    s.machine();
    std::thread::sleep(Duration::from_millis(200));
    let m = s.machine();
    assert!(m.load.is_some());
    assert!(m.disk_io.read_bytes_total.is_some() || m.unavailable.contains_key("disk_io"));
    if m.network.interfaces.is_some() {
        assert!(m.network.rx_bytes_per_sec.is_some());
    }
}

#[cfg(target_os = "macos")]
#[test]
fn macos_reports_hardware_sensors_where_the_machine_has_them() {
    let mut s = Sampler::new();
    s.machine();
    let m = s.machine();
    assert!(m.model.is_some() && m.cpu.model.is_some() || m.cpu.logical.is_some());
    assert!(m.memory.wired_bytes.is_some_and(|w| w > 0));
    assert!(m.memory.swap_total_bytes.is_some());
    assert!(m.load.is_some());
    assert!(m.network.interfaces.is_some());
    assert!(m.disk_io.read_bytes_total.is_some() || m.unavailable.contains_key("disk_io"));
    // The own-process command line comes from KERN_PROCARGS2 and names this test binary.
    let me = s.process(std::process::id()).expect("own process");
    assert!(!me.command.is_empty());
    assert!(s.processes().iter().any(|p| p.pid == std::process::id()));
}

#[cfg(windows)]
#[test]
fn windows_is_called_by_the_name_the_person_knows() {
    let os = rusty_gui::platform::metrics::Sampler::new()
        .machine()
        .os_version
        .expect("version");
    let build = os.trim_end_matches(')').rsplit('.').next();
    let build: u32 = build.and_then(|b| b.parse().ok()).expect("build");
    let eleven = build >= 22000 && !os.contains("Server");
    assert_eq!(os.starts_with("Windows 11"), eleven, "{os}");
}
