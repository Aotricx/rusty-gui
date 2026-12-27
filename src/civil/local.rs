//! The zone this computer is set to, now and after a trip, and the zones of the system by name.

use super::TimeZone;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock, PoisonError, RwLock};
use std::time::{Duration, Instant};

/// A zone and the name it goes by.
#[derive(Debug, PartialEq)]
struct Place {
    name: Option<String>,
    zone: TimeZone,
}

/// What the zone was read from. Another one means that the setting changed.
#[derive(PartialEq)]
struct Source {
    #[cfg(windows)]
    setting: Option<super::windows::Setting>,
    /// `TZ`, which sets the zone of one program.
    #[cfg(not(windows))]
    variable: Option<String>,
    /// Where `/etc/localtime` leads. A system that keeps a copy there writes a new one.
    #[cfg(not(windows))]
    file: (
        Option<std::path::PathBuf>,
        Option<(std::time::SystemTime, u64)>,
    ),
}

struct Seen {
    place: &'static Place,
    source: Source,
    at: Instant,
}

/// The system is asked again after this long, so that the zone costs nothing in every label of a
/// frame.
const LOOK_AGAIN: Duration = Duration::from_secs(1);
static SEEN: RwLock<Option<Seen>> = RwLock::new(None);
/// Every place this program was in. They stay, because [`local_time_zone`] lends them out, and one
/// that is seen again is used again.
static PLACES: Mutex<Vec<&'static Place>> = Mutex::new(Vec::new());
thread_local! {
    static SCOPED: RefCell<Vec<&'static Place>> = const { RefCell::new(Vec::new()) };
}

fn kept(place: Place) -> &'static Place {
    let mut places = PLACES.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(known) = places.iter().find(|known| ***known == place) {
        return known;
    }
    let place: &'static Place = Box::leak(Box::new(place));
    places.push(place);
    place
}

static UTC: Place = Place {
    name: None,
    zone: TimeZone {
        transitions: Vec::new(),
        indices: Vec::new(),
        types: Vec::new(),
        footer: None,
    },
};

fn here() -> &'static Place {
    if let Some(place) = SCOPED.with_borrow(|places| places.last().copied()) {
        return place;
    }
    // A page has neither files nor this clock.
    if cfg!(target_arch = "wasm32") {
        return &UTC;
    }
    {
        let seen = SEEN.read().unwrap_or_else(PoisonError::into_inner);
        if let Some(seen) = seen.as_ref().filter(|seen| seen.at.elapsed() < LOOK_AGAIN) {
            return seen.place;
        }
    }
    let source = Source::now();
    settle(
        &mut SEEN.write().unwrap_or_else(PoisonError::into_inner),
        source,
    )
}

/// The place of `source`, which is read only when it is another one than before.
fn settle(seen: &mut Option<Seen>, source: Source) -> &'static Place {
    if let Some(same) = seen.as_mut().filter(|seen| seen.source == source) {
        same.at = Instant::now();
        return same.place;
    }
    let place = source.place().map_or(&UTC, kept);
    *seen = Some(Seen {
        place,
        source,
        at: Instant::now(),
    });
    place
}

/// The zone this computer is set to: `/etc/localtime` or `TZ`, on Windows the zone of the system's
/// settings. UTC when there is none.
///
/// It follows the setting within a second, so ask again instead of keeping the answer: somebody
/// travels with the program open, and what is shown and planned has to go along.
#[must_use]
pub fn local_time_zone() -> &'static TimeZone {
    &here().zone
}

/// The IANA name of [`local_time_zone`], such as `Europe/Paris`, when the system tells it.
#[must_use]
pub fn local_time_zone_name() -> Option<&'static str> {
    here().name.as_deref()
}

/// Puts this thread into the zone `name` until the guard is dropped, for a test of a trip. `None`
/// for a zone the system does not know.
#[must_use = "the zone applies until the guard is dropped"]
pub fn scoped_time_zone(name: &str) -> Option<ZoneScope> {
    let place = kept(Place {
        name: Some(name.to_owned()),
        zone: TimeZone::named(name)?,
    });
    SCOPED.with_borrow_mut(|places| places.push(place));
    Some(ZoneScope(std::marker::PhantomData))
}

