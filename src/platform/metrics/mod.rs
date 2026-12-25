//! System metrics for the task-manager style screens: CPU per core and total, memory and
//! swap, disks (usage and IO), network throughput, battery, temperatures, fans, GPU
//! utilisation, thermal state and per-process CPU and memory by pid.
//!
//! The field set mirrors what the original app's `agent.resources@1` machine snapshot
//! reports. A reading the platform cannot give is `None` (or an empty list) and the
//! reason is recorded in [`Machine::unavailable`]; it is never reported as zero.
//!
//! Rates (CPU percent, network and disk throughput, per-process CPU) are differences
//! between two samples, so a fresh [`Sampler`] reports them as `None` on its first call
//! and real values from the second call on. Calls block for a few milliseconds up to
//! tens of milliseconds (process enumeration): keep them off the UI thread.
//!
//! | Platform | Sources |
//! |---|---|
//! | macOS | Mach `host_processor_info` / `host_statistics64`, `sysctl`, `getfsstat`, `getifaddrs`, IOKit (disk counters, GPU, battery, SMC temperatures and fans), `libproc` |
//! | Linux | `/proc`, `/sys` (hwmon, thermal, power_supply, drm, devfreq), `statvfs` |
//! | Windows | `GetSystemTimes`, `GlobalMemoryStatusEx`, `GetIfTable2`, PDH counters, `GetSystemPowerStatus`, ToolHelp and `GetProcessTimes` |

use std::collections::BTreeMap;
#[cfg(any(target_os = "macos", target_os = "linux", windows))]
use std::time::{Duration, Instant};

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos as imp;

#[cfg(any(target_os = "linux", test))]
mod procfs;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
use linux as imp;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as imp;
#[cfg(windows)]
pub(crate) use windows::process_start_time_ms;

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
mod unsupported;
#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
use unsupported as imp;

/// The processor time the calling thread has used. Unlike a clock it stands still while other
/// programs have the processor, so a limit on it holds on a busy machine too. `None` where the
/// system does not tell.
#[must_use]
pub fn thread_cpu_time() -> Option<std::time::Duration> {
    thread_clock::now()
}

/// What the clock of an X display reads, in milliseconds.
#[cfg(target_os = "linux")]
pub(crate) fn display_clock() -> Option<u32> {
    // `CLOCK_MONOTONIC`. The display counts in 32 bits and starts again at zero.
    thread_clock::read(1).map(|time| time.as_millis() as u32)
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
mod thread_clock {
    use std::ffi::{c_int, c_long};

    #[repr(C)]
    struct Timespec {
        seconds: c_long,
        nanos: c_long,
    }
    unsafe extern "C" {
        fn clock_gettime(clock: c_int, out: *mut Timespec) -> c_int;
    }
    /// `CLOCK_THREAD_CPUTIME_ID`
    const CLOCK: c_int = if cfg!(target_os = "macos") { 16 } else { 3 };

    pub fn now() -> Option<std::time::Duration> {
        read(CLOCK)
    }

    pub fn read(clock: c_int) -> Option<std::time::Duration> {
        let mut out = Timespec {
            seconds: 0,
            nanos: 0,
        };
        // SAFETY: `out` is writable and has the layout of `struct timespec`.
        if unsafe { clock_gettime(clock, &raw mut out) } != 0 {
            return None;
        }
        Some(std::time::Duration::new(
            out.seconds.try_into().ok()?,
            out.nanos.try_into().ok()?,
        ))
    }
}

#[cfg(windows)]
mod thread_clock {
    use std::ffi::c_void;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentThread() -> *mut c_void;
        fn GetThreadTimes(
            thread: *mut c_void,
            created: *mut u64,
            exit: *mut u64,
            kernel: *mut u64,
            user: *mut u64,
        ) -> i32;
    }

    pub fn now() -> Option<std::time::Duration> {
        let (mut created, mut exit, mut kernel, mut user) = (0, 0, 0, 0);
        // SAFETY: every pointer is a writable FILETIME-sized value; the handle is the pseudo
        // handle of this thread.
        let ok = unsafe {
            GetThreadTimes(
                GetCurrentThread(),
                &raw mut created,
                &raw mut exit,
                &raw mut kernel,
                &raw mut user,
            )
        };
        (ok != 0).then(|| std::time::Duration::from_nanos((kernel + user) * 100))
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
mod thread_clock {
    pub fn now() -> Option<std::time::Duration> {
        None
    }
}

/// CPU utilisation. Percentages are `0.0..=100.0` of the whole machine (per core for
/// [`Self::cores`]).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Cpu {
    /// Marketing name of the processor.
    pub model: Option<String>,
    /// Logical processors.
    pub logical: Option<u32>,
    /// Physical cores.
    pub physical: Option<u32>,
    /// Busy percentage over all logical processors since the previous sample.
    pub percent: Option<f64>,
    /// Share spent in user mode.
    pub user_percent: Option<f64>,
    /// Share spent in the kernel.
    pub system_percent: Option<f64>,
    /// One busy percentage per logical processor, in core order.
    pub cores: Vec<f64>,
    /// Current clock in MHz.
    pub clock_mhz: Option<f64>,
}

/// Memory and swap in bytes.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Memory {
    /// Installed physical memory.
    pub total_bytes: Option<u64>,
    /// Memory in use (total minus what can be reclaimed without swapping).
    pub used_bytes: Option<u64>,
    /// Memory available to new work.
    pub available_bytes: Option<u64>,
    /// Memory the kernel cannot page out (macOS).
    pub wired_bytes: Option<u64>,
    /// Memory held in the compressor (macOS).
    pub compressed_bytes: Option<u64>,
    /// Swap space.
    pub swap_total_bytes: Option<u64>,
    /// Swap in use.
    pub swap_used_bytes: Option<u64>,
}

