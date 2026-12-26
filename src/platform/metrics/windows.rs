//! Windows backend: `NtQuerySystemInformation` for per-core CPU time and page files,
//! `GlobalMemoryStatusEx`, `GetIfTable2`, `IOCTL_DISK_PERFORMANCE`, `GetSystemPowerStatus`,
//! `CallNtPowerInformation` for clock and throttling, DXGI plus PDH "GPU Engine" counters for
//! graphics, and ToolHelp with `GetProcessTimes` for processes.
//!
//! Temperatures and fans are reported as unavailable: Windows has no unprivileged,
//! driver-independent API for them.

#![allow(clippy::upper_case_acronyms, clashing_extern_declarations)]

use super::{
    Battery, BatteryState, Counter, CpuTicks, Disk, Gpu, Machine, Process, Thermal, ThermalLevel,
};
use std::collections::HashMap;
use std::ffi::c_void;
use std::time::Instant;

type Handle = *mut c_void;
const INVALID_HANDLE: Handle = usize::MAX as Handle;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct FileTime {
    low: u32,
    high: u32,
}

impl FileTime {
    fn as_u64(self) -> u64 {
        (u64::from(self.high) << 32) | u64::from(self.low)
    }
}

/// Creation time of process `pid` in Unix milliseconds; `None` when the process is gone or
/// refuses a limited-information handle (protected processes, other users').
pub(crate) fn process_start_time_ms(pid: u32) -> Option<u64> {
    /// 100 ns ticks between 1601-01-01 (FILETIME) and 1970-01-01.
    const FILETIME_UNIX_EPOCH: u64 = 116_444_736_000_000_000;
    // PROCESS_QUERY_LIMITED_INFORMATION
    // SAFETY: opens a process for limited queries; failure is reported as `None`.
    let h = unsafe { OpenProcess(0x1000, 0, pid) };
    if h.is_null() {
        return None;
    }
    let h = Owned(h);
    let (mut created, mut exit, mut kernel, mut user) = (
        FileTime::default(),
        FileTime::default(),
        FileTime::default(),
        FileTime::default(),
    );
    // SAFETY: four valid FILETIME out-pointers.
    let ok = unsafe { GetProcessTimes(h.0, &mut created, &mut exit, &mut kernel, &mut user) };
    (ok != 0).then(|| created.as_u64().saturating_sub(FILETIME_UNIX_EPOCH) / 10_000)
}

#[repr(C)]
struct MemoryStatusEx {
    length: u32,
    memory_load: u32,
    total_phys: u64,
    avail_phys: u64,
    total_page_file: u64,
    avail_page_file: u64,
    total_virtual: u64,
    avail_virtual: u64,
    avail_extended_virtual: u64,
}

#[repr(C)]
struct PerformanceInformation {
    cb: u32,
    commit_total: usize,
    commit_limit: usize,
    commit_peak: usize,
    physical_total: usize,
    physical_available: usize,
    system_cache: usize,
    kernel_total: usize,
    kernel_paged: usize,
    kernel_nonpaged: usize,
    page_size: usize,
    handle_count: u32,
    process_count: u32,
    thread_count: u32,
}

