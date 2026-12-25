//! Process table: every process with its parent, group, command line, working directory
//! and the value of one environment *marker* variable, plus listening TCP ports per process.
//!
//! Nothing here needs elevated rights; what the OS hides is reported, never guessed:
//! an unreadable field is `None` (or [`Marker::Unreadable`]) and [`capabilities`] states
//! per platform what can and cannot be seen.
//!
//! | | pid/ppid | pgid | start time | argv | cwd | env marker | listening ports |
//! |---|---|---|---|---|---|---|---|
//! | macOS (`proc_listpids`, `proc_pidinfo`, `KERN_PROCARGS2`) | all | all | all | own user | own user | own user | own user |
//! | Linux (`/proc`) | all | all | all | all (unless `hidepid`) | own user | own user | own user |
//! | Windows (toolhelp, `GetProcessTimes`, process parameters, iphlpapi) | all | none | own user | own user | own user | own user | all |
//!
//! [`ProcessInfo::start_time_ms`] together with the pid identifies one process for good: a
//! recycled pid has a different start time.
//!
//! A marker is how a host finds processes it started earlier: set a variable such as
//! `MYAPP_TAG=abc` in the child's environment, then [`find_by_marker`] after a restart.

use std::io;
use std::net::IpAddr;
use std::path::PathBuf;

/// What a platform can see of a process field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Support {
    /// Visible for every process.
    Full,
    /// Visible only for processes of the current user.
    SameUser,
    /// Not available on this platform.
    Unavailable,
}

/// What this platform's table can report. See [`capabilities`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Capabilities {
    /// Process id and parent id.
    pub pid: Support,
    /// Process group id.
    pub pgid: Support,
    /// Start time.
    pub start_time: Support,
    /// Command line.
    pub argv: Support,
    /// Working directory.
    pub cwd: Support,
    /// Environment marker values.
    pub env: Support,
    /// Listening TCP ports per process.
    pub ports: Support,
    /// Plain-language limits of this platform.
    pub notes: &'static [&'static str],
}

/// The value of the marker variable in a process.
#[derive(Clone, PartialEq, Eq)]
pub enum Marker {
    /// The environment was read and the variable is not set (or no marker was asked for).
    Unset,
    /// The variable's value.
    Value(String),
    /// The environment could not be read (other user, protected or unsupported).
    Unreadable,
}

/// The value may be a secret, so only its length is printed.
impl std::fmt::Debug for Marker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unset => f.write_str("Unset"),
            Self::Value(v) => write!(f, "Value({} bytes)", v.len()),
            Self::Unreadable => f.write_str("Unreadable"),
        }
    }
}

/// One process.
#[derive(Clone, PartialEq, Eq)]
pub struct ProcessInfo {
    /// Process id.
    pub pid: u32,
    /// Parent process id.
    pub ppid: u32,
    /// Process group id, where the platform has groups and it is readable.
    pub pgid: Option<u32>,
    /// When the process started, in milliseconds since the Unix epoch, when readable. The
    /// value never changes for a running process, so `(pid, start_time_ms)` survives pid
    /// reuse. Linux derives it from the boot time with clock-tick resolution; compare values
    /// for equality, not against a wall clock to the millisecond.
    pub start_time_ms: Option<u64>,
    /// Executable name (not a path; may be truncated by the OS).
    pub name: String,
    /// Full command line, when readable.
    pub argv: Option<Vec<String>>,
    /// Working directory, when readable.
    pub cwd: Option<PathBuf>,
    /// Value of the requested marker variable.
    pub marker: Marker,
}

/// Command lines often carry tokens, so only the number of arguments is printed.
impl std::fmt::Debug for ProcessInfo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProcessInfo")
            .field("pid", &self.pid)
            .field("ppid", &self.ppid)
            .field("pgid", &self.pgid)
            .field("start_time_ms", &self.start_time_ms)
            .field("name", &self.name)
            .field("argv_len", &self.argv.as_ref().map(Vec::len))
            .field("cwd", &self.cwd)
            .field("marker", &self.marker)
            .finish()
    }
}

/// A TCP socket in the listening state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListeningPort {
    /// Owning process.
    pub pid: u32,
    /// Local port.
    pub port: u16,
    /// Local address (`0.0.0.0` / `::` when bound to every interface).
    pub address: IpAddr,
}

/// What the current platform can and cannot see.
#[must_use]
pub fn capabilities() -> Capabilities {
    sys::capabilities()
}

/// Lists every process. When `marker` names an environment variable, each readable process
/// reports its value in [`ProcessInfo::marker`]; with `None` no environment is read.
///
/// # Errors
/// Only when the process list itself cannot be read.
pub fn list(marker: Option<&str>) -> io::Result<Vec<ProcessInfo>> {
    sys::list(marker)
}

/// Processes whose environment sets `name` to exactly `value`.
///
/// # Errors
/// Only when the process list itself cannot be read.
pub fn find_by_marker(name: &str, value: &str) -> io::Result<Vec<ProcessInfo>> {
    Ok(list(Some(name))?
        .into_iter()
        .filter(|p| matches!(&p.marker, Marker::Value(v) if v == value))
        .collect())
}

/// Every listening TCP socket the platform lets this user see.
///
/// # Errors
/// Only when the socket tables cannot be read at all.
pub fn listening_ports() -> io::Result<Vec<ListeningPort>> {
    sys::listening_ports()
}

/// Ports `pid` is listening on, sorted and de-duplicated; empty when none or not visible.
///
/// # Errors
/// Only when the socket tables cannot be read at all.
pub fn listening_ports_of(pid: u32) -> io::Result<Vec<u16>> {
    let mut ports: Vec<u16> = sys::listening_ports_of(pid)?;
    ports.sort_unstable();
    ports.dedup();
    Ok(ports)
}

/// What the system says about where one process comes from.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Origin {
    /// Grows with every process that starts, so a smaller number is an older process. Two
    /// processes may share one where the system counts in clock ticks.
    order: u64,
    /// The `order` of the process that really started this one, where the system keeps it after
    /// that process has ended. `order` is then unique.
    parent: Option<u64>,
    /// How many programs the system had started when the parent started this one, as far as it
    /// tells. The count starts again from the beginning after 2^32 programs.
    asked_at: Option<u32>,
    /// The leader of its session, itself included.
    session: Option<u32>,
    /// The control group it runs in (Linux), or its logon session (Windows).
    group: Option<String>,
    /// Nothing of it runs any more: only its exit code waits to be read.
    ended: bool,
}

