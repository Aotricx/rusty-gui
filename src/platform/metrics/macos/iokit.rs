//! IOKit and CoreFoundation helpers: registry properties, the System Management
//! Controller (temperatures, fans), disk counters, GPU statistics and battery details.

// SAFETY, for each `unsafe` block here without a reason of its own: a C function of a system
// framework is called with the signature of its header; references are checked for null first and
// released once, when they came from a `Create` or `Copy` function; out pointers and buffers are
// live, with their own length.

use std::ffi::{CString, c_char, c_void};

pub(super) type Cf = *mut c_void;
type IoObject = u32;
const UTF8: u32 = 0x0800_0100;
const NUMBER_SINT64: isize = 4;

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFStringCreateWithBytes(alloc: Cf, bytes: *const u8, len: isize, enc: u32, ext: u8) -> Cf;
    fn CFDictionaryGetValue(dict: Cf, key: Cf) -> Cf;
    fn CFNumberGetValue(number: Cf, kind: isize, out: *mut c_void) -> u8;
    fn CFBooleanGetValue(value: Cf) -> u8;
    fn CFStringGetCString(s: Cf, buf: *mut c_char, size: isize, enc: u32) -> u8;
    fn CFDataGetLength(data: Cf) -> isize;
    fn CFDataGetBytes(data: Cf, start: isize, len: isize, out: *mut u8);
    fn CFGetTypeID(value: Cf) -> usize;
    fn CFNumberGetTypeID() -> usize;
    fn CFBooleanGetTypeID() -> usize;
    fn CFStringGetTypeID() -> usize;
    fn CFDictionaryGetTypeID() -> usize;
    fn CFDataGetTypeID() -> usize;
    fn CFArrayGetCount(array: Cf) -> isize;
    fn CFArrayGetValueAtIndex(array: Cf, index: isize) -> Cf;
    fn CFRelease(value: Cf);
}

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOServiceMatching(name: *const c_char) -> Cf;
    fn IOServiceGetMatchingServices(port: u32, matching: Cf, iterator: *mut IoObject) -> i32;
    fn IOServiceGetMatchingService(port: u32, matching: Cf) -> IoObject;
    fn IOIteratorNext(iterator: IoObject) -> IoObject;
    fn IOObjectRelease(object: IoObject) -> i32;
    fn IORegistryEntryCreateCFProperties(
        entry: IoObject,
        props: *mut Cf,
        alloc: Cf,
        options: u32,
    ) -> i32;
    fn IORegistryEntryGetParentEntry(
        entry: IoObject,
        plane: *const c_char,
        parent: *mut IoObject,
    ) -> i32;
    fn IOServiceOpen(service: IoObject, task: u32, kind: u32, connect: *mut IoObject) -> i32;
    fn IOServiceClose(connect: IoObject) -> i32;
    fn IOConnectCallStructMethod(
        connect: IoObject,
        selector: u32,
        input: *const c_void,
        input_len: usize,
        output: *mut c_void,
        output_len: *mut usize,
    ) -> i32;
    fn IOPSCopyPowerSourcesInfo() -> Cf;
    fn IOPSCopyPowerSourcesList(blob: Cf) -> Cf;
    fn IOPSGetPowerSourceDescription(blob: Cf, source: Cf) -> Cf;
}

unsafe extern "C" {
    fn mach_task_self() -> u32;
}

/// An owned CoreFoundation object released on drop.
pub(super) struct Owned(pub(super) Cf);

impl Drop for Owned {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: a +1 reference from a Create/Copy call, released once.
            unsafe { CFRelease(self.0) };
        }
    }
}

fn cfstr(s: &str) -> Owned {
    // SAFETY: pointer and length describe a live UTF-8 buffer.
    Owned(unsafe {
        CFStringCreateWithBytes(std::ptr::null_mut(), s.as_ptr(), s.len() as isize, UTF8, 0)
    })
}

/// A borrowed view of a CoreFoundation dictionary.
#[derive(Clone, Copy)]
pub(super) struct Dict(Cf);

impl Dict {
    fn value(&self, key: &str) -> Option<Cf> {
        let key = cfstr(key);
        // SAFETY: both are live CF objects; the returned value is borrowed from the dictionary.
        let value = unsafe { CFDictionaryGetValue(self.0, key.0) };
        (!value.is_null()).then_some(value)
    }