#[repr(C)]
struct SystemPowerStatus {
    ac_line_status: u8,
    battery_flag: u8,
    battery_life_percent: u8,
    system_status_flags: u8,
    battery_life_time: u32,
    battery_full_life_time: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct ProcessorPerformance {
    idle: i64,
    kernel: i64,
    user: i64,
    dpc: i64,
    interrupt: i64,
    interrupt_count: u32,
    pad: u32,
}

#[repr(C)]
struct ProcessorPowerInformation {
    number: u32,
    max_mhz: u32,
    current_mhz: u32,
    mhz_limit: u32,
    max_idle_state: u32,
    current_idle_state: u32,
}

#[repr(C)]
struct OsVersionInfo {
    size: u32,
    major: u32,
    minor: u32,
    build: u32,
    platform: u32,
    csd: [u16; 128],
}

#[repr(C)]
struct DiskPerformance {
    bytes_read: i64,
    bytes_written: i64,
    read_time: i64,
    write_time: i64,
    idle_time: i64,
    read_count: u32,
    write_count: u32,
    queue_depth: u32,
    split_count: u32,
    query_time: i64,
    storage_device_number: u32,
    storage_manager_name: [u16; 8],
}

#[repr(C)]
struct Guid {
    d1: u32,
    d2: u16,
    d3: u16,
    d4: [u8; 8],
}

/// `MIB_IF_ROW2` (1352 bytes), fields up to the octet counters this module reads and the
/// rest as one padded tail so the stride through `MIB_IF_TABLE2` is exact.
#[repr(C)]
struct IfRow {
    luid: u64,
    index: u32,
    guid: Guid,
    alias: [u16; 257],
    description: [u16; 257],
    phys_len: u32,
    phys: [u8; 32],
    perm_phys: [u8; 32],
    mtu: u32,
    if_type: u32,
    tunnel_type: u32,
    media_type: u32,
    phys_medium: u32,
    access_type: u32,
    direction_type: u32,
    flags: u8,
    oper_status: u32,
    admin_status: u32,
    media_connect_state: u32,
    network_guid: Guid,
    connection_type: u32,
    transmit_speed: u64,
    receive_speed: u64,
    in_octets: u64,
    in_other: [u64; 8],
    out_octets: u64,
    out_other: [u64; 8],
}

#[repr(C)]
struct IfTable {
    count: u32,
    table: [IfRow; 1],
}

#[repr(C)]
struct ProcessEntry {
    size: u32,
    usage: u32,
    pid: u32,
    heap: usize,
    module: u32,
    threads: u32,
    ppid: u32,
    pri: i32,
    flags: u32,
    exe: [u16; 260],
}

#[repr(C)]
struct ProcessMemoryCounters {
    cb: u32,
    page_faults: u32,
    peak_working_set: usize,
    working_set: usize,
    quota: [usize; 4],
    pagefile: usize,
    peak_pagefile: usize,
}

#[repr(C)]
struct DxgiAdapterDesc1 {
    description: [u16; 128],
    vendor_id: u32,
    device_id: u32,
    sub_sys_id: u32,
    revision: u32,
    dedicated_video: usize,
    dedicated_system: usize,
    shared_system: usize,
    luid_low: u32,
    luid_high: i32,
    flags: u32,
}

#[repr(C)]
struct PdhItem {
    name: *const u16,
    status: u32,
    value: f64,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GlobalMemoryStatusEx(buf: *mut MemoryStatusEx) -> i32;
    fn K32GetPerformanceInfo(buf: *mut PerformanceInformation, cb: u32) -> i32;
    fn GetTickCount64() -> u64;
    fn GetComputerNameExW(kind: u32, buf: *mut u16, size: *mut u32) -> i32;
    fn GetLogicalDrives() -> u32;
    fn GetDriveTypeW(root: *const u16) -> u32;
    fn GetDiskFreeSpaceExW(
        root: *const u16,
        avail: *mut u64,
        total: *mut u64,
        free: *mut u64,
    ) -> i32;
    fn GetSystemPowerStatus(buf: *mut SystemPowerStatus) -> i32;
    fn GetActiveProcessorCount(group: u16) -> u32;
    fn GetLogicalProcessorInformationEx(kind: u32, buf: *mut u8, len: *mut u32) -> i32;
    fn CreateFileW(
        name: *const u16,
        access: u32,
        share: u32,
        security: *const c_void,
        creation: u32,
        flags: u32,
        template: Handle,
    ) -> Handle;
    fn DeviceIoControl(
        dev: Handle,
        code: u32,
        input: *const c_void,
        in_len: u32,
        output: *mut c_void,
        out_len: u32,
        returned: *mut u32,
        overlapped: *mut c_void,
    ) -> i32;
    fn CloseHandle(h: Handle) -> i32;
    fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> Handle;
    fn Process32FirstW(snapshot: Handle, entry: *mut ProcessEntry) -> i32;
    fn Process32NextW(snapshot: Handle, entry: *mut ProcessEntry) -> i32;
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> Handle;
    fn GetProcessTimes(
        h: Handle,
        creation: *mut FileTime,
        exit: *mut FileTime,
        kernel: *mut FileTime,
        user: *mut FileTime,
    ) -> i32;
    fn K32GetProcessMemoryInfo(h: Handle, buf: *mut ProcessMemoryCounters, cb: u32) -> i32;
    fn QueryFullProcessImageNameW(h: Handle, flags: u32, buf: *mut u16, size: *mut u32) -> i32;
}

#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtQuerySystemInformation(class: u32, buf: *mut c_void, len: u32, returned: *mut u32) -> i32;
    fn NtQueryInformationProcess(
        h: Handle,
        class: u32,
        buf: *mut c_void,
        len: u32,
        returned: *mut u32,
    ) -> i32;
    fn RtlGetVersion(info: *mut OsVersionInfo) -> i32;
}

#[link(name = "advapi32")]
unsafe extern "system" {
    fn RegGetValueW(
        key: isize,
        sub: *const u16,
        value: *const u16,
        flags: u32,
        kind: *mut u32,
        data: *mut c_void,
        size: *mut u32,
    ) -> i32;
}

#[link(name = "iphlpapi")]
unsafe extern "system" {
    fn GetIfTable2(table: *mut *mut IfTable) -> u32;
    fn FreeMibTable(table: *mut c_void);
}

#[link(name = "powrprof")]
unsafe extern "system" {
    fn CallNtPowerInformation(
        level: u32,
        input: *const c_void,
        in_len: u32,
        output: *mut c_void,
        out_len: u32,
    ) -> i32;
}

#[link(name = "dxgi")]
unsafe extern "system" {
    fn CreateDXGIFactory1(iid: *const Guid, out: *mut *mut c_void) -> i32;
}

#[link(name = "pdh")]
unsafe extern "system" {
    fn PdhOpenQueryW(source: *const u16, user: usize, query: *mut isize) -> i32;
    fn PdhAddEnglishCounterW(
        query: isize,
        path: *const u16,
        user: usize,
        counter: *mut isize,
    ) -> i32;
    fn PdhCollectQueryData(query: isize) -> i32;
    fn PdhGetFormattedCounterArrayW(
        counter: isize,
        format: u32,
        size: *mut u32,
        count: *mut u32,
        buf: *mut c_void,
    ) -> i32;
    fn PdhCloseQuery(query: isize) -> i32;
}

