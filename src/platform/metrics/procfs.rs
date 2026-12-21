//! Pure parsers for the Linux `/proc` and `/sys` text formats. They take `&str` so they are
//! unit tested on every host; only the Linux backend reads the files.
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

use super::{CpuTicks, Memory};

/// A `/proc` file that holds names chosen by processes. The kernel cuts them by byte, so
/// they need not be UTF-8; such bytes read as replacement characters.
pub(super) fn read_lossy(path: impl AsRef<std::path::Path>) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// `/proc/stat`: the aggregate and per-core counters and the boot time.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct StatSnapshot {
    pub total: CpuTicks,
    pub cores: Vec<CpuTicks>,
    pub btime: Option<u64>,
}

fn cpu_line(fields: &[&str]) -> Option<CpuTicks> {
    let n: Vec<u64> = fields.iter().map(|f| f.parse().unwrap_or(0)).collect();
    let at = |i: usize| n.get(i).copied().unwrap_or(0);
    if n.len() < 4 {
        return None;
    }
    // user nice system idle iowait irq softirq steal
    Some(CpuTicks {
        user: at(0) + at(1),
        system: at(2) + at(5) + at(6) + at(7),
        idle: at(3) + at(4),
    })
}

pub(super) fn parse_stat(text: &str) -> StatSnapshot {
    let mut out = StatSnapshot::default();
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        let Some(key) = parts.next() else { continue };
        let rest: Vec<&str> = parts.collect();
        if key == "cpu" {
            if let Some(t) = cpu_line(&rest) {
                out.total = t;
            }
        } else if key
            .strip_prefix("cpu")
            .is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit()))
        {
            if let Some(t) = cpu_line(&rest) {
                out.cores.push(t);
            }
        } else if key == "btime" {
            out.btime = rest.first().and_then(|v| v.parse().ok());
        }
    }
    out
}

fn kib(line: &str) -> Option<u64> {
    line.split_whitespace()
        .next()?
        .parse::<u64>()
        .ok()
        .map(|v| v * 1024)
}

pub(super) fn parse_meminfo(text: &str) -> Memory {
    let mut m = Memory::default();
    let (mut free, mut available, mut swap_free) = (None, None, None);
    for line in text.lines() {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let v = kib(value);
        match key {
            "MemTotal" => m.total_bytes = v,
            "MemFree" => free = v,
            "MemAvailable" => available = v,
            "SwapTotal" => m.swap_total_bytes = v,
            "SwapFree" => swap_free = v,
            _ => {}
        }
    }
    m.swap_used_bytes = match (m.swap_total_bytes, swap_free) {
        (Some(t), Some(f)) => Some(t.saturating_sub(f)),
        _ => None,
    };
    m.available_bytes = available.or(free);
    m.used_bytes = match (m.total_bytes, m.available_bytes) {
        (Some(t), Some(a)) => Some(t.saturating_sub(a)),
        _ => None,
    };
    m
}

pub(super) fn parse_loadavg(text: &str) -> Option<[f64; 3]> {
    let mut it = text.split_whitespace().map(|v| v.parse::<f64>().ok());
    Some([it.next()??, it.next()??, it.next()??])
}

pub(super) fn parse_uptime(text: &str) -> Option<u64> {
    text.split_whitespace()
        .next()?
        .parse::<f64>()
        .ok()
        .map(|s| s as u64)
}

/// Model name, logical processors, physical cores and average MHz from `/proc/cpuinfo`.
#[derive(Debug, Default, PartialEq)]
pub(super) struct CpuInfo {
    pub model: Option<String>,
    pub logical: u32,
    pub physical: Option<u32>,
    pub mhz: Option<f64>,
}

pub(super) fn parse_cpuinfo(text: &str) -> CpuInfo {
    let mut info = CpuInfo::default();
    let mut phys = String::new();
    let mut pairs: Vec<(String, String)> = Vec::new();
    let (mut mhz_sum, mut mhz_n) = (0.0, 0u32);
    for line in text.lines() {
        let Some((k, v)) = line.split_once(':') else {
            continue;
        };
        let (k, v) = (k.trim(), v.trim());
        match k {
            "processor" => info.logical += 1,
            "model name" | "Model Name" => {
                if info.model.is_none() {
                    info.model = Some(v.to_owned());
                }
            }
            "Hardware" | "cpu model" => {
                if info.model.is_none() {
                    info.model = Some(v.to_owned());
                }
            }
            "physical id" => phys = v.to_owned(),
            "core id" => {
                let pair = (phys.clone(), v.to_owned());
                if !pairs.contains(&pair) {
                    pairs.push(pair);
                }
            }
            "cpu MHz" => {
                if let Ok(m) = v.parse::<f64>() {
                    mhz_sum += m;
                    mhz_n += 1;
                }
            }
            _ => {}
        }
    }
    if !pairs.is_empty() {
        info.physical = Some(pairs.len() as u32);
    }
    if mhz_n > 0 {
        info.mhz = Some(mhz_sum / f64::from(mhz_n));
    }
    info
}

