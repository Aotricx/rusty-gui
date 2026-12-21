//! macOS backend: Mach host statistics for CPU and memory, `sysctl` for hardware facts and
//! the interface list, `getfsstat` for volumes, `libproc` for processes, and IOKit for disk
//! counters, GPUs, the battery and the SMC (temperatures, fans). The SMC key list is read
//! once and cached; each sample then reads only the keys that are sensors.

mod iokit;

use super::{
    Battery, BatteryState, Counter, CpuTicks, Disk, DiskIo, Fan, Gpu, Machine, Network, Process,
    Sensor, Thermal, ThermalLevel,
};
use std::collections::{HashMap, HashSet};
use std::ffi::{CString, c_char, c_int, c_void};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

#[repr(C)]
#[derive(Default)]
struct TimebaseInfo {
    numer: u32,
    denom: u32,
}

#[repr(C)]
#[derive(Default)]
struct VmStatistics64 {
    free_count: u32,
    active_count: u32,
    inactive_count: u32,
    wire_count: u32,
    zero_fill_count: u64,
    reactivations: u64,
    pageins: u64,
    pageouts: u64,
    faults: u64,
    cow_faults: u64,
    lookups: u64,
    hits: u64,
    purges: u64,
    purgeable_count: u32,
    speculative_count: u32,
    decompressions: u64,
    compressions: u64,
    swapins: u64,
    swapouts: u64,
    compressor_page_count: u32,
    throttled_count: u32,
    external_page_count: u32,
    internal_page_count: u32,
    total_uncompressed_pages_in_compressor: u64,
}

#[repr(C)]
struct SwapUsage {
    total: u64,
    avail: u64,
    used: u64,
    pagesize: u32,
    encrypted: u8,
}

#[repr(C)]
struct StatFs {
    bsize: u32,
    iosize: i32,
    blocks: u64,
    bfree: u64,
    bavail: u64,
    files: u64,
    ffree: u64,
    fsid: [i32; 2],
    owner: u32,
    kind: u32,
    flags: u32,
    fssubtype: u32,
    fstypename: [c_char; 16],
    mntonname: [c_char; 1024],
    mntfromname: [c_char; 1024],
    flags_ext: u32,
    reserved: [u32; 7],
}

#[repr(C)]
struct ProcBsdInfo {
    flags: u32,
    status: u32,
    xstatus: u32,
    pid: u32,
    ppid: u32,
    uid: u32,
    gid: u32,
    ruid: u32,
    rgid: u32,
    svuid: u32,
    svgid: u32,
    rfu1: u32,
    comm: [c_char; 16],
    name: [c_char; 32],
    nfiles: u32,
    pgid: u32,
    pjobc: u32,
    e_tdev: u32,
    e_tpgid: u32,
    nice: i32,
    start_sec: u64,
    start_usec: u64,
}

#[repr(C)]
#[derive(Default)]
struct ProcTaskInfo {
    virtual_size: u64,
    resident_size: u64,
    total_user: u64,
    total_system: u64,
    threads_user: u64,
    threads_system: u64,
    rest: [i32; 12],
}

unsafe extern "C" {
    fn mach_host_self() -> u32;
    fn mach_task_self() -> u32;
    fn mach_port_deallocate(task: u32, name: u32) -> c_int;
    fn mach_timebase_info(info: *mut TimebaseInfo) -> c_int;
    fn host_processor_info(
        host: u32,
        flavor: c_int,
        count: *mut u32,
        info: *mut *mut u32,
        info_count: *mut u32,
    ) -> c_int;
    fn host_statistics64(host: u32, flavor: c_int, info: *mut c_void, count: *mut u32) -> c_int;
    fn vm_deallocate(task: u32, address: usize, size: usize) -> c_int;
    fn sysctlbyname(
        name: *const c_char,
        old: *mut c_void,
        old_len: *mut usize,
        new: *const c_void,
        new_len: usize,
    ) -> c_int;
    fn sysctl(
        mib: *mut c_int,
        len: u32,
        old: *mut c_void,
        old_len: *mut usize,
        new: *const c_void,
        new_len: usize,
    ) -> c_int;
    fn getloadavg(load: *mut f64, n: c_int) -> c_int;
    // The plain symbol on Intel is the old 32-bit-inode call with a different layout.
    #[cfg_attr(target_arch = "x86_64", link_name = "getfsstat$INODE64")]
    fn getfsstat(buf: *mut StatFs, size: c_int, flags: c_int) -> c_int;
    fn if_indextoname(index: u32, name: *mut c_char) -> *mut c_char;
    fn proc_pidinfo(pid: c_int, flavor: c_int, arg: u64, buffer: *mut c_void, size: c_int)
    -> c_int;
    fn proc_pidpath(pid: c_int, buffer: *mut c_void, size: u32) -> c_int;
    fn notify_register_check(name: *const c_char, token: *mut c_int) -> u32;
    fn notify_get_state(token: c_int, state: *mut u64) -> u32;
    fn notify_cancel(token: c_int) -> u32;
    fn gethostname(name: *mut c_char, len: usize) -> c_int;
}