const HKLM: isize = 0x8000_0002_u32 as i32 as isize;
const PDH_MORE_DATA: i32 = 0x800007D2_u32 as i32;
const PDH_FMT_DOUBLE: u32 = 0x200;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn from_wide(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

fn registry_string(sub: &str, name: &str) -> Option<String> {
    let (sub, name) = (wide(sub), wide(name));
    let mut buf = [0u16; 256];
    let mut size = (buf.len() * 2) as u32;
    // SAFETY: both names are NUL terminated and `buf` has `size` bytes of storage.
    let rc = unsafe {
        RegGetValueW(
            HKLM,
            sub.as_ptr(),
            name.as_ptr(),
            0x2,
            std::ptr::null_mut(),
            buf.as_mut_ptr().cast(),
            &mut size,
        )
    };
    (rc == 0)
        .then(|| from_wide(&buf).trim().to_owned())
        .filter(|s| !s.is_empty())
}

fn registry_dword(sub: &str, name: &str) -> Option<u32> {
    let (sub, name) = (wide(sub), wide(name));
    let mut value = 0u32;
    let mut size = 4u32;
    // SAFETY: as above, with a 4 byte DWORD destination.
    let rc = unsafe {
        RegGetValueW(
            HKLM,
            sub.as_ptr(),
            name.as_ptr(),
            0x10,
            std::ptr::null_mut(),
            (&mut value as *mut u32).cast(),
            &mut size,
        )
    };
    (rc == 0).then_some(value)
}

fn filetime_to_unix_ms(ft: u64) -> u64 {
    ft.saturating_sub(116_444_736_000_000_000) / 10_000
}

/// An owned process or device handle.
struct Owned(Handle);

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: the handle was returned by a successful Win32 call and is closed once.
        unsafe { CloseHandle(self.0) };
    }
}

pub(super) struct Backend {
    prev_cpu: Option<(CpuTicks, Vec<CpuTicks>)>,
    prev_net: Option<(Counter, Counter)>,
    prev_disk: Option<(Counter, Counter)>,
    procs: HashMap<u32, (u64, Instant)>,
    pdh: Option<PdhGpu>,
    pdh_tried: bool,
}

/// PDH query for the "GPU Engine" and "GPU Adapter Memory" counter sets.
struct PdhGpu {
    query: isize,
    util: isize,
    mem: isize,
    collected: bool,
}

impl Drop for PdhGpu {
    fn drop(&mut self) {
        // SAFETY: `query` came from `PdhOpenQueryW` and is closed once; this also frees its counters.
        unsafe { PdhCloseQuery(self.query) };
    }
}

impl PdhGpu {
    fn open() -> Option<Self> {
        let mut query = 0isize;
        // SAFETY: a null source selects live data; `query` receives the new handle.
        if unsafe { PdhOpenQueryW(std::ptr::null(), 0, &mut query) } != 0 {
            return None;
        }
        let add = |path: &str| {
            let path = wide(path);
            let mut counter = 0isize;
            // SAFETY: `path` is NUL terminated and `counter` receives the handle.
            (unsafe { PdhAddEnglishCounterW(query, path.as_ptr(), 0, &mut counter) } == 0)
                .then_some(counter)
        };
        let (util, mem) = (
            add("\\GPU Engine(*)\\Utilization Percentage"),
            add("\\GPU Adapter Memory(*)\\Dedicated Usage"),
        );
        match (util, mem) {
            (Some(util), Some(mem)) => Some(Self {
                query,
                util,
                mem,
                collected: false,
            }),
            _ => {
                // SAFETY: closing the query opened above.
                unsafe { PdhCloseQuery(query) };
                None
            }
        }
    }

    fn array(counter: isize) -> Vec<(String, f64)> {
        let (mut size, mut count) = (0u32, 0u32);
        // SAFETY: a null buffer with size 0 asks for the required size.
        let rc = unsafe {
            PdhGetFormattedCounterArrayW(
                counter,
                PDH_FMT_DOUBLE,
                &mut size,
                &mut count,
                std::ptr::null_mut(),
            )
        };
        if rc != PDH_MORE_DATA || size == 0 {
            return Vec::new();
        }
        let mut buf = vec![0u64; (size as usize).div_ceil(8)];
        // SAFETY: `buf` is 8-byte aligned and at least `size` bytes, as requested.
        let rc = unsafe {
            PdhGetFormattedCounterArrayW(
                counter,
                PDH_FMT_DOUBLE,
                &mut size,
                &mut count,
                buf.as_mut_ptr().cast(),
            )
        };
        if rc != 0 {
            return Vec::new();
        }
        let items = buf.as_ptr().cast::<PdhItem>();
        (0..count as usize)
            .filter_map(|i| {
                // SAFETY: PDH wrote `count` items at the start of `buf`; each name points
                // into the same buffer and is NUL terminated.
                let item = unsafe { &*items.add(i) };
                if item.name.is_null() || item.status != 0 {
                    return None;
                }
                let mut len = 0;
                // SAFETY: the name is NUL terminated inside `buf`.
                while unsafe { *item.name.add(len) } != 0 {
                    len += 1;
                }
                // SAFETY: `len` units were just read from the same allocation.
                let name =
                    String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(item.name, len) });
                Some((name, item.value))
            })
            .collect()
    }

    /// Per adapter LUID key (`luid_0x..._0x...`): busiest engine type percent, and dedicated bytes in use.
    fn read(&mut self) -> Option<HashMap<String, (f64, Option<u64>)>> {
        // SAFETY: the query handle is valid for the life of `self`.
        let rc = unsafe { PdhCollectQueryData(self.query) };
        let first = !self.collected;
        self.collected = true;
        if rc != 0 || first {
            return None; // rate counters need two collections
        }
        let luid_of = |name: &str| {
            let start = name.find("luid_")?;
            let mut parts = name[start..].splitn(4, '_');
            let (_, hi, lo) = (parts.next()?, parts.next()?, parts.next()?);
            Some(format!(
                "luid_{}_{}",
                hi.to_ascii_lowercase(),
                lo.to_ascii_lowercase()
            ))
        };
        let mut engines: HashMap<(String, String), f64> = HashMap::new();
        for (name, v) in Self::array(self.util) {
            let (Some(luid), Some(kind)) = (luid_of(&name), name.rsplit("engtype_").next()) else {
                continue;
            };
            *engines.entry((luid, kind.to_owned())).or_default() += v;
        }
        let mut out: HashMap<String, (f64, Option<u64>)> = HashMap::new();
        for ((luid, _), v) in engines {
            let e = out.entry(luid).or_insert((0.0, None));
            e.0 = e.0.max(v);
        }
        for (name, v) in Self::array(self.mem) {
            if let Some(luid) = luid_of(&name) {
                out.entry(luid).or_insert((0.0, None)).1 = Some(v as u64);
            }
        }
        Some(out)
    }
}