/// The `PRETTY_NAME` (or `NAME VERSION_ID`) of `/etc/os-release`.
pub(super) fn parse_os_release(text: &str) -> Option<String> {
    let value = |wanted: &str| {
        text.lines().find_map(|l| {
            let (k, v) = l.split_once('=')?;
            (k == wanted).then(|| v.trim().trim_matches('"').to_owned())
        })
    };
    value("PRETTY_NAME").or_else(|| value("NAME"))
}

/// Whether a block device name is a whole physical disk (not a partition, loop or mapper).
pub(super) fn is_whole_disk(name: &str) -> bool {
    let digits_only = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if let Some(rest) = name.strip_prefix("nvme") {
        // nvme0n1 yes, nvme0n1p1 no
        return rest
            .split_once('n')
            .is_some_and(|(c, n)| digits_only(c) && digits_only(n));
    }
    if let Some(rest) = name.strip_prefix("mmcblk") {
        return digits_only(rest);
    }
    for prefix in ["sd", "vd", "hd", "xvd"] {
        if let Some(rest) = name.strip_prefix(prefix) {
            return !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_lowercase());
        }
    }
    false
}

/// Bytes read and written by whole disks (512-byte sectors) from `/proc/diskstats`.
pub(super) fn parse_diskstats(text: &str) -> Option<(u64, u64)> {
    let (mut read, mut written, mut any) = (0u64, 0u64, false);
    for line in text.lines() {
        let f: Vec<&str> = line.split_whitespace().collect();
        if f.len() < 10 || !is_whole_disk(f[2]) {
            continue;
        }
        let (Ok(r), Ok(w)) = (f[5].parse::<u64>(), f[9].parse::<u64>()) else {
            continue;
        };
        read += r * 512;
        written += w * 512;
        any = true;
    }
    any.then_some((read, written))
}

/// Interfaces that are not loopback, virtual bridges, containers or tunnels.
pub(super) fn is_physical_interface(name: &str) -> bool {
    const SKIP: [&str; 17] = [
        "lo",
        "veth",
        "docker",
        "br-",
        "virbr",
        "tun",
        "tap",
        "wg",
        "tailscale",
        "zt",
        "vboxnet",
        "vmnet",
        "cni",
        "flannel",
        "cali",
        "kube",
        "dummy",
    ];
    !SKIP.iter().any(|p| name.starts_with(p))
}

/// Received bytes, sent bytes and interface count from `/proc/net/dev`.
pub(super) fn parse_net_dev(text: &str) -> Option<(u64, u64, u32)> {
    let (mut rx, mut tx, mut n) = (0u64, 0u64, 0u32);
    for line in text.lines() {
        let Some((name, rest)) = line.split_once(':') else {
            continue;
        };
        let name = name.trim();
        if !is_physical_interface(name) {
            continue;
        }
        let f: Vec<&str> = rest.split_whitespace().collect();
        let (Some(r), Some(t)) = (
            f.first().and_then(|v| v.parse::<u64>().ok()),
            f.get(8).and_then(|v| v.parse::<u64>().ok()),
        ) else {
            continue;
        };
        rx += r;
        tx += t;
        n += 1;
    }
    (n > 0).then_some((rx, tx, n))
}

/// A mounted filesystem of a kind that holds user data.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct MountEntry {
    pub device: String,
    pub mount: String,
}