/// Where every process comes from, read once. See [`origins`].
#[derive(Debug, Clone, Default)]
pub struct Origins {
    rows: std::collections::HashMap<u32, Origin>,
}

/// Reads where every process comes from. A process that hides its environment
/// ([`Marker::Unreadable`]) cannot be told by its marker; [`Origins::unrelated`] still rules out
/// the ones that cannot have been started by a given process.
///
/// # Errors
/// When the process list cannot be read: then nothing can be ruled out.
pub fn origins() -> io::Result<Origins> {
    Ok(Origins {
        rows: sys::origins()?,
    })
}

impl Origins {
    /// Whether `pid` certainly was not started by `ancestor` or by anything that `ancestor`
    /// started, even if it has left its parent, its group and its session since. `false` means
    /// only that there is no proof.
    ///
    /// The proof is one of these: it has ended; it is older than `ancestor`; its real parent is
    /// (macOS keeps that after the parent has gone); it is in another session, whose leader is
    /// unrelated; it runs in another control group (Linux: a program has to ask the system to leave the group
    /// of its parent, as container and service managers do for what they start).
    #[must_use]
    pub fn unrelated(&self, pid: u32, ancestor: u32) -> bool {
        let Some(root) = self.rows.get(&ancestor) else {
            return false;
        };
        if pid != ancestor && !self.rows.contains_key(&pid) {
            return sys::has_ended(pid);
        }
        let mut at = pid;
        // Every step goes to a process that started earlier, or to the leader of a session.
        for _ in 0..=self.rows.len() {
            let Some(row) = self.rows.get(&at) else {
                return false;
            };
            if at == ancestor {
                return false;
            }
            if (row.ended && at == pid) || row.order < root.order {
                return true;
            }
            if matches!((&row.group, &root.group), (Some(a), Some(b)) if a != b) {
                return true;
            }
            // Whatever `ancestor` started has a parent that is younger than its own.
            if matches!((root.asked_at, row.asked_at), (Some(a), Some(b))
                if a.wrapping_sub(b) < 1 << 31)
            {
                return true;
            }
            if let Some(parent) = row.parent {
                if parent < root.order {
                    return true;
                }
                let found = self.rows.iter().find(|(_, r)| r.order == parent);
                if let Some((&next, _)) = found {
                    at = next;
                    continue;
                }
            }
            // A session is only ever inherited. In any other than that of `ancestor`, a helper
            // of it would have a leader that is one too.
            match row.session {
                Some(leader)
                    if leader != at
                        && root.session.is_some_and(|own| own != leader)
                        && self.rows.contains_key(&leader) =>
                {
                    at = leader;
                }
                _ => return false,
            }
        }
        false
    }
}

/// Finds `name=value` in a NUL-separated `KEY=VALUE` block.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn marker_in_env<'a>(entries: impl Iterator<Item = &'a [u8]>, name: &str) -> Marker {
    for entry in entries {
        if let Some(rest) = entry.strip_prefix(name.as_bytes()) {
            if let Some(value) = rest.strip_prefix(b"=") {
                return Marker::Value(String::from_utf8_lossy(value).into_owned());
            }
        }
    }
    Marker::Unset
}