impl Backend {
    pub(super) fn new() -> Self {
        Self {
            prev_cpu: None,
            prev_net: None,
            prev_disk: None,
            procs: HashMap::new(),
            pdh: None,
            pdh_tried: false,
        }
    }

    pub(super) fn machine(&mut self) -> Machine {
        let mut m = Machine {
            platform: "windows",
            ..Machine::default()
        };
        self.cpu(&mut m);
        memory(&mut m);
        // SAFETY: plain query with no arguments.
        m.uptime_seconds = Some(unsafe { GetTickCount64() } / 1000);
        m.hostname = hostname();
        m.model = registry_string("HARDWARE\\DESCRIPTION\\System\\BIOS", "SystemProductName");
        m.os_version = os_version();
        m.disks = disks();
        self.disk_io(&mut m);
        self.network(&mut m);
        battery(&mut m);
        self.gpus(&mut m);
        m.unavailable.insert(
            "temps",
            "Windows has no unprivileged temperature API; sensors need a vendor driver".into(),
        );
        m.unavailable.insert(
            "fans",
            "Windows has no unprivileged fan API; sensors need a vendor driver".into(),
        );
        m
    }

    fn cpu(&mut self, m: &mut Machine) {
        const CPU_KEY: &str = "HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0";
        m.cpu.model = registry_string(CPU_KEY, "ProcessorNameString");
        // SAFETY: 0xFFFF is ALL_PROCESSOR_GROUPS.
        let logical = unsafe { GetActiveProcessorCount(0xFFFF) };
        m.cpu.logical = (logical > 0).then_some(logical);
        m.cpu.physical = physical_cores();
        let mut cores = vec![ProcessorPerformance::default(); logical.max(1) as usize];
        let mut returned = 0u32;
        // SAFETY: class 8 is SystemProcessorPerformanceInformation; the buffer holds
        // `cores.len()` 48-byte records and `returned` receives the bytes written.
        let rc = unsafe {
            NtQuerySystemInformation(
                8,
                cores.as_mut_ptr().cast(),
                (cores.len() * size_of::<ProcessorPerformance>()) as u32,
                &mut returned,
            )
        };
        let (total, per_core): (CpuTicks, Vec<CpuTicks>) = if rc >= 0 {
            cores.truncate(returned as usize / size_of::<ProcessorPerformance>());
            let ticks: Vec<CpuTicks> = cores
                .iter()
                .map(|c| CpuTicks {
                    user: c.user.max(0) as u64,
                    system: (c.kernel - c.idle).max(0) as u64,
                    idle: c.idle.max(0) as u64,
                })
                .collect();
            let sum = ticks.iter().fold(CpuTicks::default(), |a, t| CpuTicks {
                user: a.user + t.user,
                system: a.system + t.system,
                idle: a.idle + t.idle,
            });
            (sum, ticks)
        } else {
            (CpuTicks::default(), Vec::new())
        };
        if per_core.is_empty() {
            m.unavailable.insert(
                "cpu",
                "NtQuerySystemInformation refused the processor counters".into(),
            );
        } else if let Some((pt, pc)) = &self.prev_cpu {
            if let Some((busy, user, system)) = total.percent_since(pt) {
                m.cpu.percent = Some(busy);
                m.cpu.user_percent = Some(user);
                m.cpu.system_percent = Some(system);
            }
            if pc.len() == per_core.len() {
                m.cpu.cores = per_core
                    .iter()
                    .zip(pc)
                    .map(|(n, p)| n.percent_since(p).map_or(0.0, |v| v.0))
                    .collect();
            }
        }
        if !per_core.is_empty() {
            self.prev_cpu = Some((total, per_core));
        }
        // Clock and throttling.
        let n = logical.max(1) as usize;
        let mut power: Vec<ProcessorPowerInformation> = (0..n)
            .map(|_| ProcessorPowerInformation {
                number: 0,
                max_mhz: 0,
                current_mhz: 0,
                mhz_limit: 0,
                max_idle_state: 0,
                current_idle_state: 0,
            })
            .collect();
        // SAFETY: level 11 is ProcessorInformation; the output buffer is `n` records.
        let rc = unsafe {
            CallNtPowerInformation(
                11,
                std::ptr::null(),
                0,
                power.as_mut_ptr().cast(),
                (n * size_of::<ProcessorPowerInformation>()) as u32,
            )
        };
        if rc >= 0 && !power.is_empty() {
            let count = power.len() as f64;
            m.cpu.clock_mhz =
                Some(power.iter().map(|p| f64::from(p.current_mhz)).sum::<f64>() / count)
                    .filter(|v| *v > 0.0)
                    .or_else(|| registry_dword(CPU_KEY, "~MHz").map(f64::from));
            let limit = power
                .iter()
                .filter(|p| p.max_mhz > 0)
                .map(|p| f64::from(p.mhz_limit) / f64::from(p.max_mhz) * 100.0)
                .fold(None, |a: Option<f64>, v| Some(a.map_or(v, |a| a.min(v))));
            m.thermal = limit.map(|l| Thermal {
                level: if l < 99.5 {
                    ThermalLevel::Throttled
                } else {
                    ThermalLevel::Nominal
                },
                speed_limit_percent: Some(l.min(100.0)),
            });
        } else {
            m.cpu.clock_mhz = registry_dword(CPU_KEY, "~MHz").map(f64::from);
        }
        if m.thermal.is_none() {
            m.unavailable.insert(
                "thermal",
                "The power manager did not report processor limits".into(),
            );
        }
    }