    pub(super) fn i64(&self, key: &str) -> Option<i64> {
        let v = self.value(key)?;
        // SAFETY: the type is checked before the value is read as a number.
        unsafe {
            if CFGetTypeID(v) != CFNumberGetTypeID() {
                return None;
            }
            let mut out = 0i64;
            (CFNumberGetValue(v, NUMBER_SINT64, (&raw mut out).cast()) != 0).then_some(out)
        }
    }

    pub(super) fn bool(&self, key: &str) -> Option<bool> {
        let v = self.value(key)?;
        // SAFETY: the type is checked first.
        unsafe { (CFGetTypeID(v) == CFBooleanGetTypeID()).then(|| CFBooleanGetValue(v) != 0) }
    }

    pub(super) fn string(&self, key: &str) -> Option<String> {
        let v = self.value(key)?;
        string_of(v)
    }

    /// A nested dictionary.
    pub(super) fn dict(&self, key: &str) -> Option<Dict> {
        let v = self.value(key)?;
        // SAFETY: type check only.
        unsafe { (CFGetTypeID(v) == CFDictionaryGetTypeID()).then_some(Dict(v)) }
    }

    /// The bytes of a `CFData` (device names are published this way), trailing NULs trimmed.
    pub(super) fn text_data(&self, key: &str) -> Option<String> {
        let v = self.value(key)?;
        // SAFETY: the type is checked and the buffer is sized by CFDataGetLength.
        unsafe {
            if CFGetTypeID(v) == CFStringGetTypeID() {
                return string_of(v);
            }
            if CFGetTypeID(v) != CFDataGetTypeID() {
                return None;
            }
            let len = CFDataGetLength(v).max(0) as usize;
            let mut bytes = vec![0u8; len];
            CFDataGetBytes(v, 0, len as isize, bytes.as_mut_ptr());
            let text = String::from_utf8_lossy(&bytes);
            Some(text.trim_end_matches('\0').to_owned()).filter(|s| !s.is_empty())
        }
    }

    /// The first four bytes of a `CFData` as a little-endian integer (PCI ids).
    pub(super) fn data_u32(&self, key: &str) -> Option<u32> {
        let v = self.value(key)?;
        // SAFETY: the type is checked and at most four bytes are read.
        unsafe {
            if CFGetTypeID(v) != CFDataGetTypeID() {
                return None;
            }
            let len = CFDataGetLength(v).clamp(0, 4) as usize;
            if len == 0 {
                return None;
            }
            let mut bytes = [0u8; 4];
            CFDataGetBytes(v, 0, len as isize, bytes.as_mut_ptr());
            Some(u32::from_le_bytes(bytes))
        }
    }
}

fn string_of(v: Cf) -> Option<String> {
    // SAFETY: the type is checked and the buffer length is passed.
    unsafe {
        if CFGetTypeID(v) != CFStringGetTypeID() {
            return None;
        }
        let mut buf = [0 as c_char; 256];
        (CFStringGetCString(v, buf.as_mut_ptr(), 256, UTF8) != 0).then(|| {
            std::ffi::CStr::from_ptr(buf.as_ptr())
                .to_string_lossy()
                .into_owned()
        })
    }
}

/// An owned registry entry or iterator.
pub(super) struct Entry(IoObject);

impl Drop for Entry {
    fn drop(&mut self) {
        // SAFETY: an object handle obtained from IOKit, released once.
        unsafe { IOObjectRelease(self.0) };
    }
}

impl Entry {
    /// All properties of the entry.
    pub(super) fn properties(&self) -> Option<Props> {
        let mut props: Cf = std::ptr::null_mut();
        // SAFETY: `props` is a valid out pointer; the result is owned by `Props`.
        let rc = unsafe {
            IORegistryEntryCreateCFProperties(self.0, &mut props, std::ptr::null_mut(), 0)
        };
        (rc == 0 && !props.is_null()).then_some(Props(Owned(props)))
    }