#[cfg(target_os = "linux")]
use linux as sys;
#[cfg(target_os = "macos")]
use macos as sys;
#[cfg(windows)]
use windows_impl as sys;

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
mod sys {
    use super::*;
    pub fn capabilities() -> Capabilities {
        Capabilities {
            pid: Support::Unavailable,
            pgid: Support::Unavailable,
            start_time: Support::Unavailable,
            argv: Support::Unavailable,
            cwd: Support::Unavailable,
            env: Support::Unavailable,
            ports: Support::Unavailable,
            notes: &["this platform has no process table backend"],
        }
    }
    pub fn list(_: Option<&str>) -> io::Result<Vec<ProcessInfo>> {
        Err(io::ErrorKind::Unsupported.into())
    }
    pub fn listening_ports() -> io::Result<Vec<ListeningPort>> {
        Err(io::ErrorKind::Unsupported.into())
    }
    pub fn listening_ports_of(_: u32) -> io::Result<Vec<u16>> {
        Err(io::ErrorKind::Unsupported.into())
    }
    pub fn origins() -> io::Result<std::collections::HashMap<u32, Origin>> {
        Err(io::ErrorKind::Unsupported.into())
    }
    pub fn has_ended(_: u32) -> bool {
        false
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use std::collections::{HashMap, HashSet};
    use std::fs;
    use std::net::{Ipv4Addr, Ipv6Addr};
    use std::path::Path;

    pub fn capabilities() -> Capabilities {
        Capabilities {
            pid: Support::Full,
            pgid: Support::Full,
            start_time: Support::Full,
            argv: Support::Full,
            cwd: Support::SameUser,
            env: Support::SameUser,
            ports: Support::SameUser,
            notes: &[
                "/proc/<pid>/environ, cwd and fd are readable only for your own processes",
                "a /proc mounted with hidepid hides other users' processes and command lines",
                "listening ports are those of this network namespace",
            ],
        }
    }

    fn pids() -> io::Result<Vec<u32>> {
        Ok(fs::read_dir("/proc")?
            .filter_map(|e| e.ok()?.file_name().to_str()?.parse().ok())
            .collect())
    }

    unsafe extern "C" {
        fn sysconf(name: i32) -> i64;
    }
    const SC_CLK_TCK: i32 = 2;

    /// Boot time (Unix seconds) and clock ticks per second, the two numbers a `/proc` start
    /// time (ticks since boot) needs to become a wall-clock instant.
    fn clock() -> Option<(u64, u64)> {
        let stat = fs::read_to_string("/proc/stat").ok()?;
        let boot = stat
            .lines()
            .find_map(|l| l.strip_prefix("btime ")?.trim().parse().ok())?;
        // SAFETY: `sysconf` takes an integer name and has no memory arguments.
        let hz = u64::try_from(unsafe { sysconf(SC_CLK_TCK) }).ok()?;
        (hz > 0).then_some((boot, hz))
    }

    /// Parses `/proc/<pid>/stat` into (name, ppid, pgid, start time in clock ticks).
    fn stat(pid: u32) -> Option<(String, u32, u32, u64)> {
        let text = fs::read(format!("/proc/{pid}/stat")).ok()?;
        let text = String::from_utf8_lossy(&text);
        let open = text.find('(')?;
        let close = text.rfind(')')?;
        let name = text[open + 1..close].to_string();
        let mut rest = text[close + 1..].split_whitespace();
        rest.next()?; // state
        let ppid = rest.next()?.parse().ok()?;
        let pgid = rest.next()?.parse().ok()?;
        // Fields 6..=21 (session .. itrealvalue) precede field 22, `starttime`.
        let ticks = rest.nth(16)?.parse().ok()?;
        Some((name, ppid, pgid, ticks))
    }

    pub fn list(marker: Option<&str>) -> io::Result<Vec<ProcessInfo>> {
        let mut out = Vec::new();
        let clock = clock();
        for pid in pids()? {
            let Some((name, ppid, pgid, ticks)) = stat(pid) else {
                continue; // exited while listing
            };
            let start_time_ms = clock.map(|(boot, hz)| boot * 1000 + ticks * 1000 / hz);
            let argv = fs::read(format!("/proc/{pid}/cmdline"))
                .ok()
                .and_then(|raw| {
                    // Kernel threads and zombies have an empty command line.
                    (!raw.is_empty()).then(|| {
                        raw.split(|&b| b == 0)
                            .filter(|s| !s.is_empty())
                            .map(|s| String::from_utf8_lossy(s).into_owned())
                            .collect()
                    })
                });
            let cwd = fs::read_link(format!("/proc/{pid}/cwd")).ok();
            let marker = match marker {
                None => Marker::Unset,
                Some(name) => match fs::read(format!("/proc/{pid}/environ")) {
                    Ok(raw) => marker_in_env(raw.split(|&b| b == 0), name),
                    Err(_) => Marker::Unreadable,
                },
            };
            out.push(ProcessInfo {
                pid,
                ppid,
                pgid: Some(pgid),
                start_time_ms,
                name,
                argv,
                cwd,
                marker,
            });
        }
        Ok(out)
    }

    pub fn origins() -> io::Result<HashMap<u32, Origin>> {
        Ok(pids()?
            .into_iter()
            .filter_map(|pid| {
                let text = fs::read(format!("/proc/{pid}/stat")).ok()?;
                let mut row = origin(&String::from_utf8_lossy(&text))?;
                row.group = fs::read_to_string(format!("/proc/{pid}/cgroup")).ok();
                Some((pid, row))
            })
            .collect())
    }

    pub fn has_ended(pid: u32) -> bool {
        matches!(fs::metadata(format!("/proc/{pid}")), Err(e) if e.kind() == io::ErrorKind::NotFound)
    }

    /// Reads state, session, number of threads and start time of `/proc/<pid>/stat`.
    pub(super) fn origin(stat: &str) -> Option<Origin> {
        let mut rest = stat[stat.rfind(')')? + 1..].split_whitespace();
        let state = rest.next()?;
        let session = rest.nth(2)?.parse().ok()?;
        let threads: u32 = rest.nth(13)?.parse().ok()?;
        let order = rest.nth(1)?.parse().ok()?;
        Some(Origin {
            order,
            parent: None,
            asked_at: None,
            session: (session != 0).then_some(session),
            group: None,
            // The first thread of a program can end while others go on.
            ended: matches!(state, "Z" | "X" | "x") && threads <= 1,
        })
    }

    fn hex_u32_le(s: &str) -> Option<[u8; 4]> {
        Some(u32::from_str_radix(s, 16).ok()?.to_le_bytes())
    }

    /// Listening rows of one `/proc/net/tcp*` file: (address, port, inode).
    fn listeners(path: &str, v6: bool) -> Vec<(IpAddr, u16, u64)> {
        let Ok(text) = fs::read_to_string(path) else {
            return Vec::new();
        };
        text.lines()
            .skip(1)
            .filter_map(|line| {
                let f: Vec<&str> = line.split_whitespace().collect();
                if f.get(3) != Some(&"0A") {
                    return None;
                }
                let (addr, port) = f.get(1)?.split_once(':')?;
                let port = u16::from_str_radix(port, 16).ok()?;
                let ip = if v6 {
                    let mut bytes = [0u8; 16];
                    for i in 0..4 {
                        bytes[i * 4..i * 4 + 4]
                            .copy_from_slice(&hex_u32_le(addr.get(i * 8..i * 8 + 8)?)?);
                    }
                    IpAddr::V6(Ipv6Addr::from(bytes))
                } else {
                    IpAddr::V4(Ipv4Addr::from(hex_u32_le(addr)?))
                };
                Some((ip, port, f.get(9)?.parse().ok()?))
            })
            .collect()
    }

    fn all_listeners() -> Vec<(IpAddr, u16, u64)> {
        let mut rows = listeners("/proc/net/tcp", false);
        rows.extend(listeners("/proc/net/tcp6", true));
        rows
    }

    /// Socket inodes held by `pid` (empty when its fds are not readable).
    fn socket_inodes(pid: u32) -> HashSet<u64> {
        let Ok(dir) = fs::read_dir(Path::new("/proc").join(pid.to_string()).join("fd")) else {
            return HashSet::new();
        };
        dir.filter_map(|e| {
            let target = fs::read_link(e.ok()?.path()).ok()?;
            let target = target.to_str()?;
            target
                .strip_prefix("socket:[")?
                .strip_suffix(']')?
                .parse()
                .ok()
        })
        .collect()
    }

    pub fn listening_ports() -> io::Result<Vec<ListeningPort>> {
        let rows = all_listeners();
        let mut owner: HashMap<u64, u32> = HashMap::new();
        for pid in pids()? {
            for inode in socket_inodes(pid) {
                owner.entry(inode).or_insert(pid);
            }
        }
        Ok(rows
            .into_iter()
            .filter_map(|(address, port, inode)| {
                Some(ListeningPort {
                    pid: *owner.get(&inode)?,
                    port,
                    address,
                })
            })
            .collect())
    }

    pub fn listening_ports_of(pid: u32) -> io::Result<Vec<u16>> {
        let inodes = socket_inodes(pid);
        Ok(all_listeners()
            .into_iter()
            .filter(|(_, _, inode)| inodes.contains(inode))
            .map(|(_, port, _)| port)
            .collect())
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use super::*;
    use std::ffi::{c_int, c_void};
    use std::net::{Ipv4Addr, Ipv6Addr};

    unsafe extern "C" {
        fn proc_listpids(kind: u32, info: u32, buffer: *mut c_void, size: c_int) -> c_int;
        fn proc_pidinfo(
            pid: c_int,
            flavor: c_int,
            arg: u64,
            buffer: *mut c_void,
            size: c_int,
        ) -> c_int;
        fn proc_pidfdinfo(
            pid: c_int,
            fd: c_int,
            flavor: c_int,
            buffer: *mut c_void,
            size: c_int,
        ) -> c_int;
        fn sysctl(
            name: *mut c_int,
            len: u32,
            old: *mut c_void,
            old_len: *mut usize,
            new: *const c_void,
            new_len: usize,
        ) -> c_int;
        fn getsid(pid: c_int) -> c_int;
    }

    const PROC_ALL_PIDS: u32 = 1;
    const PROC_PIDLISTFDS: c_int = 1;
    const PROC_PIDTBSDINFO: c_int = 3;
    const PROC_PIDVNODEPATHINFO: c_int = 9;
    const PROC_PIDUNIQIDENTIFIERINFO: c_int = 17;
    /// `struct proc_uniqidentifierinfo`: a uuid, then the number of the process, the number of
    /// its parent, its own version (a new one each time it runs another program) and the version
    /// its first parent had. A process that has lost its parent gets the number of the first
    /// process, `launchd`, when it runs another program; the version stays.
    const UNIQIDENTIFIER_SIZE: usize = 56;
    const ESRCH: i32 = 3;
    const PROC_PIDFDSOCKETINFO: c_int = 3;
    const PROX_FDTYPE_SOCKET: u32 = 2;
    const BSDINFO_SIZE: usize = 136;
    const VNODEPATH_SIZE: usize = 2352;
    const CDIR_PATH_OFFSET: usize = 152;
    const PATH_MAX: usize = 1024;
    /// `struct proc_fileinfo` precedes `struct socket_info` in `socket_fdinfo`.
    const SOCKET_INFO: usize = 24;
    const SOCKET_FDINFO_BUF: usize = 1024;
    const SOCKINFO_TCP: i32 = 2;
    const TCPS_LISTEN: i32 = 1;

    pub fn capabilities() -> Capabilities {
        Capabilities {
            pid: Support::Full,
            pgid: Support::Full,
            start_time: Support::Full,
            argv: Support::SameUser,
            cwd: Support::SameUser,
            env: Support::SameUser,
            ports: Support::SameUser,
            notes: &[
                "KERN_PROCARGS2, the working directory and the fd table are readable only for your own processes",
                "system processes owned by root report no command line, directory or environment",
                "SIP-protected Apple binaries (such as /bin/sh) hide their environment: their marker is Unreadable",
            ],
        }
    }

    fn u32_at(b: &[u8], at: usize) -> u32 {
        b.get(at..at + 4)
            .and_then(|s| s.try_into().ok())
            .map_or(0, u32::from_ne_bytes)
    }
    fn i32_at(b: &[u8], at: usize) -> i32 {
        u32_at(b, at) as i32
    }

    fn pids() -> io::Result<Vec<i32>> {
        // SAFETY: a null buffer asks for the byte count only.
        let bytes = unsafe { proc_listpids(PROC_ALL_PIDS, 0, std::ptr::null_mut(), 0) };
        if bytes <= 0 {
            return Err(io::Error::last_os_error());
        }
        // Processes may appear between the calls: leave headroom.
        let mut pids = vec![0i32; bytes as usize / 4 + 64];
        // SAFETY: the buffer is writable for the given byte length.
        let got = unsafe {
            proc_listpids(
                PROC_ALL_PIDS,
                0,
                pids.as_mut_ptr().cast(),
                (pids.len() * 4) as c_int,
            )
        };
        if got <= 0 {
            return Err(io::Error::last_os_error());
        }
        pids.truncate(got as usize / 4);
        pids.retain(|&p| p > 0);
        Ok(pids)
    }

    /// (name, ppid, pgid, start time in Unix milliseconds).
    fn bsd_info(pid: i32) -> Option<(String, u32, u32, u64)> {
        let mut buf = [0u8; BSDINFO_SIZE];
        // SAFETY: buf is writable for BSDINFO_SIZE bytes.
        let n = unsafe {
            proc_pidinfo(
                pid,
                PROC_PIDTBSDINFO,
                0,
                buf.as_mut_ptr().cast(),
                BSDINFO_SIZE as c_int,
            )
        };
        if n < BSDINFO_SIZE as c_int {
            return None;
        }
        // pbi_comm at 48 (16 bytes) and pbi_name at 64 (32 bytes: the longer name).
        let text = |range: std::ops::Range<usize>| {
            let raw = &buf[range];
            let end = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
            String::from_utf8_lossy(&raw[..end]).into_owned()
        };
        let name = Some(text(64..96))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| text(48..64));
        // pbi_start_tvsec and pbi_start_tvusec are the two u64 at 120 and 128.
        let u64_at = |at: usize| {
            buf.get(at..at + 8)
                .and_then(|s| s.try_into().ok())
                .map_or(0, u64::from_ne_bytes)
        };
        let start = u64_at(120) * 1000 + u64_at(128) / 1000;
        Some((name, u32_at(&buf, 16), u32_at(&buf, 100), start))
    }

    /// What the system numbers in a process.
    struct Numbers {
        own: u64,
        parent: u64,
        version: u32,
        first_parent_version: u32,
    }

    fn numbers(pid: i32) -> io::Result<Numbers> {
        let mut buf = [0u8; UNIQIDENTIFIER_SIZE];
        // SAFETY: buf is writable for UNIQIDENTIFIER_SIZE bytes.
        let n = unsafe {
            proc_pidinfo(
                pid,
                PROC_PIDUNIQIDENTIFIERINFO,
                0,
                buf.as_mut_ptr().cast(),
                UNIQIDENTIFIER_SIZE as c_int,
            )
        };
        if n < UNIQIDENTIFIER_SIZE as c_int {
            return Err(io::Error::last_os_error());
        }
        let at = |at: usize| buf[at..at + 8].try_into().map_or(0, u64::from_ne_bytes);
        Ok(Numbers {
            own: at(16),
            parent: at(24),
            version: u32_at(&buf, 32),
            first_parent_version: u32_at(&buf, 36),
        })
    }

    pub fn origins() -> io::Result<std::collections::HashMap<u32, Origin>> {
        let first = numbers(1)?;
        Ok(pids()?
            .into_iter()
            .filter_map(|pid| {
                let n = numbers(pid).ok()?;
                // SAFETY: `getsid` takes a number and touches no memory of ours.
                let session = unsafe { getsid(pid) };
                let adopted = n.parent == first.own && n.first_parent_version != first.version;
                Some((
                    pid as u32,
                    Origin {
                        order: n.own,
                        parent: (!adopted).then_some(n.parent),
                        asked_at: (n.first_parent_version != 0).then_some(n.first_parent_version),
                        session: u32::try_from(session).ok().filter(|s| *s != 0),
                        group: None,
                        ended: false,
                    },
                ))
            })
            .collect())
    }

    pub fn has_ended(pid: u32) -> bool {
        i32::try_from(pid)
            .is_ok_and(|pid| matches!(numbers(pid), Err(e) if e.raw_os_error() == Some(ESRCH)))
    }

    fn cwd(pid: i32) -> Option<PathBuf> {
        let mut buf = vec![0u8; VNODEPATH_SIZE];
        // SAFETY: buf is writable for VNODEPATH_SIZE bytes.
        let n = unsafe {
            proc_pidinfo(
                pid,
                PROC_PIDVNODEPATHINFO,
                0,
                buf.as_mut_ptr().cast(),
                VNODEPATH_SIZE as c_int,
            )
        };
        if n < VNODEPATH_SIZE as c_int {
            return None;
        }
        let raw = &buf[CDIR_PATH_OFFSET..CDIR_PATH_OFFSET + PATH_MAX];
        let end = raw.iter().position(|&b| b == 0)?;
        (end > 0).then(|| {
            use std::os::unix::ffi::OsStrExt;
            PathBuf::from(std::ffi::OsStr::from_bytes(&raw[..end]))
        })
    }

    fn arg_max() -> usize {
        let mut mib = [1, 8]; // CTL_KERN, KERN_ARGMAX
        let mut value = 0 as c_int;
        let mut len = std::mem::size_of::<c_int>();
        // SAFETY: value is a writable c_int and len matches it.
        let rc = unsafe {
            sysctl(
                mib.as_mut_ptr(),
                2,
                (&raw mut value).cast(),
                &mut len,
                std::ptr::null(),
                0,
            )
        };
        if rc == 0 && value > 4096 {
            value as usize
        } else {
            1 << 20
        }
    }

    /// Reads `KERN_PROCARGS2`: (argv, environment entries), or `None` when unreadable.
    fn args_and_env(pid: i32, buf: &mut Vec<u8>) -> Option<(Vec<String>, Vec<Vec<u8>>)> {
        let mut mib = [1, 49, pid]; // CTL_KERN, KERN_PROCARGS2
        let mut len = buf.len();
        // SAFETY: buf is writable for `len` bytes.
        let rc = unsafe {
            sysctl(
                mib.as_mut_ptr(),
                3,
                buf.as_mut_ptr().cast(),
                &mut len,
                std::ptr::null(),
                0,
            )
        };
        if rc != 0 || len < 4 {
            return None;
        }
        let data = &buf[..len];
        let argc = u32_at(data, 0) as usize;
        let mut at = 4;
        // Skip the executable path, then the NUL padding before argv[0].
        while at < data.len() && data[at] != 0 {
            at += 1;
        }
        while at < data.len() && data[at] == 0 {
            at += 1;
        }
        let mut strings = data[at..].split(|&b| b == 0);
        let mut argv = Vec::with_capacity(argc);
        for _ in 0..argc {
            argv.push(String::from_utf8_lossy(strings.next()?).into_owned());
        }
        let env = strings
            .take_while(|s| !s.is_empty())
            .map(<[u8]>::to_vec)
            .collect();
        Some((argv, env))
    }

    pub fn list(marker: Option<&str>) -> io::Result<Vec<ProcessInfo>> {
        let mut scratch = vec![0u8; arg_max()];
        let mut out = Vec::new();
        for pid in pids()? {
            let Some((name, ppid, pgid, start)) = bsd_info(pid) else {
                continue;
            };
            let (argv, env) = match args_and_env(pid, &mut scratch) {
                // The kernel hands SIP-protected binaries (such as /bin/sh) their command
                // line but an empty environment, which must not read as "marker unset".
                Some((a, e)) => (Some(a), Some(e).filter(|e| !e.is_empty())),
                None => (None, None),
            };
            let marker = match (marker, env) {
                (None, _) => Marker::Unset,
                (Some(_), None) => Marker::Unreadable,
                (Some(name), Some(env)) => marker_in_env(env.iter().map(Vec::as_slice), name),
            };
            out.push(ProcessInfo {
                pid: pid as u32,
                ppid,
                pgid: Some(pgid),
                start_time_ms: Some(start),
                name,
                argv,
                cwd: cwd(pid),
                marker,
            });
        }
        Ok(out)
    }

    /// Listening TCP sockets of one process.
    fn sockets_of(pid: i32) -> Vec<(IpAddr, u16)> {
        // SAFETY: a null buffer asks for the byte count only.
        let bytes = unsafe { proc_pidinfo(pid, PROC_PIDLISTFDS, 0, std::ptr::null_mut(), 0) };
        if bytes <= 0 {
            return Vec::new();
        }
        let mut fds = vec![0u8; bytes as usize + 8 * 16];
        // SAFETY: fds is writable for its length.
        let got = unsafe {
            proc_pidinfo(
                pid,
                PROC_PIDLISTFDS,
                0,
                fds.as_mut_ptr().cast(),
                fds.len() as c_int,
            )
        };
        let mut out = Vec::new();
        for entry in fds[..got.max(0) as usize].chunks_exact(8) {
            if u32_at(entry, 4) != PROX_FDTYPE_SOCKET {
                continue;
            }
            let mut buf = [0u8; SOCKET_FDINFO_BUF];
            // SAFETY: buf is writable for its length.
            let n = unsafe {
                proc_pidfdinfo(
                    pid,
                    i32_at(entry, 0),
                    PROC_PIDFDSOCKETINFO,
                    buf.as_mut_ptr().cast(),
                    SOCKET_FDINFO_BUF as c_int,
                )
            };
            let si = &buf[SOCKET_INFO..];
            if n <= 0 || i32_at(si, 232) != SOCKINFO_TCP {
                continue;
            }
            let proto = &si[240..];
            if i32_at(proto, 80) != TCPS_LISTEN {
                continue;
            }
            let port = u16::from_be(u32_at(proto, 4) as u16);
            let local = &proto[48..64];
            let address = if proto[24] & 2 != 0 {
                let mut v6 = [0u8; 16];
                v6.copy_from_slice(local);
                IpAddr::V6(Ipv6Addr::from(v6))
            } else {
                IpAddr::V4(Ipv4Addr::new(local[12], local[13], local[14], local[15]))
            };
            out.push((address, port));
        }
        out
    }

    pub fn listening_ports() -> io::Result<Vec<ListeningPort>> {
        let mut out = Vec::new();
        for pid in pids()? {
            for (address, port) in sockets_of(pid) {
                out.push(ListeningPort {
                    pid: pid as u32,
                    port,
                    address,
                });
            }
        }
        Ok(out)
    }

    pub fn listening_ports_of(pid: u32) -> io::Result<Vec<u16>> {
        let pid = i32::try_from(pid).map_err(|_| io::ErrorKind::InvalidInput)?;
        Ok(sockets_of(pid).into_iter().map(|(_, p)| p).collect())
    }
}

#[cfg(windows)]
mod windows_impl {
    use super::*;
    use std::ffi::c_void;
    use std::net::{Ipv4Addr, Ipv6Addr};