    fn disk_io(&mut self, m: &mut Machine) {
        let (mut read, mut written, mut any) = (0u64, 0u64, false);
        for n in 0..32 {
            let path = wide(&format!("\\\\.\\PhysicalDrive{n}"));
            // SAFETY: opens the device for attribute queries only (access 0, share read/write).
            let h = unsafe {
                CreateFileW(
                    path.as_ptr(),
                    0,
                    3,
                    std::ptr::null(),
                    3,
                    0,
                    std::ptr::null_mut(),
                )
            };
            if h == INVALID_HANDLE {
                continue;
            }
            let dev = Owned(h);
            let mut perf = std::mem::MaybeUninit::<DiskPerformance>::zeroed();
            let mut returned = 0u32;
            // SAFETY: IOCTL_DISK_PERFORMANCE (0x70020) writes one DISK_PERFORMANCE into `perf`.
            let ok = unsafe {
                DeviceIoControl(
                    dev.0,
                    0x0007_0020,
                    std::ptr::null(),
                    0,
                    perf.as_mut_ptr().cast(),
                    size_of::<DiskPerformance>() as u32,
                    &mut returned,
                    std::ptr::null_mut(),
                )
            };
            if ok != 0 {
                // SAFETY: the call succeeded and filled the zero-initialised struct.
                let p = unsafe { perf.assume_init() };
                read += p.bytes_read.max(0) as u64;
                written += p.bytes_written.max(0) as u64;
                any = true;
            }
        }
        if !any {
            m.unavailable.insert("disk_io", "Disk performance counters could not be opened (they may be disabled or need elevation)".into());
            return;
        }
        m.disk_io.read_bytes_total = Some(read);
        m.disk_io.written_bytes_total = Some(written);
        let now = (Counter::new(read), Counter::new(written));
        if let Some(prev) = &self.prev_disk {
            m.disk_io.read_bytes_per_sec = now.0.rate_since(&prev.0);
            m.disk_io.write_bytes_per_sec = now.1.rate_since(&prev.1);
        }
        self.prev_disk = Some(now);
    }