/// Takes this thread back to the zone before. See [`scoped_time_zone`].
#[derive(Debug)]
pub struct ZoneScope(std::marker::PhantomData<*const ()>);

impl Drop for ZoneScope {
    fn drop(&mut self) {
        SCOPED.with_borrow_mut(|places| places.pop());
    }
}

/// Whether `name` can be the name of a zone, and not a way to another file.
fn plain(name: &str) -> bool {
    name.len() <= 100
        && name.split('/').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_+-".contains(&b))
        })
}

/// The rules of the zone `name` as a TZif file, to hand to a program that has no zones itself, such
/// as a page. [`TimeZone::parse_tzif`] reads it.
#[must_use]
pub fn time_zone_file(name: &str) -> Option<Vec<u8>> {
    if !plain(name) {
        return None;
    }
    #[cfg(windows)]
    return super::icu::zone(name).map(|zone| zone.to_tzif());
    #[cfg(not(windows))]
    // The second is where NixOS keeps them.
    ["/usr/share/zoneinfo", "/etc/zoneinfo"]
        .iter()
        .find_map(|dir| std::fs::read(std::path::Path::new(dir).join(name)).ok())
}

impl TimeZone {
    /// The zone with the IANA name `name`, such as `America/New_York`, by the rules of the system.
    /// They are read once. `None` for a name the system does not know.
    ///
    /// Windows knows them from version 1903 on.
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        static KNOWN: OnceLock<Mutex<HashMap<String, TimeZone>>> = OnceLock::new();
        if matches!(name, "UTC" | "Etc/UTC") {
            return Some(Self::utc());
        }
        let known = || {
            let known = KNOWN.get_or_init(Mutex::default);
            known.lock().unwrap_or_else(PoisonError::into_inner)
        };
        if let Some(zone) = known().get(name) {
            return Some(zone.clone());
        }
        let zone = Self::parse_tzif(&time_zone_file(name)?)?;
        known().insert(name.to_owned(), zone.clone());
        Some(zone)
    }

    /// This zone as a TZif file without a rule for the time after its last change.
    #[cfg(any(windows, test))]
    fn to_tzif(&self) -> Vec<u8> {
        let header = |changes: usize, types: usize| {
            let mut head = b"TZif2".to_vec();
            head.resize(20, 0);
            // The kinds of time all have the empty name, which is one zero.
            for count in [0, 0, 0, changes, types, 1] {
                head.extend((count as u32).to_be_bytes());
            }
            head
        };
        let types = |out: &mut Vec<u8>, types: &[super::LocalType]| {
            for kind in types {
                out.extend(kind.offset.to_be_bytes());
                out.extend([u8::from(kind.dst), 0]);
            }
            out.push(0);
        };
        // The first part is for readers from before the year 2038 mattered.
        let mut out = header(0, 1);
        types(&mut out, &self.types[..1]);
        out.extend(header(self.transitions.len(), self.types.len()));
        for at in &self.transitions {
            out.extend(at.to_be_bytes());
        }
        out.extend(&self.indices);
        types(&mut out, &self.types);
        out.extend(b"\n\n");
        out
    }
}

#[cfg(windows)]
impl Source {
    fn now() -> Self {
        Self {
            setting: super::windows::Setting::read(),
        }
    }
    fn place(&self) -> Option<Place> {
        let setting = self.setting.as_ref()?;
        let zone = setting.zone()?;
        // Somebody who switched the change of the clocks off is not in the zone of that name: in
        // summer it is another hour there.
        let now = super::unix_now();
        let same = |named: TimeZone| {
            [now, now + 182 * super::SECS_PER_DAY]
                .iter()
                .all(|at| named.offset_at(*at) == zone.offset_at(*at))
        };
        let name = super::icu::name(setting.key()).filter(|name| {
            !setting.without_daylight_time() || TimeZone::named(name).is_some_and(same)
        });
        Some(Place { name, zone })
    }
}

#[cfg(not(windows))]
impl Source {
    fn now() -> Self {
        let file = std::path::Path::new("/etc/localtime");
        let written = std::fs::metadata(file).ok();
        Self {
            variable: std::env::var("TZ").ok(),
            file: (
                std::fs::read_link(file).ok(),
                written.and_then(|data| Some((data.modified().ok()?, data.len()))),
            ),
        }
    }