    /// The parent in the service plane.
    pub(super) fn parent(&self) -> Option<Entry> {
        let mut parent = 0;
        // SAFETY: a valid entry, a NUL-terminated plane name and an out pointer.
        let rc =
            unsafe { IORegistryEntryGetParentEntry(self.0, c"IOService".as_ptr(), &mut parent) };
        (rc == 0 && parent != 0).then_some(Entry(parent))
    }
}

/// Owned properties dictionary.
pub(super) struct Props(Owned);

impl Props {
    pub(super) fn dict(&self) -> Dict {
        Dict(self.0.0)
    }
}

/// Every service matching a class name.
pub(super) fn services(class: &str) -> Vec<Entry> {
    let Ok(name) = CString::new(class) else {
        return Vec::new();
    };
    let mut iter: IoObject = 0;
    // SAFETY: the matching dictionary is consumed by the call; `iter` is a valid out pointer.
    let rc =
        unsafe { IOServiceGetMatchingServices(0, IOServiceMatching(name.as_ptr()), &mut iter) };
    if rc != 0 {
        return Vec::new();
    }
    let iterator = Entry(iter);
    let mut out = Vec::new();
    loop {
        // SAFETY: the iterator is live until `iterator` drops.
        let next = unsafe { IOIteratorNext(iterator.0) };
        if next == 0 {
            break;
        }
        out.push(Entry(next));
    }
    out
}

/// The first service matching a class name.
pub(super) fn service(class: &str) -> Option<Entry> {
    let name = CString::new(class).ok()?;
    // SAFETY: the matching dictionary is consumed by the call.
    let s = unsafe { IOServiceGetMatchingService(0, IOServiceMatching(name.as_ptr())) };
    (s != 0).then_some(Entry(s))
}

/// Total bytes read and written by every block storage driver.
pub(super) fn disk_bytes() -> Option<(u64, u64)> {
    let drivers = services("IOBlockStorageDriver");
    if drivers.is_empty() {
        return None;
    }
    let (mut read, mut written) = (0u64, 0u64);
    let mut any = false;
    for driver in drivers {
        let Some(props) = driver.properties() else {
            continue;
        };
        let Some(stats) = props.dict().dict("Statistics") else {
            continue;
        };
        if let (Some(r), Some(w)) = (stats.i64("Bytes (Read)"), stats.i64("Bytes (Write)")) {
            read = read.saturating_add(r.max(0) as u64);
            written = written.saturating_add(w.max(0) as u64);
            any = true;
        }
    }
    any.then_some((read, written))
}

/// A graphics accelerator's readings.
pub(super) struct GpuReading {
    pub name: String,
    pub vendor: Option<String>,
    pub util_percent: Option<f64>,
    pub mem_used_bytes: Option<u64>,
    pub cores: Option<u32>,
    pub unified: bool,
}

/// Every `IOAccelerator` with its performance statistics.
pub(super) fn gpus() -> Vec<GpuReading> {
    let mut out = Vec::new();
    for accel in services("IOAccelerator") {
        let Some(props) = accel.properties() else {
            continue;
        };
        let dict = props.dict();
        let class = dict.string("IOClass").unwrap_or_default();
        let stats = dict.dict("PerformanceStatistics");
        let parent = accel.parent().and_then(|p| p.properties());
        let parent_dict = parent.as_ref().map(Props::dict);
        let apple = class.starts_with("AGX");
        let name = parent_dict
            .and_then(|p| p.text_data("model"))
            .or_else(|| dict.text_data("model"))
            .unwrap_or_else(|| class.clone());
        let vendor = if apple {
            Some("Apple".to_owned())
        } else {
            parent_dict
                .and_then(|p| p.data_u32("vendor-id"))
                .and_then(|id| match id {
                    0x1002 => Some("AMD".to_owned()),
                    0x8086 => Some("Intel".to_owned()),
                    0x10de => Some("NVIDIA".to_owned()),
                    _ => None,
                })
        };
        let util = stats.and_then(|s| {
            s.i64("Device Utilization %")
                .or_else(|| s.i64("GPU Activity(%)"))
                .or_else(|| s.i64("Renderer Utilization %"))
        });
        let mem = stats.and_then(|s| {
            s.i64("In use system memory")
                .or_else(|| s.i64("vramUsedBytes"))
        });
        let cores = parent_dict
            .and_then(|p| p.i64("gpu-core-count"))
            .or_else(|| dict.i64("gpu-core-count"));
        out.push(GpuReading {
            name,
            vendor,
            util_percent: util.map(|v| v.clamp(0, 100) as f64),
            mem_used_bytes: mem.map(|v| v.max(0) as u64),
            cores: cores.and_then(|c| u32::try_from(c).ok()),
            unified: apple,
        });
    }
    out
}

