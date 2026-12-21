//! Linux backend: `/proc` and `/sys` text files, `statvfs` for volume sizes and `sysconf`
//! for the clock tick and page size. No helper processes are spawned.

use super::procfs::{self, StatSnapshot};
use super::{
    Battery, BatteryState, Counter, CpuTicks, Disk, Fan, Gpu, Machine, Process, Sensor, Thermal,
    ThermalLevel,
};
use std::collections::HashMap;
use std::ffi::{CString, c_char, c_int, c_long, c_ulong};
use std::fs;
use std::path::Path;
use std::time::Instant;

const SC_CLK_TCK: c_int = 2;
const SC_PAGESIZE: c_int = 30;

#[repr(C)]
struct StatVfs {
    f_bsize: c_ulong,
    f_frsize: c_ulong,
    f_blocks: u64,
    f_bfree: u64,
    f_bavail: u64,
    f_files: u64,
    f_ffree: u64,
    f_favail: u64,
    f_fsid: c_ulong,
    f_flag: c_ulong,
    f_namemax: c_ulong,
    spare: [c_int; 16],
}

unsafe extern "C" {
    fn sysconf(name: c_int) -> c_long;
    fn statvfs64(path: *const c_char, buf: *mut StatVfs) -> c_int;
}

fn read(path: impl AsRef<Path>) -> Option<String> {
    fs::read_to_string(path).ok()
}

fn read_trim(path: impl AsRef<Path>) -> Option<String> {
    read(path)
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}

fn read_num<T: std::str::FromStr>(path: impl AsRef<Path>) -> Option<T> {
    read_trim(path)?.parse().ok()
}

fn sysconf_positive(name: c_int, fallback: u64) -> u64 {
    // SAFETY: `sysconf` takes an integer name and has no memory arguments.
    let v = unsafe { sysconf(name) };
    u64::try_from(v).ok().filter(|&v| v > 0).unwrap_or(fallback)
}

fn volume_usage(mount: &str) -> Option<(u64, u64)> {
    let path = CString::new(mount).ok()?;
    let mut buf = StatVfs {
        f_bsize: 0,
        f_frsize: 0,
        f_blocks: 0,
        f_bfree: 0,
        f_bavail: 0,
        f_files: 0,
        f_ffree: 0,
        f_favail: 0,
        f_fsid: 0,
        f_flag: 0,
        f_namemax: 0,
        spare: [0; 16],
    };
    // SAFETY: `path` is NUL terminated and `buf` is a writable, larger-than-needed
    // `statvfs` buffer that outlives the call.
    let rc = unsafe { statvfs64(path.as_ptr(), &mut buf) };
    if rc != 0 {
        return None;
    }
    let unit: u64 = if buf.f_frsize != 0 {
        buf.f_frsize
    } else {
        buf.f_bsize
    };
    let total = buf.f_blocks.checked_mul(unit)?;
    let used = buf.f_blocks.saturating_sub(buf.f_bfree).checked_mul(unit)?;
    Some((total, used))
}

pub(super) struct Backend {
    clk_tck: f64,
    page_size: u64,
    prev_cpu: Option<(CpuTicks, Vec<CpuTicks>)>,
    prev_net: Option<(Counter, Counter)>,
    prev_disk: Option<(Counter, Counter)>,
    prev_throttle: Option<u64>,
    procs: HashMap<u32, (u64, Instant)>,
    btime: Option<u64>,
}

impl Backend {
    pub(super) fn new() -> Self {
        Self {
            clk_tck: sysconf_positive(SC_CLK_TCK, 100) as f64,
            page_size: sysconf_positive(SC_PAGESIZE, 4096),
            prev_cpu: None,
            prev_net: None,
            prev_disk: None,
            prev_throttle: None,
            procs: HashMap::new(),
            btime: None,
        }
    }