const PROCESSOR_CPU_LOAD_INFO: c_int = 2;
const HOST_VM_INFO64: c_int = 4;
const MNT_NOWAIT: c_int = 2;
const MNT_LOCAL: u32 = 0x0000_1000;
const MNT_DONTBROWSE: u32 = 0x0010_0000;
const PROC_PIDTBSDINFO: c_int = 3;
const PROC_PIDTASKINFO: c_int = 4;
const IFT_ETHER: u8 = 6;
const IFF_UP: i32 = 1;
const RTM_IFINFO2: u8 = 0x12;

/// A `sysctlbyname` integer.
fn sysctl_u64(name: &str) -> Option<u64> {
    let name = CString::new(name).ok()?;
    let mut value = 0u64;
    let mut len = size_of::<u64>();
    // SAFETY: `value` is a writable buffer of `len` bytes; the kernel writes at most `len`.
    let rc = unsafe {
        sysctlbyname(
            name.as_ptr(),
            (&raw mut value).cast(),
            &mut len,
            std::ptr::null(),
            0,
        )
    };
    if rc != 0 {
        return None;
    }
    // A 4-byte answer fills only the low half of the zeroed 8-byte buffer (little endian).
    Some(value)
}

fn sysctl_string(name: &str) -> Option<String> {
    let name = CString::new(name).ok()?;
    let mut len = 0usize;
    // SAFETY: a null buffer asks for the length.
    if unsafe {
        sysctlbyname(
            name.as_ptr(),
            std::ptr::null_mut(),
            &mut len,
            std::ptr::null(),
            0,
        )
    } != 0
        || len == 0
    {
        return None;
    }
    let mut buf = vec![0u8; len];
    // SAFETY: `buf` is `len` writable bytes.
    if unsafe {
        sysctlbyname(
            name.as_ptr(),
            buf.as_mut_ptr().cast(),
            &mut len,
            std::ptr::null(),
            0,
        )
    } != 0
    {
        return None;
    }
    buf.truncate(len);
    let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    Some(String::from_utf8_lossy(&buf[..end]).into_owned()).filter(|s| !s.is_empty())
}