/// Battery readings from the power source and `AppleSmartBattery`.
pub(super) struct BatteryReading {
    pub percent: Option<f64>,
    pub charging: Option<bool>,
    pub charged: Option<bool>,
    pub on_ac: Option<bool>,
    pub minutes_to_empty: Option<i64>,
    pub minutes_to_full: Option<i64>,
    pub cycles: Option<u32>,
    pub watts: Option<f64>,
}

/// The internal battery, `None` on machines without one.
pub(super) fn battery() -> Option<BatteryReading> {
    // SAFETY: Copy functions return +1 objects owned by `Owned`; the description is
    // borrowed from the blob, which outlives its use below.
    let blob = Owned(unsafe { IOPSCopyPowerSourcesInfo() });
    if blob.0.is_null() {
        return None;
    }
    let list = Owned(unsafe { IOPSCopyPowerSourcesList(blob.0) });
    if list.0.is_null() {
        return None;
    }
    let mut found = None;
    let count = unsafe { CFArrayGetCount(list.0) };
    for i in 0..count {
        let source = unsafe { CFArrayGetValueAtIndex(list.0, i) };
        let desc = unsafe { IOPSGetPowerSourceDescription(blob.0, source) };
        if desc.is_null() {
            continue;
        }
        let d = Dict(desc);
        if d.string("Type").as_deref() == Some("InternalBattery") {
            found = Some(d);
            break;
        }
    }
    let d = found?;
    let cur = d.i64("Current Capacity");
    let max = d.i64("Max Capacity").filter(|m| *m > 0);
    let minute = |key: &str| d.i64(key).filter(|m| *m >= 0);
    let smart = service("AppleSmartBattery").and_then(|e| e.properties());
    let smart = smart.as_ref().map(Props::dict);
    let watts = smart.and_then(|s| {
        // `Amperage` is a signed 64-bit count of milliamps stored unsigned (negative while discharging).
        let amps = s.i64("Amperage")? as f64 / 1000.0;
        let volts = s.i64("Voltage")? as f64 / 1000.0;
        Some(amps * volts)
    });
    Some(BatteryReading {
        percent: cur
            .zip(max)
            .map(|(c, m)| (c as f64 / m as f64 * 100.0).clamp(0.0, 100.0)),
        charging: d.bool("Is Charging"),
        charged: d.bool("Is Charged"),
        on_ac: d.string("Power Source State").map(|s| s == "AC Power"),
        minutes_to_empty: minute("Time to Empty"),
        minutes_to_full: minute("Time to Full Charge"),
        cycles: smart
            .and_then(|s| s.i64("CycleCount"))
            .and_then(|c| u32::try_from(c).ok()),
        watts,
    })
}