    pub(super) fn machine(&mut self) -> Machine {
        let mut m = Machine {
            platform: "linux",
            ..Machine::default()
        };
        self.cpu(&mut m);
        if let Some(text) = read("/proc/meminfo") {
            m.memory = procfs::parse_meminfo(&text);
        }
        m.load = read("/proc/loadavg").and_then(|t| procfs::parse_loadavg(&t));
        m.uptime_seconds = read("/proc/uptime").and_then(|t| procfs::parse_uptime(&t));
        m.hostname = read_trim("/proc/sys/kernel/hostname");
        m.model = read_trim("/sys/class/dmi/id/product_name").or_else(|| {
            read("/proc/device-tree/model").map(|s| s.trim_matches('\0').trim().to_owned())
        });
        m.os_version = read("/etc/os-release")
            .or_else(|| read("/usr/lib/os-release"))
            .and_then(|t| procfs::parse_os_release(&t));
        m.disks = disks();
        self.disk_io(&mut m);
        self.network(&mut m);
        battery(&mut m);
        hwmon_sensors(&mut m);
        gpus(&mut m);
        self.thermal(&mut m);
        m
    }

    fn cpu(&mut self, m: &mut Machine) {
        let info = read("/proc/cpuinfo")
            .map(|t| procfs::parse_cpuinfo(&t))
            .unwrap_or_default();
        let stat = read("/proc/stat")
            .map(|t| procfs::parse_stat(&t))
            .unwrap_or_default();
        self.btime = stat.btime.or(self.btime);
        m.cpu.model = info.model;
        m.cpu.logical = Some(if info.logical > 0 {
            info.logical
        } else {
            stat.cores.len() as u32
        })
        .filter(|&n| n > 0);
        m.cpu.physical = info.physical;
        m.cpu.clock_mhz = read_num::<f64>("/sys/devices/system/cpu/cpu0/cpufreq/scaling_cur_freq")
            .map(|khz| khz / 1000.0)
            .or(info.mhz);
        let StatSnapshot { total, cores, .. } = stat;
        if let Some((prev_total, prev_cores)) = &self.prev_cpu {
            if let Some((busy, user, system)) = total.percent_since(prev_total) {
                m.cpu.percent = Some(busy);
                m.cpu.user_percent = Some(user);
                m.cpu.system_percent = Some(system);
            }
            if prev_cores.len() == cores.len() {
                m.cpu.cores = cores
                    .iter()
                    .zip(prev_cores)
                    .map(|(now, prev)| now.percent_since(prev).map_or(0.0, |p| p.0))
                    .collect();
            }
        }
        self.prev_cpu = Some((total, cores));
    }

    fn disk_io(&mut self, m: &mut Machine) {
        let Some((read_total, written_total)) =
            read("/proc/diskstats").and_then(|t| procfs::parse_diskstats(&t))
        else {
            m.unavailable.insert(
                "disk_io",
                "No physical block device reports statistics in /proc/diskstats".into(),
            );
            return;
        };
        m.disk_io.read_bytes_total = Some(read_total);
        m.disk_io.written_bytes_total = Some(written_total);
        let now = (Counter::new(read_total), Counter::new(written_total));
        if let Some(prev) = &self.prev_disk {
            m.disk_io.read_bytes_per_sec = now.0.rate_since(&prev.0);
            m.disk_io.write_bytes_per_sec = now.1.rate_since(&prev.1);
        }
        self.prev_disk = Some(now);
    }

    fn network(&mut self, m: &mut Machine) {
        let Some((rx, tx, n)) = read("/proc/net/dev").and_then(|t| procfs::parse_net_dev(&t))
        else {
            m.unavailable
                .insert("network", "No physical network interface is present".into());
            return;
        };
        m.network.rx_bytes_total = Some(rx);
        m.network.tx_bytes_total = Some(tx);
        m.network.interfaces = Some(n);
        let now = (Counter::new(rx), Counter::new(tx));
        if let Some(prev) = &self.prev_net {
            m.network.rx_bytes_per_sec = now.0.rate_since(&prev.0);
            m.network.tx_bytes_per_sec = now.1.rate_since(&prev.1);
        }
        self.prev_net = Some(now);
    }

