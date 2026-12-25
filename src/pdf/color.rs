//! Colors of all the kinds a file can have, as red, green and blue.
use super::file::File;
use super::function::{Function, numbers};
use super::object::{Dict, Object};
use std::sync::Arc;

/// Spaces that are built on others.
const MAX_DEPTH: usize = 8;

pub(super) type Rgb = [u8; 3];

#[derive(Clone, Debug)]
pub(super) enum Space {
    Gray,
    Rgb,
    Cmyk,
    /// Relative to the white of the paper, which becomes that of the screen.
    Lab([f64; 4]),
    Indexed {
        colors: Arc<Vec<Rgb>>,
    },
    /// Inks that are given in another space.
    Inks {
        count: usize,
        base: Box<Space>,
        tint: Arc<Function>,
        /// Whether none of the inks leaves a mark.
        none: bool,
    },
    Pattern(Option<Box<Space>>),
}

fn byte(v: f64) -> u8 {
    (v.clamp(0., 1.) * 255. + 0.5) as u8
}

/// What four inks give on paper: a mixture of the sixteen ways to print them full or not at all.
pub(super) fn cmyk(c: f64, m: f64, y: f64, k: f64) -> Rgb {
    // White, cyan, magenta, blue, yellow, green, red and all three, then the same with black.
    const FULL: [[f64; 3]; 16] = [
        [255., 255., 255.],
        [0., 174., 239.],
        [236., 0., 140.],
        [46., 49., 146.],
        [255., 242., 0.],
        [0., 166., 81.],
        [237., 28., 36.],
        [54., 54., 57.],
        [35., 31., 32.],
        [0., 20., 28.],
        [30., 0., 10.],
        [8., 4., 20.],
        [28., 26., 0.],
        [0., 18., 6.],
        [28., 2., 2.],
        [0., 0., 0.],
    ];
    let ink = [c, m, y, k].map(|v| v.clamp(0., 1.));
    let mut out = [0.; 3];
    for (n, color) in FULL.iter().enumerate() {
        let much: f64 = (0..4)
            .map(|i| {
                if n >> i & 1 == 1 {
                    ink[i]
                } else {
                    1. - ink[i]
                }
            })
            .product();
        for (o, v) in out.iter_mut().zip(color) {
            *o += much * v;
        }
    }
    out.map(|v| (v + 0.5) as u8)
}