// ---- System Management Controller ---------------------------------------------------------

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct SmcVersion {
    major: u8,
    minor: u8,
    build: u8,
    reserved: u8,
    release: u16,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct SmcPLimit {
    version: u16,
    length: u16,
    cpu: u32,
    gpu: u32,
    mem: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct SmcKeyInfo {
    size: u32,
    kind: u32,
    attributes: u8,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct SmcParam {
    key: u32,
    version: SmcVersion,
    p_limit: SmcPLimit,
    key_info: SmcKeyInfo,
    result: u8,
    status: u8,
    data8: u8,
    data32: u32,
    bytes: [u8; 32],
}

const SMC_READ_KEY: u8 = 5;
const SMC_READ_INDEX: u8 = 8;
const SMC_GET_KEY_INFO: u8 = 9;
const SMC_KERNEL_INDEX: u32 = 2;

const fn fourcc(s: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*s)
}

/// One decoded SMC reading.
pub(super) struct SmcValue {
    kind: u32,
    size: u32,
    bytes: [u8; 32],
}

impl SmcValue {
    /// The value as a number for the types sensors use: `flt`, `sp78`, `fpe2`, `ui8`, `ui16`, `ui32`.
    pub(super) fn number(&self) -> Option<f64> {
        let b = &self.bytes;
        match (&self.kind.to_be_bytes(), self.size) {
            (b"flt ", 4) => Some(f64::from(f32::from_le_bytes([b[0], b[1], b[2], b[3]]))),
            (b"sp78", 2) => Some(f64::from(i16::from_be_bytes([b[0], b[1]])) / 256.0),
            (b"fpe2", 2) => Some(f64::from(u16::from_be_bytes([b[0], b[1]])) / 4.0),
            (b"ui8 ", 1) => Some(f64::from(b[0])),
            (b"ui16", 2) => Some(f64::from(u16::from_be_bytes([b[0], b[1]]))),
            (b"ui32", 4) => Some(f64::from(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))),
            _ => None,
        }
    }
}

/// An open connection to `AppleSMC`.
pub(super) struct Smc(IoObject);

impl Drop for Smc {
    fn drop(&mut self) {
        // SAFETY: the connection was opened by `Smc::open` and is closed once.
        unsafe { IOServiceClose(self.0) };
    }
}

impl Smc {
    pub(super) fn open() -> Option<Self> {
        let service = service("AppleSMC")?;
        let mut connect = 0;
        // SAFETY: a live service, this task and an out pointer.
        let rc = unsafe { IOServiceOpen(service.0, mach_task_self(), 0, &mut connect) };
        (rc == 0 && connect != 0).then_some(Self(connect))
    }

    fn call(&self, input: &SmcParam) -> Option<SmcParam> {
        let mut out = SmcParam::default();
        let mut len = size_of::<SmcParam>();
        // SAFETY: both structures are `repr(C)` of the size the driver expects.
        let rc = unsafe {
            IOConnectCallStructMethod(
                self.0,
                SMC_KERNEL_INDEX,
                (input as *const SmcParam).cast(),
                size_of::<SmcParam>(),
                (&raw mut out).cast(),
                &mut len,
            )
        };
        (rc == 0 && out.result == 0).then_some(out)
    }

    /// Reads a key by its four-character name.
    pub(super) fn read(&self, key: &str) -> Option<SmcValue> {
        let code: [u8; 4] = key.as_bytes().try_into().ok()?;
        self.read_code(fourcc(&code))
    }

    fn read_code(&self, key: u32) -> Option<SmcValue> {
        let info = self.call(&SmcParam {
            key,
            data8: SMC_GET_KEY_INFO,
            ..SmcParam::default()
        })?;
        let size = info.key_info.size.min(32);
        let out = self.call(&SmcParam {
            key,
            key_info: SmcKeyInfo {
                size,
                ..info.key_info
            },
            data8: SMC_READ_KEY,
            ..SmcParam::default()
        })?;
        Some(SmcValue {
            kind: info.key_info.kind,
            size,
            bytes: out.bytes,
        })
    }

    /// Every four-character key the controller has, in index order.
    pub(super) fn keys(&self) -> Vec<String> {
        let Some(count) = self.read("#KEY").and_then(|v| v.number()) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for index in 0..count as u32 {
            let Some(r) = self.call(&SmcParam {
                data8: SMC_READ_INDEX,
                data32: index,
                ..SmcParam::default()
            }) else {
                continue;
            };
            let name = r.key.to_be_bytes();
            if name.iter().all(|b| b.is_ascii_graphic()) {
                out.push(String::from_utf8_lossy(&name).into_owned());
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smc_parameter_block_has_the_driver_layout() {
        assert_eq!(size_of::<SmcParam>(), 80);
    }

    #[test]
    fn smc_numbers_decode() {
        let mut v = SmcValue {
            kind: fourcc(b"sp78"),
            size: 2,
            bytes: [0; 32],
        };
        v.bytes[0] = 0x2a;
        v.bytes[1] = 0x80;
        assert_eq!(v.number(), Some(42.5));
        let v = SmcValue {
            kind: fourcc(b"flt "),
            size: 4,
            bytes: {
                let mut b = [0; 32];
                b[..4].copy_from_slice(&36.25f32.to_le_bytes());
                b
            },
        };
        assert_eq!(v.number(), Some(36.25));
    }
}