    fn thermal(&mut self, m: &mut Machine) {
        let mut sum = 0u64;
        let mut seen = false;
        if let Ok(dir) = fs::read_dir("/sys/devices/system/cpu") {
            for entry in dir.flatten() {
                let base = entry.path().join("thermal_throttle");
                for file in ["core_throttle_count", "package_throttle_count"] {
                    if let Some(v) = read_num::<u64>(base.join(file)) {
                        sum += v;
                        seen = true;
                    }
                }
            }
        }
        if !seen {
            m.unavailable.insert(
                "thermal",
                "The kernel exposes no thermal throttle counters on this CPU (they exist for Intel only)".into(),
            );
            return;
        }
        let level = match self.prev_throttle {
            Some(prev) if sum > prev => ThermalLevel::Throttled,
            Some(_) => ThermalLevel::Nominal,
            None if sum == 0 => ThermalLevel::Nominal,
            None => ThermalLevel::Unknown,
        };
        self.prev_throttle = Some(sum);
        m.thermal = Some(Thermal {
            level,
            speed_limit_percent: None,
        });
    }

    pub(super) fn processes(&mut self) -> Vec<Process> {
        let Ok(dir) = fs::read_dir("/proc") else {
            return Vec::new();
        };
        let mut out = Vec::new();
        let mut live: HashMap<u32, (u64, Instant)> = HashMap::new();
        for entry in dir.flatten() {
            let Some(pid) = entry
                .file_name()
                .to_str()
                .and_then(|n| n.parse::<u32>().ok())
            else {
                continue;
            };
            if let Some((p, sample)) = self.read_process(pid) {
                live.insert(pid, sample);
                out.push(p);
            }
        }
        self.procs = live;
        out
    }

    pub(super) fn process(&mut self, pid: u32) -> Option<Process> {
        let (p, sample) = self.read_process(pid)?;
        self.procs.insert(pid, sample);
        Some(p)
    }

    fn read_process(&mut self, pid: u32) -> Option<(Process, (u64, Instant))> {
        let base = format!("/proc/{pid}");
        let stat = procfs::parse_pid_stat(&procfs::read_lossy(format!("{base}/stat"))?)?;
        let now = Instant::now();
        let cpu_percent = self.procs.get(&pid).and_then(|(ticks, at)| {
            let dt = now.duration_since(*at).as_secs_f64();
            (dt > 0.001 && stat.cpu_ticks >= *ticks)
                .then(|| (stat.cpu_ticks - ticks) as f64 / self.clk_tck / dt * 100.0)
        });
        let cmdline = fs::read(format!("{base}/cmdline"))
            .map(|raw| procfs::parse_cmdline(&raw))
            .unwrap_or_default();
        let command = if cmdline.is_empty() {
            fs::read_link(format!("{base}/exe"))
                .ok()
                .and_then(|p| p.to_str().map(str::to_owned))
                .unwrap_or_else(|| format!("[{}]", stat.comm))
        } else {
            cmdline
        };
        let boot = self.btime.or_else(|| {
            let b = read("/proc/stat").map(|t| procfs::parse_stat(&t))?.btime;
            self.btime = b;
            b
        });
        let start_unix_ms = boot.map_or(0, |b| {
            b * 1000 + (stat.start_ticks as f64 / self.clk_tck * 1000.0) as u64
        });
        Some((
            Process {
                pid,
                ppid: stat.ppid,
                start_unix_ms,
                name: stat.comm,
                command,
                cpu_percent,
                rss_bytes: Some(stat.rss_pages * self.page_size),
            },
            (stat.cpu_ticks, now),
        ))
    }
}