fn unescape(field: &str) -> String {
    let b = field.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\'
            && i + 3 < b.len()
            && b[i + 1..i + 4].iter().all(|c| (b'0'..=b'7').contains(c))
        {
            let v = (b[i + 1] - b'0') * 64 + (b[i + 2] - b'0') * 8 + (b[i + 3] - b'0');
            out.push(v);
            i += 4;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub(super) fn parse_mounts(text: &str) -> Vec<MountEntry> {
    const REAL: [&str; 22] = [
        "ext2", "ext3", "ext4", "xfs", "btrfs", "zfs", "f2fs", "vfat", "exfat", "ntfs", "ntfs3",
        "fuseblk", "hfsplus", "apfs", "nfs", "nfs4", "cifs", "smb3", "bcachefs", "reiserfs", "jfs",
        "overlay",
    ];
    let mut out: Vec<MountEntry> = Vec::new();
    for line in text.lines() {
        let f: Vec<&str> = line.split_whitespace().collect();
        if f.len() < 3 || !REAL.contains(&f[2]) || f[2] == "overlay" {
            continue;
        }
        let device = unescape(f[0]);
        if out.iter().any(|e| e.device == device) {
            continue; // bind mounts and btrfs subvolumes share one device
        }
        out.push(MountEntry {
            device,
            mount: unescape(f[1]),
        });
    }
    out
}

/// Fields of `/proc/<pid>/stat` that the sampler needs.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct PidStat {
    pub comm: String,
    pub ppid: u32,
    /// `utime + stime` in clock ticks.
    pub cpu_ticks: u64,
    /// Start time in clock ticks after boot.
    pub start_ticks: u64,
    pub rss_pages: u64,
}

pub(super) fn parse_pid_stat(text: &str) -> Option<PidStat> {
    // The command name is parenthesised and may itself contain spaces and parentheses.
    let open = text.find('(')?;
    let close = text.rfind(')')?;
    let comm = text.get(open + 1..close)?.to_owned();
    let f: Vec<&str> = text.get(close + 1..)?.split_whitespace().collect();
    // f[0] is state (field 3); field N is f[N - 3].
    let num = |n: usize| f.get(n - 3)?.parse::<u64>().ok();
    Some(PidStat {
        comm,
        ppid: num(4)? as u32,
        cpu_ticks: num(14)? + num(15)?,
        start_ticks: num(22)?,
        rss_pages: num(24)?,
    })
}

/// A `cmdline` with its NUL separators turned into spaces.
pub(super) fn parse_cmdline(raw: &[u8]) -> String {
    let text = String::from_utf8_lossy(raw);
    text.trim_end_matches('\0').replace('\0', " ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stat_splits_total_cores_and_boot_time() {
        let s = parse_stat(
            "cpu  10 2 5 100 3 1 1 0 0 0\ncpu0 4 1 2 50 1 0 1 0 0 0\ncpu1 6 1 3 50 2 1 0 0 0 0\nintr 5\nbtime 1700000000\n",
        );
        assert_eq!(
            s.total,
            CpuTicks {
                user: 12,
                system: 7,
                idle: 103
            }
        );
        assert_eq!(s.cores.len(), 2);
        assert_eq!(
            s.cores[1],
            CpuTicks {
                user: 7,
                system: 4,
                idle: 52
            }
        );
        assert_eq!(s.btime, Some(1_700_000_000));
    }

    #[test]
    fn meminfo_uses_available_for_used_and_swap_free_for_used_swap() {
        let m = parse_meminfo(
            "MemTotal: 1000 kB\nMemFree: 100 kB\nMemAvailable: 400 kB\nSwapTotal: 200 kB\nSwapFree: 150 kB\n",
        );
        assert_eq!(m.total_bytes, Some(1000 * 1024));
        assert_eq!(m.used_bytes, Some(600 * 1024));
        assert_eq!(m.available_bytes, Some(400 * 1024));
        assert_eq!(m.swap_total_bytes, Some(200 * 1024));
        assert_eq!(m.swap_used_bytes, Some(50 * 1024));
    }

    #[test]
    fn load_uptime_and_os_release() {
        assert_eq!(
            parse_loadavg("0.50 1.00 1.50 1/200 999\n"),
            Some([0.5, 1.0, 1.5])
        );
        assert_eq!(parse_loadavg("junk"), None);
        assert_eq!(parse_uptime("12345.67 99999.0\n"), Some(12345));
        assert_eq!(
            parse_os_release("NAME=\"Acme\"\nPRETTY_NAME=\"Acme Linux 1\"\n").as_deref(),
            Some("Acme Linux 1")
        );
    }

    #[test]
    fn cpuinfo_counts_physical_cores_by_package_and_core_id() {
        let text = "processor : 0\nmodel name : Acme X1\nphysical id : 0\ncore id : 0\ncpu MHz : 2000.0\n\nprocessor : 1\nmodel name : Acme X1\nphysical id : 0\ncore id : 0\ncpu MHz : 3000.0\n\nprocessor : 2\nmodel name : Acme X1\nphysical id : 0\ncore id : 1\ncpu MHz : 1000.0\n";
        let i = parse_cpuinfo(text);
        assert_eq!(
            (i.logical, i.physical, i.model.as_deref()),
            (3, Some(2), Some("Acme X1"))
        );
        assert_eq!(i.mhz, Some(2000.0));
        assert_eq!(
            parse_cpuinfo("processor : 0\nHardware : Board\n").physical,
            None
        );
    }

    #[test]
    fn diskstats_counts_whole_disks_only() {
        let text = "   8 0 sda 1 0 100 0 1 0 200 0 0 0 0\n   8 1 sda1 1 0 90 0 1 0 190 0 0 0 0\n 259 0 nvme0n1 1 0 10 0 1 0 20 0 0 0 0\n 259 1 nvme0n1p1 1 0 5 0 1 0 5 0 0 0 0\n 7 0 loop0 1 0 7 0 1 0 7 0 0 0 0\n 253 0 dm-0 1 0 7 0 1 0 7 0 0 0 0\n";
        assert_eq!(parse_diskstats(text), Some((110 * 512, 220 * 512)));
        assert_eq!(parse_diskstats("7 0 loop0 1 0 7 0 1 0 7 0 0 0 0"), None);
        assert!(is_whole_disk("mmcblk0") && !is_whole_disk("mmcblk0p1") && !is_whole_disk("sda1"));
    }

    #[test]
    fn net_dev_skips_virtual_interfaces() {
        let text = "Inter-|   Receive\n face |bytes packets\n    lo: 999 1 0 0 0 0 0 0 999 1 0 0 0 0 0 0\n  eth0: 100 1 0 0 0 0 0 0 50 1 0 0 0 0 0 0\n docker0: 7 1 0 0 0 0 0 0 7 1 0 0 0 0 0 0\nwlan0: 20 1 0 0 0 0 0 0 10 1 0 0 0 0 0 0\n";
        assert_eq!(parse_net_dev(text), Some((120, 60, 2)));
    }

    #[test]
    fn mounts_keep_real_filesystems_and_dedupe_devices() {
        let text = "proc /proc proc rw 0 0\n/dev/sda1 / ext4 rw 0 0\n/dev/sda1 /bind ext4 rw 0 0\n/dev/sdb1 /mnt/my\\040disk xfs rw 0 0\ntmpfs /tmp tmpfs rw 0 0\n";
        let m = parse_mounts(text);
        assert_eq!(m.len(), 2);
        assert_eq!(m[1].mount, "/mnt/my disk");
    }

    #[test]
    fn pid_stat_survives_parentheses_in_the_command_name() {
        let text = "42 (my (odd) app) S 7 42 42 0 -1 4194560 100 0 0 0 30 12 0 0 20 0 1 0 5000 1000000 250 18446744073709551615 0 0 0 0 0 0 0 0 0 0 0 0 17 0 0 0 0 0 0\n";
        let Some(s) = parse_pid_stat(text) else {
            panic!("expected process stats")
        };
        assert_eq!(
            s,
            PidStat {
                comm: "my (odd) app".into(),
                ppid: 7,
                cpu_ticks: 42,
                start_ticks: 5000,
                rss_pages: 250
            }
        );
        assert_eq!(parse_pid_stat("garbage"), None);
        assert_eq!(parse_cmdline(b"/bin/sh\0-c\0echo\0"), "/bin/sh -c echo");
    }

    #[test]
    fn a_name_cut_inside_a_character_still_parses() {
        let path = std::env::temp_dir().join(format!("rusty-gui-pid-stat-{}", std::process::id()));
        let mut line = b"7 (ab\xe7\x95) S 1".to_vec();
        line.extend(b" 0".repeat(40));
        std::fs::write(&path, &line).unwrap();
        let text = read_lossy(&path);
        let _ = std::fs::remove_file(&path);
        let stat = parse_pid_stat(&text.unwrap()).unwrap();
        assert!(stat.comm.starts_with("ab"), "{}", stat.comm);
        assert_eq!(stat.ppid, 1);
    }
}