    type Handle = *mut c_void;

    #[repr(C)]
    struct ProcessEntry {
        size: u32,
        usage: u32,
        pid: u32,
        heap: usize,
        module: u32,
        threads: u32,
        ppid: u32,
        priority: i32,
        flags: u32,
        exe: [u16; 260],
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> Handle;
        fn Process32FirstW(snapshot: Handle, entry: *mut ProcessEntry) -> i32;
        fn Process32NextW(snapshot: Handle, entry: *mut ProcessEntry) -> i32;
        fn CloseHandle(handle: Handle) -> i32;
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> Handle;
        fn ReadProcessMemory(
            process: Handle,
            from: usize,
            into: *mut c_void,
            size: usize,
            read: *mut usize,
        ) -> i32;
        fn LocalFree(memory: *mut c_void) -> *mut c_void;
    }
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn CommandLineToArgvW(line: *const u16, count: *mut i32) -> *mut *mut u16;
    }
    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn NtQueryInformationProcess(
            process: Handle,
            class: u32,
            into: *mut c_void,
            size: u32,
            needed: *mut u32,
        ) -> i32;
        fn NtQuerySystemInformation(
            class: u32,
            into: *mut c_void,
            size: u32,
            needed: *mut u32,
        ) -> i32;
    }
    #[link(name = "iphlpapi")]
    unsafe extern "system" {
        fn GetExtendedTcpTable(
            table: *mut c_void,
            size: *mut u32,
            order: i32,
            family: u32,
            class: i32,
            reserved: u32,
        ) -> u32;
    }

    const TH32CS_SNAPPROCESS: u32 = 2;
    const TCP_TABLE_OWNER_PID_LISTENER: i32 = 3;
    const AF_INET: u32 = 2;
    const AF_INET6: u32 = 23;
    const ERROR_INSUFFICIENT_BUFFER: u32 = 122;

    /// `SystemProcessInformation`: everything the system knows about each process, without
    /// asking for a handle.
    pub fn origins() -> io::Result<std::collections::HashMap<u32, Origin>> {
        const SYSTEM_PROCESS_INFORMATION: u32 = 5;
        const STATUS_INFO_LENGTH_MISMATCH: i32 = 0xC000_0004_u32 as i32;
        let mut size = 256 * 1024_u32;
        for _ in 0..8 {
            // Aligned for the 64-bit fields of the records.
            let mut buffer = vec![0u64; size as usize / 8];
            let mut needed = 0;
            // SAFETY: buffer is writable for `size` bytes.
            let status = unsafe {
                NtQuerySystemInformation(
                    SYSTEM_PROCESS_INFORMATION,
                    buffer.as_mut_ptr().cast(),
                    size,
                    &mut needed,
                )
            };
            match status {
                0 => {
                    let bytes: Vec<u8> = buffer.iter().flat_map(|n| n.to_ne_bytes()).collect();
                    return Ok(records(&bytes));
                }
                STATUS_INFO_LENGTH_MISMATCH => {
                    size = (needed.max(size) + 64 * 1024).next_multiple_of(8);
                }
                other => return Err(io::Error::other(format!("status {other:#x}"))),
            }
        }
        Err(io::Error::other("the process list kept growing"))
    }

    /// The records of `SYSTEM_PROCESS_INFORMATION` (64-bit layout).
    fn records(bytes: &[u8]) -> std::collections::HashMap<u32, Origin> {
        let mut found = Vec::new();
        let mut at = 0;
        while let Some(row) = bytes.get(at..).filter(|row| row.len() >= 104) {
            let started = u64_at(row, 32);
            let (pid, parent) = (u64_at(row, 80) as u32, u64_at(row, 88) as u32);
            found.push((pid, parent, started, u32_at(row, 100), u32_at(row, 4)));
            match u32_at(row, 0) {
                0 => break,
                next => at += next as usize,
            }
        }
        let starts: std::collections::HashMap<u32, u64> =
            found.iter().map(|row| (row.0, row.2)).collect();
        found
            .into_iter()
            .map(|(pid, parent, started, session, threads)| {
                let origin = Origin {
                    order: started,
                    // The number of a parent that has gone may belong to a younger process.
                    parent: starts.get(&parent).copied().filter(|p| *p < started),
                    asked_at: None,
                    session: None,
                    group: Some(session.to_string()),
                    ended: threads == 0,
                };
                (pid, origin)
            })
            .collect()
    }

    pub fn has_ended(pid: u32) -> bool {
        origins().is_ok_and(|rows| rows.get(&pid).is_none_or(|row| row.ended))
    }

    /// What a process was started with, as it stands in its own memory.
    struct Parameters {
        argv: Option<Vec<String>>,
        cwd: Option<PathBuf>,
        /// `NAME=value` entries, each ended by a zero.
        environment: Option<Vec<u16>>,
    }

    struct Opened(Handle);
    impl Drop for Opened {
        fn drop(&mut self) {
            // SAFETY: the handle is owned and closed once.
            unsafe { CloseHandle(self.0) };
        }
    }

    impl Opened {
        fn read(&self, from: u64, size: usize) -> Option<Vec<u8>> {
            let from = usize::try_from(from).ok().filter(|from| *from != 0)?;
            let mut bytes = vec![0u8; size];
            let mut read = 0;
            // SAFETY: bytes is writable for `size` bytes; a bad address is an error, not a fault.
            let ok = unsafe {
                ReadProcessMemory(self.0, from, bytes.as_mut_ptr().cast(), size, &mut read)
            };
            (ok != 0 && read == size).then_some(bytes)
        }

        /// The text a `UNICODE_STRING` in `block` points to.
        fn text(&self, block: &[u8], at: usize) -> Option<Vec<u16>> {
            let len = usize::from(u16::from_ne_bytes([*block.get(at)?, *block.get(at + 1)?]));
            if len == 0 {
                return Some(Vec::new());
            }
            Some(wide(&self.read(u64_at(block, at + 8), len)?))
        }
    }

    fn wide(bytes: &[u8]) -> Vec<u16> {
        bytes
            .chunks_exact(2)
            .map(|pair| u16::from_ne_bytes([pair[0], pair[1]]))
            .collect()
    }

    /// Reads the parameters of a process of this user. Its layout is the one of 64-bit Windows,
    /// which has not changed since Vista; a 32-bit program has such a block too.
    fn parameters(pid: u32) -> Option<Parameters> {
        const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
        const PROCESS_VM_READ: u32 = 0x10;
        const PARAMETERS: usize = 0x3F8;
        if cfg!(not(target_pointer_width = "64")) {
            return None;
        }
        let access = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ;
        // SAFETY: plain call; the result is checked and owned.
        let process = unsafe { OpenProcess(access, 0, pid) };
        if process.is_null() {
            return None;
        }
        let process = Opened(process);
        let mut basic = [0u64; 6];
        // SAFETY: basic has the size of PROCESS_BASIC_INFORMATION.
        let status = unsafe {
            NtQueryInformationProcess(
                process.0,
                0,
                basic.as_mut_ptr().cast(),
                std::mem::size_of_val(&basic) as u32,
                std::ptr::null_mut(),
            )
        };
        if status != 0 || basic[1] == 0 {
            return None;
        }
        let block = process.read(u64_at(&process.read(basic[1] + 0x20, 8)?, 0), PARAMETERS)?;
        let environment = usize::try_from(u64_at(&block, 0x3F0))
            .ok()
            .filter(|size| (2..=8 * 1024 * 1024).contains(size))
            .and_then(|size| process.read(u64_at(&block, 0x80), size));
        Some(Parameters {
            argv: process.text(&block, 0x70).and_then(|line| split(&line)),
            cwd: process
                .text(&block, 0x38)
                .and_then(|path| String::from_utf16(&path).ok())
                .filter(|path| !path.is_empty())
                .map(|path| PathBuf::from(folder(&path))),
            environment: environment.map(|bytes| wide(&bytes)),
        })
    }

    /// Windows keeps a folder with a separator at the end, which only a drive needs.
    fn folder(path: &str) -> &str {
        match path.strip_suffix('\\') {
            Some(shorter) if !shorter.is_empty() && !shorter.ends_with(':') => shorter,
            _ => path,
        }
    }

    fn split(line: &[u16]) -> Option<Vec<String>> {
        if line.is_empty() {
            return None;
        }
        let line: Vec<u16> = line.iter().copied().chain([0]).collect();
        let mut count = 0;
        // SAFETY: line ends with a zero.
        let list = unsafe { CommandLineToArgvW(line.as_ptr(), &mut count) };
        if list.is_null() {
            return None;
        }
        let words = (0..usize::try_from(count).unwrap_or_default())
            .map(|i| {
                // SAFETY: list holds `count` pointers to texts that end with a zero.
                unsafe {
                    let word = *list.add(i);
                    let len = (0..).take_while(|n| *word.add(*n) != 0).count();
                    String::from_utf16_lossy(std::slice::from_raw_parts(word, len))
                }
            })
            .collect();
        // SAFETY: the list was allocated for this call and is freed once.
        unsafe { LocalFree(list.cast()) };
        Some(words)
    }

    /// The value of `name` in an environment block. Names ignore case.
    fn value(block: &[u16], name: &str) -> Option<String> {
        block
            .split(|unit| *unit == 0)
            .take_while(|entry| !entry.is_empty())
            .find_map(|entry| {
                let entry = String::from_utf16_lossy(entry);
                let (found, value) = entry.split_once('=')?;
                found.eq_ignore_ascii_case(name).then(|| value.to_owned())
            })
    }

    pub fn capabilities() -> Capabilities {
        Capabilities {
            pid: Support::Full,
            pgid: Support::Unavailable,
            start_time: Support::SameUser,
            argv: Support::SameUser,
            cwd: Support::SameUser,
            env: Support::SameUser,
            ports: Support::Full,
            notes: &[
                "the start time needs a process handle, which protected and other users' processes refuse: it is then None",
                "Windows has no process groups; kill a tree through its job object instead",
                "command line, working directory and environment are read from the process's memory: programs of other users and ones run as administrator refuse",
            ],
        }
    }

    pub fn list(marker: Option<&str>) -> io::Result<Vec<ProcessInfo>> {
        // SAFETY: plain snapshot of the process list.
        let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
        if snap.is_null() || snap as isize == -1 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: all-zero is a valid ProcessEntry before `size` is set.
        let mut entry: ProcessEntry = unsafe { std::mem::zeroed() };
        entry.size = std::mem::size_of::<ProcessEntry>() as u32;
        let mut out = Vec::new();
        // SAFETY: snap is a valid snapshot and entry has its size set.
        let mut more = unsafe { Process32FirstW(snap, &mut entry) } != 0;
        while more {
            let end = entry
                .exe
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(entry.exe.len());
            let started = parameters(entry.pid);
            let (argv, cwd, environment) = match started {
                Some(p) => (p.argv, p.cwd, p.environment),
                None => (None, None, None),
            };
            out.push(ProcessInfo {
                pid: entry.pid,
                ppid: entry.ppid,
                pgid: None,
                start_time_ms: crate::platform::metrics::process_start_time_ms(entry.pid),
                name: String::from_utf16_lossy(&entry.exe[..end]),
                argv,
                cwd,
                marker: match (marker, environment) {
                    (None, _) => Marker::Unset,
                    (Some(_), None) => Marker::Unreadable,
                    (Some(name), Some(block)) => {
                        value(&block, name).map_or(Marker::Unset, Marker::Value)
                    }
                },
            });
            // SAFETY: as above.
            more = unsafe { Process32NextW(snap, &mut entry) } != 0;
        }
        // SAFETY: snap is owned and closed once.
        unsafe { CloseHandle(snap) };
        Ok(out)
    }

    fn table(family: u32) -> io::Result<Vec<u8>> {
        let mut size = 0u32;
        for _ in 0..4 {
            let mut buf = vec![0u8; size as usize];
            // SAFETY: buf is writable for `size` bytes (null when zero asks for the size).
            let rc = unsafe {
                GetExtendedTcpTable(
                    if size == 0 {
                        std::ptr::null_mut()
                    } else {
                        buf.as_mut_ptr().cast()
                    },
                    &mut size,
                    0,
                    family,
                    TCP_TABLE_OWNER_PID_LISTENER,
                    0,
                )
            };
            match rc {
                0 => return Ok(buf),
                ERROR_INSUFFICIENT_BUFFER => size += 4096, // the table grew meanwhile
                other => return Err(io::Error::from_raw_os_error(other as i32)),
            }
        }
        Err(io::Error::other("TCP table kept changing size"))
    }

    fn u32_at(b: &[u8], at: usize) -> u32 {
        b.get(at..at + 4)
            .and_then(|s| s.try_into().ok())
            .map_or(0, u32::from_ne_bytes)
    }

    fn u64_at(b: &[u8], at: usize) -> u64 {
        b.get(at..at + 8)
            .and_then(|s| s.try_into().ok())
            .map_or(0, u64::from_ne_bytes)
    }

    pub fn listening_ports() -> io::Result<Vec<ListeningPort>> {
        let mut out = Vec::new();
        let v4 = table(AF_INET)?;
        // MIB_TCPROW_OWNER_PID: state, local addr, local port, remote addr, remote port, pid.
        for row in v4
            .get(4..)
            .unwrap_or(&[])
            .chunks_exact(24)
            .take(u32_at(&v4, 0) as usize)
        {
            out.push(ListeningPort {
                pid: u32_at(row, 20),
                port: u16::from_be(u32_at(row, 8) as u16),
                address: IpAddr::V4(Ipv4Addr::from(u32_at(row, 4).to_ne_bytes())),
            });
        }
        // IPv6 may be disabled; that is not an error for the table as a whole.
        if let Ok(v6) = table(AF_INET6) {
            // MIB_TCP6ROW_OWNER_PID: addr[16], scope, port, remote addr[16], scope, port, state, pid.
            for row in v6
                .get(4..)
                .unwrap_or(&[])
                .chunks_exact(56)
                .take(u32_at(&v6, 0) as usize)
            {
                let mut addr = [0u8; 16];
                addr.copy_from_slice(&row[..16]);
                out.push(ListeningPort {
                    pid: u32_at(row, 52),
                    port: u16::from_be(u32_at(row, 20) as u16),
                    address: IpAddr::V6(Ipv6Addr::from(addr)),
                });
            }
        }
        Ok(out)
    }

    pub fn listening_ports_of(pid: u32) -> io::Result<Vec<u16>> {
        Ok(listening_ports()?
            .into_iter()
            .filter(|l| l.pid == pid)
            .map(|l| l.port)
            .collect())
    }
}