fn disks() -> Vec<Disk> {
    let mounts = read("/proc/self/mounts")
        .map(|t| procfs::parse_mounts(&t))
        .unwrap_or_default();
    mounts
        .into_iter()
        .filter_map(|e| {
            let (total, used) = volume_usage(&e.mount)?;
            (total > 0).then_some(Disk {
                mount: e.mount,
                device: e.device,
                total_bytes: total,
                used_bytes: used,
            })
        })
        .collect()
}

fn battery(m: &mut Machine) {
    let Ok(dir) = fs::read_dir("/sys/class/power_supply") else {
        m.unavailable.insert(
            "battery",
            "No power supply information (/sys/class/power_supply)".into(),
        );
        return;
    };
    let mut on_ac = None;
    let mut found = None;
    for entry in dir.flatten() {
        let p = entry.path();
        match read_trim(p.join("type")).as_deref() {
            Some("Mains") | Some("USB") => {
                if read_num::<u8>(p.join("online")) == Some(1) {
                    on_ac = Some(true);
                } else if on_ac.is_none() {
                    on_ac = Some(false);
                }
            }
            Some("Battery")
                if found.is_none() && read_trim(p.join("scope")).as_deref() != Some("Device") =>
            {
                found = Some(p);
            }
            _ => {}
        }
    }
    let Some(p) = found else {
        m.unavailable
            .insert("battery", "This machine has no battery".into());
        return;
    };
    let state = match read_trim(p.join("status")).as_deref() {
        Some("Charging") => BatteryState::Charging,
        Some("Discharging") => BatteryState::Discharging,
        Some("Full") | Some("Not charging") => BatteryState::Charged,
        _ => BatteryState::Unknown,
    };
    // Power in microwatts, directly or as current * voltage.
    let volts = read_num::<f64>(p.join("voltage_now")).map(|v| v / 1e6);
    let power_uw = read_num::<f64>(p.join("power_now"))
        .or_else(|| Some(read_num::<f64>(p.join("current_now"))? * volts?));
    let watts = power_uw.map(|w| w.abs() / 1e6).filter(|w| *w > 0.0);
    // Energy in microwatt-hours, directly or as charge * voltage.
    let energy = |name: &str, charge: &str| {
        read_num::<f64>(p.join(name)).or_else(|| Some(read_num::<f64>(p.join(charge))? * volts?))
    };
    let (now, full) = (
        energy("energy_now", "charge_now"),
        energy("energy_full", "charge_full"),
    );
    let minutes_remaining = match (state, watts, now, full) {
        (BatteryState::Discharging, Some(w), Some(n), _) => Some(n / 1e6 / w * 60.0),
        (BatteryState::Charging, Some(w), Some(n), Some(f)) => {
            Some((f - n).max(0.0) / 1e6 / w * 60.0)
        }
        _ => None,
    }
    .map(|v| v.round() as u32);
    m.battery = Some(Battery {
        percent: read_num::<f64>(p.join("capacity")),
        state,
        on_ac,
        minutes_remaining,
        cycles: read_num(p.join("cycle_count")).filter(|&c: &u32| c > 0),
        watts,
    });
}