    fn network(&mut self, m: &mut Machine) {
        let mut table: *mut IfTable = std::ptr::null_mut();
        // SAFETY: on success `table` points to a system-allocated MIB_IF_TABLE2 freed below.
        if unsafe { GetIfTable2(&mut table) } != 0 || table.is_null() {
            m.unavailable.insert("network", "GetIfTable2 failed".into());
            return;
        }
        let (mut rx, mut tx, mut n) = (0u64, 0u64, 0u32);
        // SAFETY: `table` is valid until `FreeMibTable`; `count` rows follow the header.
        unsafe {
            let count = (*table).count as usize;
            let rows = std::ptr::addr_of!((*table).table).cast::<IfRow>();
            for i in 0..count {
                let row = &*rows.add(i);
                let hardware = row.flags & 1 != 0;
                // 24 loopback, 131 tunnel; oper status 1 is up.
                if hardware && row.oper_status == 1 && row.if_type != 24 && row.if_type != 131 {
                    rx += row.in_octets;
                    tx += row.out_octets;
                    n += 1;
                }
            }
            FreeMibTable(table.cast());
        }
        if n == 0 {
            m.unavailable
                .insert("network", "No connected physical network interface".into());
            return;
        }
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

    fn gpus(&mut self, m: &mut Machine) {
        let mut adapters = dxgi_adapters();
        if !self.pdh_tried {
            self.pdh_tried = true;
            self.pdh = PdhGpu::open();
        }
        let usage = self.pdh.as_mut().and_then(PdhGpu::read);
        for (gpu, luid) in &mut adapters {
            if let Some((util, used)) = usage.as_ref().and_then(|u| u.get(luid)) {
                gpu.util_percent = Some(util.min(100.0));
                gpu.mem_used_bytes = *used;
            }
        }
        m.gpus = adapters.into_iter().map(|(g, _)| g).collect();
        if m.gpus.is_empty() {
            m.unavailable
                .insert("gpu", "DXGI reports no graphics adapter".into());
        } else if m.gpus.iter().all(|g| g.util_percent.is_none()) {
            let why = if self.pdh.is_none() {
                "The \"GPU Engine\" performance counters are not available on this system"
            } else {
                "GPU utilisation is a rate and needs a second sample"
            };
            m.unavailable.insert("gpu", why.into());
        }
    }

    pub(super) fn processes(&mut self) -> Vec<Process> {
        // SAFETY: TH32CS_SNAPPROCESS (2) snapshot of all processes.
        let snap = unsafe { CreateToolhelp32Snapshot(2, 0) };
        if snap == INVALID_HANDLE {
            return Vec::new();
        }
        let snap = Owned(snap);
        let mut entry = ProcessEntry {
            size: size_of::<ProcessEntry>() as u32,
            usage: 0,
            pid: 0,
            heap: 0,
            module: 0,
            threads: 0,
            ppid: 0,
            pri: 0,
            flags: 0,
            exe: [0; 260],
        };
        let mut out = Vec::new();
        let mut live = HashMap::new();
        // SAFETY: `entry.size` is set; the snapshot handle is valid while `snap` lives.
        let mut ok = unsafe { Process32FirstW(snap.0, &mut entry) } != 0;
        while ok {
            let name = from_wide(&entry.exe);
            if let Some((p, sample)) = self.read_process(entry.pid, entry.ppid, name) {
                live.insert(p.pid, sample);
                out.push(p);
            }
            // SAFETY: same snapshot and entry as above.
            ok = unsafe { Process32NextW(snap.0, &mut entry) } != 0;
        }
        self.procs = live;
        out
    }

    pub(super) fn process(&mut self, pid: u32) -> Option<Process> {
        // Parent and name come from a snapshot so the single-pid read matches the listing.
        // SAFETY: as in `processes`.
        let snap = unsafe { CreateToolhelp32Snapshot(2, 0) };
        if snap == INVALID_HANDLE {
            return None;
        }
        let snap = Owned(snap);
        let mut entry = ProcessEntry {
            size: size_of::<ProcessEntry>() as u32,
            usage: 0,
            pid: 0,
            heap: 0,
            module: 0,
            threads: 0,
            ppid: 0,
            pri: 0,
            flags: 0,
            exe: [0; 260],
        };
        // SAFETY: as in `processes`.
        let mut ok = unsafe { Process32FirstW(snap.0, &mut entry) } != 0;
        while ok {
            if entry.pid == pid {
                let (p, sample) = self.read_process(pid, entry.ppid, from_wide(&entry.exe))?;
                self.procs.insert(pid, sample);
                return Some(p);
            }
            // SAFETY: as above.
            ok = unsafe { Process32NextW(snap.0, &mut entry) } != 0;
        }
        None
    }

    fn read_process(
        &mut self,
        pid: u32,
        ppid: u32,
        name: String,
    ) -> Option<(Process, (u64, Instant))> {
        // PROCESS_QUERY_LIMITED_INFORMATION
        // SAFETY: opens a process for limited queries; failure (protected process) is skipped.
        let h = unsafe { OpenProcess(0x1000, 0, pid) };
        if h.is_null() {
            return None;
        }
        let h = Owned(h);
        let (mut created, mut exit, mut kernel, mut user) = (
            FileTime::default(),
            FileTime::default(),
            FileTime::default(),
            FileTime::default(),
        );
        // SAFETY: four valid FILETIME out-pointers.
        if unsafe { GetProcessTimes(h.0, &mut created, &mut exit, &mut kernel, &mut user) } == 0 {
            return None;
        }
        let cpu_100ns = kernel.as_u64() + user.as_u64();
        let now = Instant::now();
        let cpu_percent = self.procs.get(&pid).and_then(|(prev, at)| {
            let dt = now.duration_since(*at).as_secs_f64();
            (dt > 0.001 && cpu_100ns >= *prev).then(|| (cpu_100ns - prev) as f64 / 1e7 / dt * 100.0)
        });
        let mut counters = std::mem::MaybeUninit::<ProcessMemoryCounters>::zeroed();
        // SAFETY: `counters` is a zeroed PROCESS_MEMORY_COUNTERS of the stated size.
        let rss_bytes = (unsafe {
            K32GetProcessMemoryInfo(
                h.0,
                counters.as_mut_ptr(),
                size_of::<ProcessMemoryCounters>() as u32,
            )
        } != 0)
            // SAFETY: the call filled the struct.
            .then(|| unsafe { counters.assume_init() }.working_set as u64);
        let command = command_line(h.0)
            .or_else(|| image_path(h.0))
            .unwrap_or_else(|| name.clone());
        Some((
            Process {
                pid,
                ppid,
                start_unix_ms: filetime_to_unix_ms(created.as_u64()),
                name,
                command,
                cpu_percent,
                rss_bytes,
            },
            (cpu_100ns, now),
        ))
    }
}

fn memory(m: &mut Machine) {
    let mut s = MemoryStatusEx {
        length: size_of::<MemoryStatusEx>() as u32,
        memory_load: 0,
        total_phys: 0,
        avail_phys: 0,
        total_page_file: 0,
        avail_page_file: 0,
        total_virtual: 0,
        avail_virtual: 0,
        avail_extended_virtual: 0,
    };
    // SAFETY: `length` is set as the API requires.
    if unsafe { GlobalMemoryStatusEx(&mut s) } != 0 {
        m.memory.total_bytes = Some(s.total_phys);
        m.memory.available_bytes = Some(s.avail_phys);
        m.memory.used_bytes = Some(s.total_phys.saturating_sub(s.avail_phys));
    }
    // Page files: SystemPageFileInformation (18), a linked list of SYSTEM_PAGEFILE_INFORMATION.
    let page = {
        let mut p = PerformanceInformation {
            cb: size_of::<PerformanceInformation>() as u32,
            commit_total: 0,
            commit_limit: 0,
            commit_peak: 0,
            physical_total: 0,
            physical_available: 0,
            system_cache: 0,
            kernel_total: 0,
            kernel_paged: 0,
            kernel_nonpaged: 0,
            page_size: 0,
            handle_count: 0,
            process_count: 0,
            thread_count: 0,
        };
        // SAFETY: `cb` is set and `p` is the documented structure.
        (unsafe { K32GetPerformanceInfo(&mut p, p.cb) } != 0)
            .then_some(p.page_size as u64)
            .filter(|&v| v > 0)
            .unwrap_or(4096)
    };
    let mut buf = vec![0u64; 512];
    let mut returned = 0u32;
    // SAFETY: the buffer is 8-byte aligned with the stated length.
    let rc = unsafe {
        NtQuerySystemInformation(
            18,
            buf.as_mut_ptr().cast(),
            (buf.len() * 8) as u32,
            &mut returned,
        )
    };
    if rc >= 0 {
        let base = buf.as_ptr().cast::<u8>();
        let (mut total, mut used, mut offset) = (0u64, 0u64, 0usize);
        loop {
            // SAFETY: each entry starts with NextEntryOffset, TotalSize and TotalInUse (u32
            // each) and entries stay inside the `returned` bytes the kernel wrote.
            let (next, size, in_use) = unsafe {
                let e = base.add(offset).cast::<u32>();
                (*e as usize, u64::from(*e.add(1)), u64::from(*e.add(2)))
            };
            total += size * page;
            used += in_use * page;
            if next == 0 || offset + next + 12 > returned as usize {
                break;
            }
            offset += next;
        }
        m.memory.swap_total_bytes = Some(total);
        m.memory.swap_used_bytes = Some(used);
    }
}

fn hostname() -> Option<String> {
    let mut buf = [0u16; 256];
    let mut size = buf.len() as u32;
    // SAFETY: kind 1 is ComputerNameDnsHostname; `size` is the buffer length in characters.
    (unsafe { GetComputerNameExW(1, buf.as_mut_ptr(), &mut size) } != 0)
        .then(|| from_wide(&buf[..size as usize]))
}

fn os_version() -> Option<String> {
    let mut v = OsVersionInfo {
        size: size_of::<OsVersionInfo>() as u32,
        major: 0,
        minor: 0,
        build: 0,
        platform: 0,
        csd: [0; 128],
    };
    // SAFETY: `size` is set; RtlGetVersion cannot fail with a valid pointer.
    (unsafe { RtlGetVersion(&mut v) } >= 0).then(|| {
        let name = registry_string(
            "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion",
            "ProductName",
        )
        .unwrap_or_else(|| "Windows".into());
        // The registry of Windows 11 still says "Windows 10 Pro". Its builds begin at 22000.
        let name = match name.strip_prefix("Windows 10") {
            Some(edition) if v.build >= 22000 => format!("Windows 11{edition}"),
            _ => name,
        };
        format!("{name} ({}.{}.{})", v.major, v.minor, v.build)
    })
}

fn physical_cores() -> Option<u32> {
    let mut len = 0u32;
    // SAFETY: relationship 0 is RelationProcessorCore; a null buffer asks for the size.
    unsafe { GetLogicalProcessorInformationEx(0, std::ptr::null_mut(), &mut len) };
    if len == 0 {
        return None;
    }
    let mut buf = vec![0u8; len as usize];
    // SAFETY: the buffer is `len` bytes as requested.
    if unsafe { GetLogicalProcessorInformationEx(0, buf.as_mut_ptr(), &mut len) } == 0 {
        return None;
    }
    let (mut count, mut offset) = (0u32, 0usize);
    while offset + 8 <= len as usize {
        let size = u32::from_le_bytes([
            buf[offset + 4],
            buf[offset + 5],
            buf[offset + 6],
            buf[offset + 7],
        ]) as usize;
        if size == 0 {
            break;
        }
        count += 1; // each record is one core (relationship was fixed to cores)
        offset += size;
    }
    (count > 0).then_some(count)
}

fn disks() -> Vec<Disk> {
    // SAFETY: plain query with no arguments.
    let mask = unsafe { GetLogicalDrives() };
    (0..26)
        .filter(|bit| mask & (1 << bit) != 0)
        .filter_map(|bit| {
            let letter = (b'A' + bit as u8) as char;
            let root = wide(&format!("{letter}:\\"));
            // SAFETY: `root` is NUL terminated; 3 is DRIVE_FIXED.
            if unsafe { GetDriveTypeW(root.as_ptr()) } != 3 {
                return None;
            }
            let (mut avail, mut total, mut free) = (0u64, 0u64, 0u64);
            // SAFETY: three valid u64 out-pointers.
            (unsafe { GetDiskFreeSpaceExW(root.as_ptr(), &mut avail, &mut total, &mut free) } != 0
                && total > 0)
                .then(|| Disk {
                    mount: format!("{letter}:\\"),
                    device: format!("{letter}:"),
                    total_bytes: total,
                    used_bytes: total.saturating_sub(free),
                })
        })
        .collect()
}

fn battery(m: &mut Machine) {
    let mut s = SystemPowerStatus {
        ac_line_status: 0,
        battery_flag: 0,
        battery_life_percent: 0,
        system_status_flags: 0,
        battery_life_time: 0,
        battery_full_life_time: 0,
    };
    // SAFETY: a valid out-pointer.
    if unsafe { GetSystemPowerStatus(&mut s) } == 0 {
        m.unavailable
            .insert("battery", "GetSystemPowerStatus failed".into());
        return;
    }
    if s.battery_flag == 255 || s.battery_flag & 128 != 0 {
        m.unavailable
            .insert("battery", "This machine has no battery".into());
        return;
    }
    let on_ac = match s.ac_line_status {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    };
    let percent = (s.battery_life_percent <= 100).then(|| f64::from(s.battery_life_percent));
    let state = if s.battery_flag & 8 != 0 {
        BatteryState::Charging
    } else {
        match on_ac {
            Some(false) => BatteryState::Discharging,
            Some(true) => BatteryState::Charged,
            None => BatteryState::Unknown,
        }
    };
    m.battery = Some(Battery {
        percent,
        state,
        on_ac,
        minutes_remaining: (s.battery_life_time != u32::MAX && state == BatteryState::Discharging)
            .then_some(s.battery_life_time / 60),
        cycles: None,
        watts: None,
    });
}

fn guid_iid_factory1() -> Guid {
    // IID_IDXGIFactory1 {770aae78-f26f-4dba-a829-253c83d1b387}
    Guid {
        d1: 0x770a_ae78,
        d2: 0xf26f,
        d3: 0x4dba,
        d4: [0xa8, 0x29, 0x25, 0x3c, 0x83, 0xd1, 0xb3, 0x87],
    }
}

/// Hardware adapters with the PDH key (`luid_0x<high>_0x<low>`) that identifies each one.
fn dxgi_adapters() -> Vec<(Gpu, String)> {
    type Fn1 = unsafe extern "system" fn(*mut c_void) -> u32;
    type EnumFn = unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> i32;
    type DescFn = unsafe extern "system" fn(*mut c_void, *mut DxgiAdapterDesc1) -> i32;
    let mut out = Vec::new();
    let mut factory: *mut c_void = std::ptr::null_mut();
    let iid = guid_iid_factory1();
    // SAFETY: `iid` is a valid GUID; on success `factory` is an owned IDXGIFactory1.
    if unsafe { CreateDXGIFactory1(&iid, &mut factory) } < 0 || factory.is_null() {
        return out;
    }
    // SAFETY: COM objects start with a pointer to their vtable. IDXGIFactory1 slots: 2 Release,
    // 12 EnumAdapters1. IDXGIAdapter1 slots: 2 Release, 10 GetDesc1.
    unsafe {
        let vtable = |obj: *mut c_void| *obj.cast::<*const *const c_void>();
        let enum_adapters: EnumFn = std::mem::transmute(*vtable(factory).add(12));
        for i in 0.. {
            let mut adapter: *mut c_void = std::ptr::null_mut();
            if enum_adapters(factory, i, &mut adapter) < 0 || adapter.is_null() {
                break;
            }
            let get_desc: DescFn = std::mem::transmute(*vtable(adapter).add(10));
            let mut desc = std::mem::MaybeUninit::<DxgiAdapterDesc1>::zeroed();
            if get_desc(adapter, desc.as_mut_ptr()) >= 0 {
                let d = desc.assume_init();
                // DXGI_ADAPTER_FLAG_SOFTWARE (2) is the basic render driver.
                if d.flags & 2 == 0 {
                    let vendor = match d.vendor_id {
                        0x10de => Some("NVIDIA"),
                        0x1002 | 0x1022 => Some("AMD"),
                        0x8086 => Some("Intel"),
                        0x1414 => Some("Microsoft"),
                        _ => None,
                    };
                    out.push((
                        Gpu {
                            name: from_wide(&d.description),
                            vendor: vendor.map(str::to_owned),
                            util_percent: None,
                            mem_used_bytes: None,
                            mem_total_bytes: Some(d.dedicated_video as u64).filter(|&v| v > 0),
                            unified: d.dedicated_video == 0,
                            temp_c: None,
                            cores: None,
                            fan_percent: None,
                            power_watts: None,
                        },
                        format!("luid_0x{:08x}_0x{:08x}", d.luid_high as u32, d.luid_low),
                    ));
                }
            }
            let release: Fn1 = std::mem::transmute(*vtable(adapter).add(2));
            release(adapter);
        }
        let release: Fn1 = std::mem::transmute(*vtable(factory).add(2));
        release(factory);
    }
    out
}

fn image_path(h: Handle) -> Option<String> {
    let mut buf = [0u16; 1024];
    let mut size = buf.len() as u32;
    // SAFETY: `size` is the buffer length in characters; flags 0 asks for the Win32 path.
    (unsafe { QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut size) } != 0)
        .then(|| from_wide(&buf[..size as usize]))
}