#[cfg(test)]
mod debug_tests {
    use super::*;

    #[test]
    fn debug_output_leaves_out_arguments_and_marker_values() {
        let info = ProcessInfo {
            pid: 2,
            ppid: 1,
            pgid: None,
            start_time_ms: None,
            name: "tool".into(),
            argv: Some(vec!["--token=s3cret".into()]),
            cwd: None,
            marker: Marker::Value("s3cret".into()),
        };
        let text = format!("{info:?}");
        assert!(text.contains("tool") && !text.contains("s3cret"), "{text}");
    }
}

#[cfg(test)]
mod origin_tests {
    use super::*;

    fn row(order: u64, parent: Option<u64>, session: u32, group: Option<&str>) -> Origin {
        Origin {
            order,
            parent,
            asked_at: None,
            session: Some(session),
            group: group.map(str::to_owned),
            ended: false,
        }
    }

    fn table(rows: &[(u32, Origin)]) -> Origins {
        Origins {
            rows: rows.iter().cloned().collect(),
        }
    }

    #[test]
    fn a_kept_parent_tells_a_stranger_from_a_worker_that_left() {
        let of = |order, parent, session| row(order, Some(parent), session, None);
        let t = table(&[
            (1, of(1, 0, 1)),
            (50, of(20, 1, 50)),
            (10, of(30, 20, 10)),
            // Started by 10 through a shell (31) that has gone, in a session of its own.
            (11, of(32, 31, 11)),
            (12, of(33, 32, 12)),
            // Started by the system, by an older program, and through a living stranger.
            (13, of(34, 1, 13)),
            (14, of(35, 20, 14)),
            (15, of(36, 35, 14)),
            // Its parent has gone, but it still is in the session of a stranger.
            (16, of(38, 37, 14)),
            // The same without any trace of where it comes from.
            (17, of(40, 39, 17)),
        ]);
        // A program in the middle of a session: a helper without a parent may be its own.
        let within = table(&[
            (50, of(20, 1, 50)),
            (10, of(30, 20, 50)),
            (11, of(32, 31, 50)),
        ]);
        assert!(!within.unrelated(11, 10));
        for ours in [10, 11, 12] {
            assert!(!t.unrelated(ours, 10), "{ours}");
        }
        for stranger in [1, 50, 13, 14, 15, 16] {
            assert!(t.unrelated(stranger, 10), "{stranger}");
        }
        assert!(!t.unrelated(17, 10), "no proof is no proof");
        assert!(!t.unrelated(13, 99), "nothing is known about the ancestor");
    }