fn hwmon_dirs() -> Vec<std::path::PathBuf> {
    let mut dirs: Vec<_> = fs::read_dir("/sys/class/hwmon")
        .map(|d| d.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    dirs.sort();
    dirs
}

fn hwmon_sensors(m: &mut Machine) {
    for dir in hwmon_dirs() {
        let chip = read_trim(dir.join("name")).unwrap_or_else(|| "hwmon".into());
        let Ok(files) = fs::read_dir(&dir) else {
            continue;
        };
        let mut names: Vec<String> = files
            .flatten()
            .filter_map(|e| e.file_name().into_string().ok())
            .collect();
        names.sort();
        for name in &names {
            if let Some(id) = name.strip_suffix("_input") {
                let label = read_trim(dir.join(format!("{id}_label")))
                    .map_or_else(|| format!("{chip} {id}"), |l| format!("{chip} {l}"));
                if id.starts_with("temp") {
                    if let Some(milli) = read_num::<f64>(dir.join(name)) {
                        m.temps.push(Sensor {
                            label,
                            celsius: milli / 1000.0,
                            critical_celsius: read_num::<f64>(dir.join(format!("{id}_crit")))
                                .map(|c| c / 1000.0),
                        });
                    }
                } else if id.starts_with("fan") {
                    if let Some(rpm) = read_num::<f64>(dir.join(name)) {
                        m.fans.push(Fan { label, rpm });
                    }
                }
            }
        }
    }
    if m.temps.is_empty() {
        // Boards that expose only thermal zones (many ARM systems).
        if let Ok(zones) = fs::read_dir("/sys/class/thermal") {
            let mut zones: Vec<_> = zones
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.join("temp").exists())
                .collect();
            zones.sort();
            for z in zones {
                if let Some(milli) = read_num::<f64>(z.join("temp")) {
                    m.temps.push(Sensor {
                        label: read_trim(z.join("type")).unwrap_or_else(|| "thermal zone".into()),
                        celsius: milli / 1000.0,
                        critical_celsius: None,
                    });
                }
            }
        }
    }
    if m.temps.is_empty() {
        m.unavailable.insert(
            "temps",
            "No hwmon or thermal zone sensors are exposed (common in virtual machines)".into(),
        );
    }
    if m.fans.is_empty() {
        m.unavailable
            .insert("fans", "No fan tachometer is exposed through hwmon".into());
    }
}

fn gpus(m: &mut Machine) {
    let mut cards: Vec<_> = fs::read_dir("/sys/class/drm")
        .map(|d| d.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    cards.retain(|p| {
        p.file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| n.strip_prefix("card"))
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    });
    cards.sort();
    for card in cards {
        let dev = card.join("device");
        let vendor_id = read_trim(dev.join("vendor")).unwrap_or_default();
        let vendor = match vendor_id.as_str() {
            "0x1002" => "AMD",
            "0x10de" => "NVIDIA",
            "0x8086" => "Intel",
            _ => "",
        };
        let driver = read(dev.join("uevent"))
            .and_then(|t| {
                t.lines()
                    .find_map(|l| l.strip_prefix("DRIVER=").map(str::to_owned))
            })
            .unwrap_or_default();
        let name = [vendor, "GPU"]
            .iter()
            .filter(|s| !s.is_empty())
            .copied()
            .collect::<Vec<_>>()
            .join(" ")
            + &if driver.is_empty() {
                String::new()
            } else {
                format!(" ({driver})")
            };
        let hwmon = fs::read_dir(dev.join("hwmon"))
            .ok()
            .and_then(|d| d.flatten().next())
            .map(|e| e.path());
        let from_hwmon = |file: &str| hwmon.as_ref().and_then(|h| read_num::<f64>(h.join(file)));
        m.gpus.push(Gpu {
            name,
            vendor: (!vendor.is_empty()).then(|| vendor.to_owned()),
            util_percent: read_num(dev.join("gpu_busy_percent")),
            mem_used_bytes: read_num(dev.join("mem_info_vram_used")),
            mem_total_bytes: read_num(dev.join("mem_info_vram_total")),
            unified: false,
            temp_c: from_hwmon("temp1_input").map(|t| t / 1000.0),
            cores: None,
            fan_percent: from_hwmon("pwm1")
                .zip(from_hwmon("pwm1_max").or(Some(255.0)))
                .map(|(v, max)| v / max * 100.0),
            power_watts: from_hwmon("power1_average")
                .or_else(|| from_hwmon("power1_input"))
                .map(|w| w / 1e6),
        });
    }
    if m.gpus.is_empty() {
        m.unavailable
            .insert("gpu", "No DRM graphics device is present".into());
    } else if m.gpus.iter().all(|g| g.util_percent.is_none()) {
        m.unavailable.insert(
            "gpu",
            "The kernel driver exposes no utilisation counter (only amdgpu does); vendor tools are not run".into(),
        );
    }
}