/// A graphics processor.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Gpu {
    /// Device name.
    pub name: String,
    /// Vendor name.
    pub vendor: Option<String>,
    /// Utilisation percentage.
    pub util_percent: Option<f64>,
    /// Memory in use.
    pub mem_used_bytes: Option<u64>,
    /// Memory installed.
    pub mem_total_bytes: Option<u64>,
    /// The memory is the system's (unified memory).
    pub unified: bool,
    /// Temperature in degrees Celsius.
    pub temp_c: Option<f64>,
    /// Shader or GPU core count.
    pub cores: Option<u32>,
    /// Fan speed percentage.
    pub fan_percent: Option<f64>,
    /// Power draw in watts.
    pub power_watts: Option<f64>,
}

/// A temperature sensor.
#[derive(Debug, Clone, PartialEq)]
pub struct Sensor {
    /// Sensor label.
    pub label: String,
    /// Reading in degrees Celsius.
    pub celsius: f64,
    /// Critical threshold in degrees Celsius, when the platform gives one.
    pub critical_celsius: Option<f64>,
}

/// A fan.
#[derive(Debug, Clone, PartialEq)]
pub struct Fan {
    /// Fan label.
    pub label: String,
    /// Speed in revolutions per minute.
    pub rpm: f64,
}

/// A mounted volume.
#[derive(Debug, Clone, PartialEq)]
pub struct Disk {
    /// Mount point (a drive letter such as `C:\` on Windows).
    pub mount: String,
    /// Device node or volume name.
    pub device: String,
    /// Capacity in bytes.
    pub total_bytes: u64,
    /// Bytes in use.
    pub used_bytes: u64,
}

/// Machine-wide storage throughput.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DiskIo {
    /// Bytes read since boot.
    pub read_bytes_total: Option<u64>,
    /// Bytes written since boot.
    pub written_bytes_total: Option<u64>,
    /// Read rate since the previous sample.
    pub read_bytes_per_sec: Option<f64>,
    /// Write rate since the previous sample.
    pub write_bytes_per_sec: Option<f64>,
}

/// Network throughput summed over the physical interfaces (loopback and tunnels excluded).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Network {
    /// Receive rate since the previous sample.
    pub rx_bytes_per_sec: Option<f64>,
    /// Transmit rate since the previous sample.
    pub tx_bytes_per_sec: Option<f64>,
    /// Bytes received since boot.
    pub rx_bytes_total: Option<u64>,
    /// Bytes sent since boot.
    pub tx_bytes_total: Option<u64>,
    /// Interfaces counted.
    pub interfaces: Option<u32>,
}

/// Charging state of a battery.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BatteryState {
    /// Taking charge.
    Charging,
    /// Running on battery.
    Discharging,
    /// Full and on mains power.
    Charged,
    /// The platform did not say.
    Unknown,
}

/// The internal battery.
#[derive(Debug, Clone, PartialEq)]
pub struct Battery {
    /// Charge percentage.
    pub percent: Option<f64>,
    /// Charging state.
    pub state: BatteryState,
    /// Whether mains power is connected.
    pub on_ac: Option<bool>,
    /// Estimated minutes to empty (discharging) or to full (charging).
    pub minutes_remaining: Option<u32>,
    /// Charge cycles.
    pub cycles: Option<u32>,
    /// Power flowing in or out, in watts.
    pub watts: Option<f64>,
}

/// Thermal throttling.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThermalLevel {
    /// No throttling.
    Nominal,
    /// The system is limiting performance to stay cool.
    Throttled,
    /// The platform did not say.
    Unknown,
}

/// Thermal state.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Thermal {
    /// Throttling level.
    pub level: ThermalLevel,
    /// CPU speed limit as a percentage, when reported.
    pub speed_limit_percent: Option<f64>,
}