    #[test]
    fn a_first_parent_older_than_the_ancestor_rules_an_orphan_out() {
        let of = |order, asked_at| Origin {
            asked_at: Some(asked_at),
            ..row(order, None, order as u32, None)
        };
        let t = table(&[
            (10, of(30, 500)),
            (11, of(31, 501)),
            (12, of(32, 500)),
            (13, of(33, 7)),
        ]);
        assert!(!t.unrelated(11, 10) && t.unrelated(12, 10) && t.unrelated(13, 10));
        // The count starts again while the ancestor runs.
        let t = table(&[(10, of(30, u32::MAX)), (11, of(31, 3))]);
        assert!(!t.unrelated(11, 10));
    }

    #[test]
    fn a_control_group_a_session_or_an_end_rules_a_process_out() {
        let here = |order, session| row(order, None, session, Some("0::/a"));
        let mut over = here(60, 10);
        over.ended = true;
        let t = table(&[
            (10, here(50, 10)),
            (11, here(50, 10)),
            (12, here(70, 12)),
            (13, here(49, 13)),
            (14, here(71, 13)),
            (15, row(72, None, 15, Some("0::/b"))),
            (16, over),
            (17, row(73, None, 17, None)),
        ]);
        // Started within the same tick, detached, or in a group that cannot be read.
        for unknown in [10, 11, 12, 17] {
            assert!(!t.unrelated(unknown, 10), "{unknown}");
        }
        for stranger in [13, 14, 15, 16] {
            assert!(t.unrelated(stranger, 10), "{stranger}");
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_program_whose_first_thread_ended_has_not_ended() {
        let line = |state: &str, threads: u32| {
            format!("7 (a) b) {state} 1 7 9 0 -1 4194560 1 2 3 4 5 6 7 8 20 0 {threads} 0 1234 9 9")
        };
        let read = |state, threads| linux::origin(&line(state, threads)).unwrap_or_default();
        assert!(read("Z", 1).ended && !read("Z", 2).ended && !read("S", 1).ended);
        assert_eq!((read("S", 1).order, read("S", 1).session), (1234, Some(9)));
    }
}