    fn place(&self) -> Option<Place> {
        if let Some(value) = &self.variable {
            return Some(from_variable(value));
        }
        let zone = TimeZone::parse_tzif(&std::fs::read("/etc/localtime").ok()?)?;
        // Debian writes the name beside a copy.
        let beside = || std::fs::read_to_string("/etc/timezone").ok();
        let name = self.file.0.as_ref().and_then(|link| {
            let (_, name) = link.to_str()?.rsplit_once("zoneinfo/")?;
            Some(name.to_owned())
        });
        let name = name.or_else(|| Some(beside()?.trim().to_owned()));
        Some(Place {
            name: name.filter(|name| TimeZone::named(name).as_ref() == Some(&zone)),
            zone,
        })
    }
}

/// What `TZ` says: a name, a file, or a rule such as `EST5EDT,M3.2.0,M11.1.0`. Without a sense it
/// means UTC, as for every other program.
#[cfg(not(windows))]
fn from_variable(value: &str) -> Place {
    let value = value.strip_prefix(':').unwrap_or(value);
    let name = value
        .rsplit_once("zoneinfo/")
        .map_or(value, |(_, name)| name);
    if let Some(zone) = TimeZone::named(name) {
        return Place {
            name: Some(name.to_owned()),
            zone,
        };
    }
    let file = || {
        let path = value.starts_with('/').then_some(value)?;
        TimeZone::parse_tzif(&std::fs::read(path).ok()?)
    };
    let rule = || {
        Some(TimeZone {
            footer: Some(super::PosixZone::parse(value)?),
            ..TimeZone::utc()
        })
    };
    Place {
        name: None,
        zone: file().or_else(rule).unwrap_or_else(TimeZone::utc),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_zone_that_is_written_reads_the_same() {
        let of = |offset, dst| super::super::LocalType { offset, dst };
        for zone in [
            TimeZone::fixed(-12_600),
            TimeZone {
                transitions: vec![-5, 1_774_746_000, 1_792_890_000],
                indices: vec![0, 1, 0],
                types: vec![of(3600, false), of(7200, true)],
                footer: None,
            },
        ] {
            assert_eq!(TimeZone::parse_tzif(&zone.to_tzif()), Some(zone));
        }
    }

    #[test]
    fn a_name_never_leads_to_another_file() {
        for name in ["", "/etc/localtime", "../localtime", "Europe//Paris", "a b"] {
            assert!(time_zone_file(name).is_none(), "{name}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_trip_moves_the_zone_while_the_program_runs() {
        let mut seen = None;
        for (name, hours) in [("America/New_York", -5), ("Europe/Paris", 1)] {
            let there = Source {
                variable: Some(name.to_owned()),
                file: (None, None),
            };
            let place = settle(&mut seen, there);
            assert_eq!(place.name.as_deref(), Some(name));
            assert_eq!(place.zone.offset_at(1_798_375_800), hours * 3600);
        }
        let home = local_time_zone();
        {
            let _tokyo = scoped_time_zone("Asia/Tokyo").expect("a zone of this system");
            assert_eq!(local_time_zone().offset_at(0), 9 * 3600);
            assert_eq!(local_time_zone_name(), Some("Asia/Tokyo"));
        }
        assert_eq!(local_time_zone(), home);
    }

    #[cfg(unix)]
    #[test]
    fn the_variable_names_a_zone_a_file_or_a_rule() {
        let summer = 1_780_000_000; // 28 May 2026
        for (value, name, hours) in [
            ("Asia/Tokyo", Some("Asia/Tokyo"), 9),
            (":Europe/Paris", Some("Europe/Paris"), 2),
            ("/usr/share/zoneinfo/Asia/Tokyo", Some("Asia/Tokyo"), 9),
            ("EST5EDT,M3.2.0,M11.1.0", None, -4),
            ("", None, 0),
            ("Nowhere/Land", None, 0),
        ] {
            let place = from_variable(value);
            assert_eq!(place.name.as_deref(), name, "{value}");
            assert_eq!(place.zone.offset_at(summer), hours * 3600, "{value}");
        }
    }
}