impl Space {
    pub fn read(file: &File, object: &Object, resources: Option<&Dict>) -> Option<Self> {
        Self::inside(file, object, resources, 0)
    }
    fn inside(
        file: &File,
        object: &Object,
        resources: Option<&Dict>,
        depth: usize,
    ) -> Option<Self> {
        if depth > MAX_DEPTH {
            return None;
        }
        let object = file.get(object);
        let named = |name: &str| {
            let spaces = file.entry(resources?, "ColorSpace");
            let space = spaces.dict()?.raw(name).clone();
            (!space.is_null()).then_some(space)
        };
        if let Some(name) = object.name() {
            // A file can say what it means by the plain names.
            let instead = |name: &str| {
                let own = named(name)?;
                Self::inside(file, &own, None, depth + 1)
            };
            return match name {
                "DeviceGray" | "G" | "CalGray" => instead("DefaultGray").or(Some(Self::Gray)),
                "DeviceRGB" | "RGB" | "CalRGB" => instead("DefaultRGB").or(Some(Self::Rgb)),
                "DeviceCMYK" | "CMYK" => instead("DefaultCMYK").or(Some(Self::Cmyk)),
                "Pattern" => Some(Self::Pattern(None)),
                name => Self::inside(file, &named(name)?, resources, depth + 1),
            };
        }
        let list = object.list()?;
        let at = |n: usize| file.get(list.get(n).unwrap_or(&Object::Null));
        let below = |n: usize| Self::inside(file, list.get(n)?, resources, depth + 1);
        match at(0).name()? {
            "Lab" => {
                let dict = at(1);
                let dict = dict.dict()?;
                let range = numbers(file, dict, "Range");
                Some(Self::Lab(
                    range.try_into().unwrap_or([-100., 100., -100., 100.]),
                ))
            }
            "ICCBased" => {
                let profile = at(1);
                let dict = profile.dict()?;
                let count = file.entry(dict, "N").int();
                let own = Self::inside(file, dict.raw("Alternate"), resources, depth + 1)
                    .filter(|s| Some(s.count() as i64) == count && !matches!(s, Self::Pattern(_)));
                own.or(match count {
                    Some(1) => Some(Self::Gray),
                    Some(3) => Some(Self::Rgb),
                    Some(4) => Some(Self::Cmyk),
                    _ => None,
                })
            }
            "Indexed" | "I" => {
                let base = below(1)?;
                let most = at(2).int()?.clamp(0, 255) as usize;
                let table = match at(3) {
                    Object::Text(text) => text.to_vec(),
                    Object::Stream(stream) => file.data_of(&stream),
                    _ => return None,
                };
                let count = base.count();
                let mut values = vec![0.; count];
                let ranges = base.ranges(8);
                let colors = (0..=most)
                    .map(|n| {
                        for (i, v) in values.iter_mut().enumerate() {
                            let b = table.get(n * count + i).copied().unwrap_or(0);
                            let [low, high] = ranges[i];
                            *v = low + f64::from(b) / 255. * (high - low);
                        }
                        base.rgb(&values)
                    })
                    .collect();
                Some(Self::Indexed {
                    colors: Arc::new(colors),
                })
            }
            "Separation" | "DeviceN" => {
                let names = at(1);
                let (count, none) = match &names {
                    Object::List(names) => (
                        names.len(),
                        names.iter().all(|n| file.get(n).name() == Some("None")),
                    ),
                    name => (1, name.name() == Some("None")),
                };
                let base = below(2)?;
                (count > 0 && count <= 32).then_some(())?;
                Some(Self::Inks {
                    count,
                    base: Box::new(base),
                    tint: Arc::new(Function::read(file, list.get(3)?)?),
                    none,
                })
            }
            "Pattern" => Some(Self::Pattern(below(1).map(Box::new))),
            _ => Self::inside(file, list.first()?, resources, depth + 1),
        }
    }
    /// How many numbers a color has.
    pub fn count(&self) -> usize {
        match self {
            Self::Gray | Self::Indexed { .. } => 1,
            Self::Rgb | Self::Lab(_) => 3,
            Self::Cmyk => 4,
            Self::Inks { count, .. } => *count,
            Self::Pattern(base) => base.as_ref().map_or(0, |b| b.count()),
        }
    }
    /// What the lowest and highest number of a picture stand for.
    pub fn ranges(&self, bits: u32) -> Vec<[f64; 2]> {
        match self {
            Self::Indexed { .. } => vec![[0., ((1u32 << bits.min(16)) - 1).into()]],
            Self::Lab(range) => {
                vec![[0., 100.], [range[0], range[1]], [range[2], range[3]]]
            }
            _ => vec![[0., 1.]; self.count()],
        }
    }
    /// The color a page begins with in this space.
    pub fn first(&self) -> Vec<f64> {
        match self {
            Self::Cmyk => vec![0., 0., 0., 1.],
            Self::Inks { count, .. } => vec![1.; *count],
            _ => vec![0.; self.count()],
        }
    }
    pub fn rgb(&self, v: &[f64]) -> Rgb {
        let at = |n: usize| v.get(n).copied().unwrap_or(0.);
        match self {
            Self::Gray => [byte(at(0)); 3],
            Self::Rgb => [byte(at(0)), byte(at(1)), byte(at(2))],
            Self::Cmyk => cmyk(at(0), at(1), at(2), at(3)),
            Self::Lab(range) => {
                let light = (at(0).clamp(0., 100.) + 16.) / 116.;
                let a = at(1).clamp(range[0], range[1]);
                let b = at(2).clamp(range[2], range[3]);
                let back = |t: f64| {
                    if t >= 6. / 29. {
                        t * t * t
                    } else {
                        108. / 841. * (t - 4. / 29.)
                    }
                };
                let x = back(light + a / 500.);
                let y = back(light);
                let z = back(light - b / 200.);
                let (x, y, z) = (x * 0.9505, y, z * 1.089);
                let curve = |v: f64| {
                    byte(if v <= 0.003_130_8 {
                        12.92 * v
                    } else {
                        1.055 * v.powf(1. / 2.4) - 0.055
                    })
                };
                [
                    curve(3.2406 * x - 1.5372 * y - 0.4986 * z),
                    curve(-0.9689 * x + 1.8758 * y + 0.0415 * z),
                    curve(0.0557 * x - 0.2040 * y + 1.0570 * z),
                ]
            }
            Self::Indexed { colors } => {
                let n = (at(0).max(0.) as usize).min(colors.len().saturating_sub(1));
                colors.get(n).copied().unwrap_or([0; 3])
            }
            Self::Inks { base, tint, .. } => base.rgb(&tint.run(v)),
            Self::Pattern(_) => [0; 3],
        }
    }
}