fn c_chars(chars: &[c_char]) -> String {
    let bytes: Vec<u8> = chars
        .iter()
        .take_while(|&&c| c != 0)
        .map(|&c| c as u8)
        .collect();
    String::from_utf8_lossy(&bytes).into_owned()
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// A sensor key and what it measures.
struct SensorKey {
    key: String,
    label: String,
}

pub(super) struct Backend {
    cpu_prev: Option<(CpuTicks, Vec<CpuTicks>)>,
    net_prev: Option<(Counter, Counter)>,
    disk_prev: Option<(Counter, Counter)>,
    procs: HashMap<u32, (u64, Instant)>,
    timebase: (u64, u64),
    smc: Option<iokit::Smc>,
    temp_keys: Vec<SensorKey>,
    fan_count: usize,
    thermal_token: Option<c_int>,
    /// The host port: every `mach_host_self` call adds a port reference, so it is kept.
    host: u32,
}

impl Backend {
    pub(super) fn new() -> Self {
        let mut tb = TimebaseInfo::default();
        // SAFETY: a valid out structure.
        unsafe { mach_timebase_info(&mut tb) };
        let smc = iokit::Smc::open();
        let mut temp_keys = Vec::new();
        let mut fan_count = 0;
        if let Some(smc) = &smc {
            for key in smc.keys() {
                if key.starts_with('T') && sensor_label(&key).is_some() {
                    // Keep only sensors that currently read as a plausible temperature.
                    if smc
                        .read(&key)
                        .and_then(|v| v.number())
                        .is_some_and(|c| c > 0.0 && c < 150.0)
                    {
                        let label = sensor_label(&key).unwrap_or_default();
                        temp_keys.push(SensorKey { key, label });
                    }
                }
            }
            fan_count = smc
                .read("FNum")
                .and_then(|v| v.number())
                .map_or(0, |n| n as usize);
        }
        let mut token: c_int = 0;
        // SAFETY: a NUL-terminated name and a valid out pointer.
        let thermal_token = (unsafe {
            notify_register_check(
                c"com.apple.system.thermalpressurelevel".as_ptr(),
                &mut token,
            )
        } == 0)
            .then_some(token);
        Self {
            cpu_prev: None,
            net_prev: None,
            disk_prev: None,
            procs: HashMap::new(),
            timebase: (u64::from(tb.numer.max(1)), u64::from(tb.denom.max(1))),
            smc,
            temp_keys,
            fan_count,
            thermal_token,
            // SAFETY: no arguments.
            host: unsafe { mach_host_self() },
        }
    }

    fn ticks_to_ns(&self, ticks: u64) -> u64 {
        (u128::from(ticks) * u128::from(self.timebase.0) / u128::from(self.timebase.1)) as u64
    }

    fn cpu(&mut self, machine: &mut Machine) {
        let mut count = 0u32;
        let mut info: *mut u32 = std::ptr::null_mut();
        let mut info_count = 0u32;
        // SAFETY: out pointers are valid; the returned array is released with vm_deallocate below.
        let rc = unsafe {
            host_processor_info(
                self.host,
                PROCESSOR_CPU_LOAD_INFO,
                &mut count,
                &mut info,
                &mut info_count,
            )
        };
        let cpu = &mut machine.cpu;
        cpu.model = sysctl_string("machdep.cpu.brand_string");
        cpu.logical = sysctl_u64("hw.logicalcpu").map(|n| n as u32);
        cpu.physical = sysctl_u64("hw.physicalcpu").map(|n| n as u32);
        cpu.clock_mhz = sysctl_u64("hw.cpufrequency").map(|hz| hz as f64 / 1e6);
        if rc != 0 || info.is_null() {
            machine
                .unavailable
                .insert("cpu", "host_processor_info failed".into());
            return;
        }
        // SAFETY: the kernel returned `info_count` u32 values at `info`.
        let raw = unsafe { std::slice::from_raw_parts(info, info_count as usize) };
        let cores: Vec<CpuTicks> = raw
            .chunks_exact(4)
            .map(|c| CpuTicks {
                // CPU_STATE_USER, SYSTEM, IDLE, NICE
                user: u64::from(c[0]) + u64::from(c[3]),
                system: u64::from(c[1]),
                idle: u64::from(c[2]),
            })
            .collect();
        // SAFETY: releases the array the kernel allocated in this task.
        unsafe { vm_deallocate(mach_task_self(), info as usize, info_count as usize * 4) };
        let total = cores.iter().fold(CpuTicks::default(), |a, c| CpuTicks {
            user: a.user + c.user,
            system: a.system + c.system,
            idle: a.idle + c.idle,
        });
        if let Some((prev_total, prev_cores)) = &self.cpu_prev {
            if let Some((busy, user, system)) = total.percent_since(prev_total) {
                cpu.percent = Some(busy);
                cpu.user_percent = Some(user);
                cpu.system_percent = Some(system);
            }
            if prev_cores.len() == cores.len() {
                cpu.cores = cores
                    .iter()
                    .zip(prev_cores)
                    .map(|(now, prev)| now.percent_since(prev).map_or(0.0, |p| p.0))
                    .collect();
            }
        }
        self.cpu_prev = Some((total, cores));
    }

    fn memory(&self, machine: &mut Machine) {
        let mem = &mut machine.memory;
        let total = sysctl_u64("hw.memsize");
        mem.total_bytes = total;
        let page = sysctl_u64("vm.pagesize")
            .filter(|&p| p > 0)
            .unwrap_or(16384);
        let mut vm = VmStatistics64::default();
        let mut count = (size_of::<VmStatistics64>() / 4) as u32;
        // SAFETY: `vm` is the documented `vm_statistics64` layout and `count` its size in words.
        let rc = unsafe {
            host_statistics64(self.host, HOST_VM_INFO64, (&raw mut vm).cast(), &mut count)
        };
        if rc == 0 {
            // Activity Monitor's "Memory Used": app memory + wired + compressed.
            let app =
                u64::from(vm.internal_page_count).saturating_sub(u64::from(vm.purgeable_count));
            let used =
                (app + u64::from(vm.wire_count) + u64::from(vm.compressor_page_count)) * page;
            mem.used_bytes = Some(total.map_or(used, |t| used.min(t)));
            mem.available_bytes = total.map(|t| t.saturating_sub(used));
            mem.wired_bytes = Some(u64::from(vm.wire_count) * page);
            mem.compressed_bytes = Some(u64::from(vm.compressor_page_count) * page);
        }
        let mut swap = SwapUsage {
            total: 0,
            avail: 0,
            used: 0,
            pagesize: 0,
            encrypted: 0,
        };
        let mut len = size_of::<SwapUsage>();
        // SAFETY: `swap` matches `struct xsw_usage`.
        let rc = unsafe {
            sysctlbyname(
                c"vm.swapusage".as_ptr(),
                (&raw mut swap).cast(),
                &mut len,
                std::ptr::null(),
                0,
            )
        };
        if rc == 0 {
            mem.swap_total_bytes = Some(swap.total);
            mem.swap_used_bytes = Some(swap.used);
        }
    }

    fn disks(&mut self, machine: &mut Machine) {
        // SAFETY: a null buffer asks for the number of mounts.
        let n = unsafe { getfsstat(std::ptr::null_mut(), 0, MNT_NOWAIT) };
        if n > 0 {
            let mut buf: Vec<StatFs> = Vec::with_capacity(n as usize);
            // SAFETY: the buffer has room for `n` entries; the kernel reports how many it filled.
            let filled = unsafe {
                getfsstat(
                    buf.as_mut_ptr(),
                    (n as usize * size_of::<StatFs>()) as c_int,
                    MNT_NOWAIT,
                )
            };
            if filled > 0 {
                // SAFETY: `filled` entries were initialised by the kernel.
                unsafe { buf.set_len((filled as usize).min(n as usize)) };
            }
            let mut seen = HashSet::new();
            for fs in &buf {
                let mount = c_chars(&fs.mntonname);
                let device = c_chars(&fs.mntfromname);
                let real = fs.flags & MNT_LOCAL != 0
                    && fs.flags & MNT_DONTBROWSE == 0
                    && device.starts_with("/dev/")
                    && !mount.starts_with("/System/Volumes/")
                    && !mount.starts_with("/private/");
                if real && fs.blocks > 0 && seen.insert(mount.clone()) {
                    let block = u64::from(fs.bsize);
                    machine.disks.push(Disk {
                        mount,
                        device,
                        total_bytes: fs.blocks * block,
                        used_bytes: (fs.blocks - fs.bfree.min(fs.blocks)) * block,
                    });
                }
            }
        }
        match iokit::disk_bytes() {
            Some((read, written)) => {
                let (r, w) = (Counter::new(read), Counter::new(written));
                let io = &mut machine.disk_io;
                io.read_bytes_total = Some(read);
                io.written_bytes_total = Some(written);
                if let Some((pr, pw)) = &self.disk_prev {
                    io.read_bytes_per_sec = r.rate_since(pr);
                    io.write_bytes_per_sec = w.rate_since(pw);
                }
                self.disk_prev = Some((r, w));
            }
            None => {
                machine.disk_io = DiskIo::default();
                machine
                    .unavailable
                    .insert("disk_io", "no block storage driver statistics".into());
            }
        }
    }

    fn network(&mut self, machine: &mut Machine) {
        let mut mib = [4, 17, 0, 0, 6, 0]; // CTL_NET, PF_ROUTE, 0, 0, NET_RT_IFLIST2, 0
        let mut len = 0usize;
        // SAFETY: a null buffer asks for the size.
        if unsafe {
            sysctl(
                mib.as_mut_ptr(),
                6,
                std::ptr::null_mut(),
                &mut len,
                std::ptr::null(),
                0,
            )
        } != 0
        {
            machine
                .unavailable
                .insert("network", "the routing sysctl failed".into());
            return;
        }
        let mut buf = vec![0u8; len + len / 8];
        len = buf.len();
        // SAFETY: `buf` is `len` writable bytes.
        if unsafe {
            sysctl(
                mib.as_mut_ptr(),
                6,
                buf.as_mut_ptr().cast(),
                &mut len,
                std::ptr::null(),
                0,
            )
        } != 0
        {
            machine
                .unavailable
                .insert("network", "the routing sysctl failed".into());
            return;
        }
        let (mut rx, mut tx, mut interfaces) = (0u64, 0u64, 0u32);
        let mut at = 0usize;
        while at + 4 <= len {
            let msg_len = usize::from(u16::from_ne_bytes([buf[at], buf[at + 1]]));
            if msg_len == 0 || at + msg_len > len {
                break;
            }
            if buf[at + 3] == RTM_IFINFO2 && msg_len >= 32 + 80 {
                let m = &buf[at..at + msg_len];
                let u32_at = |o: usize| u32::from_ne_bytes([m[o], m[o + 1], m[o + 2], m[o + 3]]);
                let u64_at = |o: usize| {
                    let mut b = [0u8; 8];
                    b.copy_from_slice(&m[o..o + 8]);
                    u64::from_ne_bytes(b)
                };
                let flags = u32_at(8) as i32;
                let index = u32::from(u16::from_ne_bytes([m[12], m[13]]));
                let kind = m[32];
                let mut name = [0 as c_char; 32];
                // SAFETY: `name` is the 16+ bytes `if_indextoname` needs.
                let named = unsafe { !if_indextoname(index, name.as_mut_ptr()).is_null() };
                if named
                    && kind == IFT_ETHER
                    && flags & IFF_UP != 0
                    && c_chars(&name).starts_with("en")
                {
                    interfaces += 1;
                    rx = rx.saturating_add(u64_at(32 + 64));
                    tx = tx.saturating_add(u64_at(32 + 72));
                }
            }
            at += msg_len;
        }
        let net = &mut machine.network;
        *net = Network::default();
        net.interfaces = Some(interfaces);
        net.rx_bytes_total = Some(rx);
        net.tx_bytes_total = Some(tx);
        let (r, t) = (Counter::new(rx), Counter::new(tx));
        if let Some((pr, pt)) = &self.net_prev {
            net.rx_bytes_per_sec = r.rate_since(pr);
            net.tx_bytes_per_sec = t.rate_since(pt);
        }
        self.net_prev = Some((r, t));
    }

    fn sensors(&self, machine: &mut Machine) {
        let Some(smc) = &self.smc else {
            machine
                .unavailable
                .insert("temps", "the SMC is not accessible".into());
            machine
                .unavailable
                .insert("fans", "the SMC is not accessible".into());
            return;
        };
        for sensor in &self.temp_keys {
            if let Some(c) = smc
                .read(&sensor.key)
                .and_then(|v| v.number())
                .filter(|c| *c > 0.0 && *c < 150.0)
            {
                machine.temps.push(Sensor {
                    label: format!("{} ({})", sensor.label, sensor.key),
                    celsius: c,
                    critical_celsius: None,
                });
            }
        }
        if machine.temps.is_empty() {
            machine
                .unavailable
                .insert("temps", "the SMC reports no temperature sensors".into());
        }
        for i in 0..self.fan_count {
            if let Some(rpm) = smc.read(&format!("F{i}Ac")).and_then(|v| v.number()) {
                machine.fans.push(Fan {
                    label: format!("Fan {}", i + 1),
                    rpm,
                });
            }
        }
        if machine.fans.is_empty() {
            machine.unavailable.insert(
                "fans",
                if self.fan_count == 0 {
                    "this Mac has no fans"
                } else {
                    "the SMC reports no fan speeds"
                }
                .into(),
            );
        }
    }

    fn gpus(&self, machine: &mut Machine) {
        let gpu_temps: Vec<f64> = machine
            .temps
            .iter()
            .filter(|t| t.label.starts_with("GPU"))
            .map(|t| t.celsius)
            .collect();
        let mem_total = machine.memory.total_bytes;
        for g in iokit::gpus() {
            machine.gpus.push(Gpu {
                name: g.name,
                vendor: g.vendor,
                util_percent: g.util_percent,
                mem_used_bytes: g.mem_used_bytes,
                mem_total_bytes: g.unified.then_some(mem_total).flatten(),
                unified: g.unified,
                temp_c: (g.unified && !gpu_temps.is_empty())
                    .then(|| gpu_temps.iter().sum::<f64>() / gpu_temps.len() as f64),
                cores: g.cores,
                fan_percent: None,
                power_watts: None,
            });
        }
        if machine.gpus.is_empty() {
            machine
                .unavailable
                .insert("gpu", "no graphics accelerator is registered".into());
        }
    }

    fn battery(machine: &mut Machine) {
        match iokit::battery() {
            Some(b) => {
                let state = match (b.charging, b.charged, b.on_ac) {
                    (Some(true), _, _) => BatteryState::Charging,
                    (_, Some(true), _) => BatteryState::Charged,
                    (_, _, Some(false)) => BatteryState::Discharging,
                    (Some(false), _, Some(true)) => BatteryState::Charged,
                    _ => BatteryState::Unknown,
                };
                let minutes = match state {
                    BatteryState::Charging => b.minutes_to_full,
                    BatteryState::Discharging => b.minutes_to_empty,
                    _ => None,
                };
                machine.battery = Some(Battery {
                    percent: b.percent,
                    state,
                    on_ac: b.on_ac,
                    minutes_remaining: minutes.and_then(|m| u32::try_from(m).ok()),
                    cycles: b.cycles,
                    watts: b.watts,
                });
            }
            None => {
                machine
                    .unavailable
                    .insert("battery", "this Mac has no battery".into());
            }
        }
    }

    fn thermal(&self, machine: &mut Machine) {
        let level = self.thermal_token.and_then(|token| {
            let mut state = 0u64;
            // SAFETY: a registered check token and a valid out pointer.
            (unsafe { notify_get_state(token, &mut state) } == 0).then_some(state)
        });
        match level {
            Some(0) => {
                machine.thermal = Some(Thermal {
                    level: ThermalLevel::Nominal,
                    speed_limit_percent: None,
                });
            }
            Some(_) => {
                machine.thermal = Some(Thermal {
                    level: ThermalLevel::Throttled,
                    speed_limit_percent: None,
                });
            }
            None => {
                machine.unavailable.insert(
                    "thermal",
                    "the thermal pressure notification is not available".into(),
                );
            }
        }
    }

    pub(super) fn machine(&mut self) -> Machine {
        let mut m = Machine {
            platform: "macos",
            ..Machine::default()
        };
        let mut host = [0 as c_char; 256];
        // SAFETY: `host` is a writable buffer of the stated length.
        if unsafe { gethostname(host.as_mut_ptr(), host.len()) } == 0 {
            m.hostname = Some(c_chars(&host)).filter(|h| !h.is_empty());
        }
        m.model = sysctl_string("hw.model");
        m.os_version = sysctl_string("kern.osproductversion");
        let mut boot = [0u8; 16];
        let mut len = boot.len();
        // SAFETY: `boot` matches `struct timeval` (two 64-bit fields on 64-bit macOS).
        if unsafe {
            sysctlbyname(
                c"kern.boottime".as_ptr(),
                boot.as_mut_ptr().cast(),
                &mut len,
                std::ptr::null(),
                0,
            )
        } == 0
        {
            let secs = i64::from_ne_bytes([
                boot[0], boot[1], boot[2], boot[3], boot[4], boot[5], boot[6], boot[7],
            ]);
            let now = (now_ms() / 1000) as i64;
            m.uptime_seconds = u64::try_from(now - secs).ok();
        }
        let mut load = [0f64; 3];
        // SAFETY: `load` has room for three samples.
        if unsafe { getloadavg(load.as_mut_ptr(), 3) } == 3 {
            m.load = Some(load);
        }
        self.cpu(&mut m);
        self.memory(&mut m);
        self.disks(&mut m);
        self.network(&mut m);
        self.sensors(&mut m);
        self.gpus(&mut m);
        Self::battery(&mut m);
        self.thermal(&mut m);
        m
    }

    fn read_process(&mut self, pid: u32, command_line: bool) -> Option<Process> {
        let ipid = c_int::try_from(pid).ok()?;
        let mut bsd: ProcBsdInfo = ProcBsdInfo {
            flags: 0,
            status: 0,
            xstatus: 0,
            pid: 0,
            ppid: 0,
            uid: 0,
            gid: 0,
            ruid: 0,
            rgid: 0,
            svuid: 0,
            svgid: 0,
            rfu1: 0,
            comm: [0; 16],
            name: [0; 32],
            nfiles: 0,
            pgid: 0,
            pjobc: 0,
            e_tdev: 0,
            e_tpgid: 0,
            nice: 0,
            start_sec: 0,
            start_usec: 0,
        };
        // SAFETY: `bsd` is the documented `proc_bsdinfo` layout and the size is passed.
        let got = unsafe {
            proc_pidinfo(
                ipid,
                PROC_PIDTBSDINFO,
                0,
                (&raw mut bsd).cast(),
                size_of::<ProcBsdInfo>() as c_int,
            )
        };
        if got as usize != size_of::<ProcBsdInfo>() {
            return None;
        }
        let mut task = ProcTaskInfo::default();
        // SAFETY: as above for `proc_taskinfo`; kernel and other users' processes may refuse.
        let task_ok = unsafe {
            proc_pidinfo(
                ipid,
                PROC_PIDTASKINFO,
                0,
                (&raw mut task).cast(),
                size_of::<ProcTaskInfo>() as c_int,
            )
        } as usize
            == size_of::<ProcTaskInfo>();
        let mut path = vec![0u8; 4096];
        // SAFETY: a writable buffer of the stated size.
        let n = unsafe { proc_pidpath(ipid, path.as_mut_ptr().cast(), path.len() as u32) };
        let exe = if n > 0 {
            String::from_utf8_lossy(&path[..n as usize]).into_owned()
        } else {
            String::new()
        };
        let name = {
            let long = c_chars(&bsd.name);
            if long.is_empty() {
                c_chars(&bsd.comm)
            } else {
                long
            }
        };
        let command = if command_line {
            command_of(pid).unwrap_or_else(|| {
                if exe.is_empty() {
                    name.clone()
                } else {
                    exe.clone()
                }
            })
        } else if exe.is_empty() {
            name.clone()
        } else {
            exe
        };
        let mut cpu_percent = None;
        if task_ok {
            let ns = self.ticks_to_ns(task.total_user.saturating_add(task.total_system));
            let now = Instant::now();
            if let Some((prev_ns, prev_at)) = self.procs.get(&pid) {
                let dt = now.duration_since(*prev_at).as_secs_f64();
                if dt > 0.001 && ns >= *prev_ns {
                    cpu_percent = Some((ns - prev_ns) as f64 / 1e9 / dt * 100.0);
                }
            }
            self.procs.insert(pid, (ns, now));
        }
        Some(Process {
            pid,
            ppid: bsd.ppid,
            start_unix_ms: bsd.start_sec * 1000 + bsd.start_usec / 1000,
            name,
            command,
            cpu_percent,
            rss_bytes: task_ok.then_some(task.resident_size),
        })
    }

    pub(super) fn processes(&mut self) -> Vec<Process> {
        // The kernel's process table lists every process; `proc_pidinfo` then adds memory and
        // CPU time for the ones this user may inspect. The rest keep only what the table has.
        let mut out = Vec::new();
        let mut live = HashSet::new();
        for entry in kinfo(None) {
            let process = self
                .read_process(entry.pid, false)
                .unwrap_or_else(|| entry.process());
            live.insert(process.pid);
            out.push(process);
        }
        self.procs.retain(|pid, _| live.contains(pid));
        out
    }

    pub(super) fn process(&mut self, pid: u32) -> Option<Process> {
        self.read_process(pid, true)
            .or_else(|| kinfo(Some(pid)).into_iter().next().map(|e| e.process()))
    }
}

/// One entry of the kernel process table (`KERN_PROC`).
struct Kinfo {
    pid: u32,
    ppid: u32,
    start_unix_ms: u64,
    comm: String,
}

impl Kinfo {
    fn process(&self) -> Process {
        Process {
            pid: self.pid,
            ppid: self.ppid,
            start_unix_ms: self.start_unix_ms,
            name: self.comm.clone(),
            command: self.comm.clone(),
            cpu_percent: None,
            rss_bytes: None,
        }
    }
}

const KINFO_SIZE: usize = 648;

/// Reads the process table, all processes or one pid. Offsets are those of `struct
/// kinfo_proc` on 64-bit macOS (checked by `kinfo_offsets_match_the_header`).
fn kinfo(pid: Option<u32>) -> Vec<Kinfo> {
    let mut mib: Vec<c_int> = match pid {
        Some(p) => match c_int::try_from(p) {
            Ok(p) => vec![1, 14, 1, p], // CTL_KERN, KERN_PROC, KERN_PROC_PID, pid
            Err(_) => return Vec::new(),
        },
        None => vec![1, 14, 0], // CTL_KERN, KERN_PROC, KERN_PROC_ALL
    };
    let mut len = 0usize;
    // SAFETY: a null buffer asks for the size.
    if unsafe {
        sysctl(
            mib.as_mut_ptr(),
            mib.len() as u32,
            std::ptr::null_mut(),
            &mut len,
            std::ptr::null(),
            0,
        )
    } != 0
    {
        return Vec::new();
    }
    // The table can grow between the two calls.
    let mut buf = vec![0u8; len + len / 4 + KINFO_SIZE * 8];
    len = buf.len();
    // SAFETY: `buf` is `len` writable bytes.
    if unsafe {
        sysctl(
            mib.as_mut_ptr(),
            mib.len() as u32,
            buf.as_mut_ptr().cast(),
            &mut len,
            std::ptr::null(),
            0,
        )
    } != 0
    {
        return Vec::new();
    }
    parse_kinfo(&buf[..len])
}

fn parse_kinfo(buf: &[u8]) -> Vec<Kinfo> {
    buf.chunks_exact(KINFO_SIZE)
        .filter_map(|e| {
            let i32_at = |o: usize| i32::from_ne_bytes([e[o], e[o + 1], e[o + 2], e[o + 3]]);
            let sec = i64::from_ne_bytes([e[0], e[1], e[2], e[3], e[4], e[5], e[6], e[7]]);
            let usec = i64::from(i32_at(8));
            let pid = u32::try_from(i32_at(40)).ok().filter(|&p| p > 0)?;
            Some(Kinfo {
                pid,
                ppid: u32::try_from(i32_at(560)).unwrap_or(0),
                start_unix_ms: u64::try_from(sec * 1000 + usec / 1000).unwrap_or(0),
                comm: c_chars(&e[243..260].iter().map(|&b| b as c_char).collect::<Vec<_>>()),
            })
        })
        .collect()
}

/// Temperature key prefixes the SMC publishes, as labels. Unknown `T` keys are ignored.
fn sensor_label(key: &str) -> Option<String> {
    let label = match key.get(..2)? {
        "Tp" | "Te" | "Tf" | "TC" => "CPU",
        "Tg" | "TG" => "GPU",
        "TB" => "Battery",
        "Ts" | "TW" | "Ta" | "TA" => "Ambient",
        "TM" | "Tm" => "Memory",
        "TN" => "Chipset",
        "TS" | "TH" | "TL" => "Storage",
        _ => return None,
    };
    Some(label.to_owned())
}

/// The command line of a process: its arguments from `KERN_PROCARGS2`, `None` when the
/// kernel refuses (other users' processes).
fn command_of(pid: u32) -> Option<String> {
    let mut mib = [1, 49, c_int::try_from(pid).ok()?]; // CTL_KERN, KERN_PROCARGS2, pid
    let mut len = 0usize;
    // SAFETY: a null buffer asks for the size.
    if unsafe {
        sysctl(
            mib.as_mut_ptr(),
            3,
            std::ptr::null_mut(),
            &mut len,
            std::ptr::null(),
            0,
        )
    } != 0
        || len < 8
    {
        return None;
    }
    let mut buf = vec![0u8; len];
    // SAFETY: `buf` is `len` writable bytes.
    if unsafe {
        sysctl(
            mib.as_mut_ptr(),
            3,
            buf.as_mut_ptr().cast(),
            &mut len,
            std::ptr::null(),
            0,
        )
    } != 0
    {
        return None;
    }
    buf.truncate(len);
    parse_procargs(&buf)
}

/// `argc` (native-endian i32), the executable path, NUL padding, then `argc` strings.
fn parse_procargs(buf: &[u8]) -> Option<String> {
    let argc = i32::from_ne_bytes(buf.get(..4)?.try_into().ok()?);
    let rest = &buf[4..];
    let exe_end = rest.iter().position(|&b| b == 0)?;
    let mut at = exe_end;
    while rest.get(at) == Some(&0) {
        at += 1;
    }
    let args: Vec<String> = rest[at..]
        .split(|&b| b == 0)
        .take(argc.max(0) as usize)
        .map(|a| String::from_utf8_lossy(a).into_owned())
        .collect();
    Some(args.join(" ")).filter(|s| !s.is_empty())
}

impl Drop for Backend {
    fn drop(&mut self) {
        if let Some(token) = self.thermal_token.take() {
            // SAFETY: a token registered in `new`, cancelled once.
            unsafe { notify_cancel(token) };
        }
        // SAFETY: gives back the one reference `new` took.
        unsafe { mach_port_deallocate(mach_task_self(), self.host) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn procargs_are_split_after_the_executable_padding() {
        let mut buf = 3i32.to_ne_bytes().to_vec();
        buf.extend_from_slice(b"/bin/echo\0\0\0echo\0hello world\0-n\0PATH=/bin\0");
        assert_eq!(parse_procargs(&buf).as_deref(), Some("echo hello world -n"));
        assert!(parse_procargs(&[1, 0]).is_none());
    }

    #[test]
    fn kinfo_offsets_match_the_header() {
        let mut e = vec![0u8; KINFO_SIZE];
        e[0..8].copy_from_slice(&1_700_000_000i64.to_ne_bytes());
        e[8..12].copy_from_slice(&250_000i32.to_ne_bytes());
        e[40..44].copy_from_slice(&321i32.to_ne_bytes());
        e[243..247].copy_from_slice(b"tool");
        e[560..564].copy_from_slice(&7i32.to_ne_bytes());
        let list = parse_kinfo(&e);
        assert_eq!(list.len(), 1);
        assert_eq!(
            (list[0].pid, list[0].ppid, list[0].comm.as_str()),
            (321, 7, "tool")
        );
        assert_eq!(list[0].start_unix_ms, 1_700_000_000_250);
        // The live table agrees with the OS about this process.
        assert!(
            kinfo(Some(std::process::id()))
                .iter()
                .any(|k| k.pid == std::process::id())
        );
    }

    #[test]
    fn sensor_prefixes_label_cpu_and_gpu() {
        assert_eq!(sensor_label("Tp01").as_deref(), Some("CPU"));
        assert_eq!(sensor_label("Tg0f").as_deref(), Some("GPU"));
        assert!(sensor_label("Tz99").is_none());
    }

    #[test]
    fn struct_layouts_match_the_kernel_headers() {
        assert_eq!(size_of::<StatFs>(), 2168);
        assert_eq!(size_of::<ProcBsdInfo>(), 136);
        assert_eq!(size_of::<ProcTaskInfo>(), 96);
        assert_eq!(size_of::<VmStatistics64>(), 152);
    }

    #[test]
    fn sampling_keeps_one_host_port_reference_and_lists_the_root_disk() {
        unsafe extern "C" {
            fn mach_port_get_refs(task: u32, name: u32, right: u32, refs: *mut u32) -> c_int;
        }
        let mut backend = Backend::new();
        let refs = |host| {
            let mut n = 0u32;
            // SAFETY: the task's own port and a valid out pointer. 0 is a send right.
            let rc = unsafe { mach_port_get_refs(mach_task_self(), host, 0, &mut n) };
            assert_eq!(rc, 0);
            n
        };
        let before = refs(backend.host);
        let mut machine = Machine::default();
        for _ in 0..200 {
            backend.cpu(&mut machine);
        }
        // Other tests may build samplers of their own meanwhile.
        assert!(refs(backend.host) < before + 50);
        backend.disks(&mut machine);
        assert!(
            machine
                .disks
                .iter()
                .any(|d| d.mount == "/" && d.total_bytes > 0),
            "{:?}",
            machine.disks
        );
    }
}