/// The command line (`ProcessCommandLineInformation`, Windows 8.1 and later).
fn command_line(h: Handle) -> Option<String> {
    let mut buf = vec![0u64; 4096]; // 32 KiB, 8-byte aligned
    let mut returned = 0u32;
    // SAFETY: class 60 writes a UNICODE_STRING followed by its characters into the buffer.
    let rc = unsafe {
        NtQueryInformationProcess(
            h,
            60,
            buf.as_mut_ptr().cast(),
            (buf.len() * 8) as u32,
            &mut returned,
        )
    };
    if rc < 0 {
        return None;
    }
    let base = buf.as_ptr().cast::<u8>();
    // SAFETY: UNICODE_STRING is { u16 length (bytes), u16 max, pad, *u16 buffer } and the
    // buffer pointer refers into `buf`, which holds `length` bytes of UTF-16.
    let text = unsafe {
        let length = usize::from(*base.cast::<u16>());
        let ptr = *base.add(8).cast::<*const u16>();
        let end = base.add(buf.len() * 8);
        if ptr.is_null() || ptr.cast::<u8>() < base || ptr.cast::<u8>().add(length) > end {
            return None;
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(ptr, length / 2))
    };
    Some(text.trim().to_owned()).filter(|s| !s.is_empty())
}