/// One machine reading.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Machine {
    /// `macos`, `linux` or `windows`.
    pub platform: &'static str,
    /// CPU architecture, as in `std::env::consts::ARCH`.
    pub arch: &'static str,
    /// Host name.
    pub hostname: Option<String>,
    /// Hardware model.
    pub model: Option<String>,
    /// Operating system version.
    pub os_version: Option<String>,
    /// Seconds since boot.
    pub uptime_seconds: Option<u64>,
    /// 1, 5 and 15 minute load averages (not available on Windows).
    pub load: Option<[f64; 3]>,
    /// Processor utilisation.
    pub cpu: Cpu,
    /// Memory and swap.
    pub memory: Memory,
    /// Graphics processors.
    pub gpus: Vec<Gpu>,
    /// Temperature sensors.
    pub temps: Vec<Sensor>,
    /// Fans.
    pub fans: Vec<Fan>,
    /// Mounted volumes.
    pub disks: Vec<Disk>,
    /// Storage throughput.
    pub disk_io: DiskIo,
    /// Network throughput.
    pub network: Network,
    /// Battery, absent on machines without one.
    pub battery: Option<Battery>,
    /// Thermal state.
    pub thermal: Option<Thermal>,
    /// Metric group (`cpu`, `gpu`, `temps`, `fans`, `battery`, `thermal`, `disk_io`,
    /// `network`) to the reason it has no reading on this machine.
    pub unavailable: BTreeMap<&'static str, String>,
}

/// One process.
#[derive(Debug, Clone, PartialEq)]
pub struct Process {
    /// Process id.
    pub pid: u32,
    /// Parent process id.
    pub ppid: u32,
    /// Start time in milliseconds since the Unix epoch. With `pid` it identifies the
    /// process: a reused pid has another start.
    pub start_unix_ms: u64,
    /// Executable name.
    pub name: String,
    /// Full command line where the platform allows reading it, else the executable path.
    pub command: String,
    /// CPU use as a percentage of one core since the previous sample (`None` on the first).
    pub cpu_percent: Option<f64>,
    /// Resident memory in bytes.
    pub rss_bytes: Option<u64>,
}

/// Takes readings; holds the previous sample so rates can be computed.
pub struct Sampler {
    backend: imp::Backend,
}

impl Default for Sampler {
    fn default() -> Self {
        Self::new()
    }
}

impl Sampler {
    /// Creates a sampler. The first reading has no rates.
    pub fn new() -> Self {
        Self {
            backend: imp::Backend::new(),
        }
    }

    /// Reads the machine.
    pub fn machine(&mut self) -> Machine {
        let mut machine = self.backend.machine();
        machine.arch = std::env::consts::ARCH;
        machine
    }

    /// Reads every process the caller may inspect. Processes that exit mid-read are skipped.
    pub fn processes(&mut self) -> Vec<Process> {
        self.backend.processes()
    }

    /// Reads one process, or `None` when it does not exist or cannot be inspected.
    pub fn process(&mut self, pid: u32) -> Option<Process> {
        self.backend.process(pid)
    }
}

/// Cumulative CPU time counters in one unit (ticks); percentages come from two of them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg(any(target_os = "macos", target_os = "linux", windows))]
pub(crate) struct CpuTicks {
    pub user: u64,
    pub system: u64,
    pub idle: u64,
}

#[cfg(any(target_os = "macos", target_os = "linux", windows))]
impl CpuTicks {
    /// `(busy, user, system)` percentages between `prev` and `self`, `None` without elapsed ticks.
    pub(crate) fn percent_since(&self, prev: &Self) -> Option<(f64, f64, f64)> {
        let user = self.user.saturating_sub(prev.user) as f64;
        let system = self.system.saturating_sub(prev.system) as f64;
        let idle = self.idle.saturating_sub(prev.idle) as f64;
        let total = user + system + idle;
        (total > 0.0).then_some((
            (user + system) / total * 100.0,
            user / total * 100.0,
            system / total * 100.0,
        ))
    }
}

/// A cumulative counter and when it was read, for turning totals into rates.
#[derive(Debug, Clone, Copy)]
#[cfg(any(target_os = "macos", target_os = "linux", windows))]
pub(crate) struct Counter {
    value: u64,
    at: Instant,
}

#[cfg(any(target_os = "macos", target_os = "linux", windows))]
impl Counter {
    pub(crate) fn new(value: u64) -> Self {
        Self {
            value,
            at: Instant::now(),
        }
    }

    /// Units per second since `prev`, `None` when the counter went backwards or no time passed.
    pub(crate) fn rate_since(&self, prev: &Self) -> Option<f64> {
        let dt = self.at.duration_since(prev.at);
        (dt >= Duration::from_millis(1) && self.value >= prev.value)
            .then(|| (self.value - prev.value) as f64 / dt.as_secs_f64())
    }
}

#[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
mod thread_clock_tests {
    use super::thread_cpu_time;
    use std::time::Duration;

    #[test]
    fn the_clock_of_a_thread_stands_still_while_it_waits() {
        let read = || thread_cpu_time().unwrap_or_default();
        let start = read();
        std::thread::sleep(Duration::from_millis(200));
        let waited = read();
        assert!(waited - start < Duration::from_millis(100));
        // It goes on with work, and only with that of this thread.
        while read() - waited < Duration::from_millis(5) {
            std::hint::black_box(read());
        }
    }
}
