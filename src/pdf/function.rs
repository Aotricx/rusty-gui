//! Functions a file brings along: for gradients, colors and masks.
use super::file::File;
use super::object::{Dict, Lexer, Object, Token};

/// Functions inside functions.
const MAX_DEPTH: usize = 8;
/// Numbers of a table, inputs and outputs, and steps of a program.
const MAX_SAMPLES: usize = 1 << 22;
const MAX_VALUES: usize = 32;
const MAX_STEPS: usize = 100_000;

#[derive(Debug)]
pub(super) enum Function {
    Same,
    Table {
        domain: Vec<[f64; 2]>,
        range: Vec<[f64; 2]>,
        size: Vec<usize>,
        encode: Vec<[f64; 2]>,
        samples: Vec<f32>,
    },
    Power {
        domain: Vec<[f64; 2]>,
        range: Vec<[f64; 2]>,
        from: Vec<f64>,
        to: Vec<f64>,
        power: f64,
    },
    Pieces {
        domain: [f64; 2],
        range: Vec<[f64; 2]>,
        parts: Vec<Function>,
        bounds: Vec<f64>,
        encode: Vec<[f64; 2]>,
    },
    Program {
        domain: Vec<[f64; 2]>,
        range: Vec<[f64; 2]>,
        steps: Vec<Step>,
    },
    /// One function for each output.
    Each(Vec<Function>),
}

#[derive(Debug)]
pub(super) enum Step {
    Number(f64),
    Word(Word),
    If(Vec<Step>),
    IfElse(Vec<Step>, Vec<Step>),
}
macro_rules! words {
    ($($name:ident $word:literal)*) => {
        #[derive(Clone, Copy, Debug)]
        pub(super) enum Word { $($name),* }
        impl Word {
            fn of(word: &[u8]) -> Option<Self> {
                match std::str::from_utf8(word).ok()? { $($word => Some(Self::$name),)* _ => None }
            }
        }
    };
}
words! {
    Abs "abs" Add "add" Atan "atan" Ceiling "ceiling" Cos "cos" Cvi "cvi" Cvr "cvr" Div "div"
    Exp "exp" Floor "floor" Idiv "idiv" Ln "ln" Log "log" Mod "mod" Mul "mul" Neg "neg"
    Round "round" Sin "sin" Sqrt "sqrt" Sub "sub" Truncate "truncate" And "and"
    Bitshift "bitshift" Eq "eq" Ge "ge" Gt "gt" Le "le" Lt "lt" Ne "ne" Not "not" Or "or"
    Xor "xor" Copy "copy" Dup "dup" Exch "exch" Index "index" Pop "pop" Roll "roll"
}

pub(super) fn pairs(file: &File, dict: &Dict, key: &str) -> Vec<[f64; 2]> {
    numbers(file, dict, key)
        .chunks_exact(2)
        .map(|c| [c[0], c[1]])
        .collect()
}
pub(super) fn numbers(file: &File, dict: &Dict, key: &str) -> Vec<f64> {
    let list = file.entry(dict, key);
    let list = list.list().unwrap_or_default().iter();
    list.map(|v| file.get(v).number().unwrap_or(0.)).collect()
}
fn hold(v: f64, [low, high]: [f64; 2]) -> f64 {
    v.min(high).max(low)
}
fn between(v: f64, [a, b]: [f64; 2], [c, d]: [f64; 2]) -> f64 {
    if a == b {
        c
    } else {
        c + (v - a) * (d - c) / (b - a)
    }
}

impl Function {
    pub fn read(file: &File, object: &Object) -> Option<Self> {
        Self::inside(file, object, 0)
    }
    fn inside(file: &File, object: &Object, depth: usize) -> Option<Self> {
        if depth > MAX_DEPTH {
            return None;
        }
        let object = file.get(object);
        if object.name() == Some("Identity") {
            return Some(Self::Same);
        }
        if let Some(list) = object.list() {
            let parts = list.iter().take(MAX_VALUES);
            return parts
                .map(|f| Self::inside(file, f, depth + 1))
                .collect::<Option<_>>()
                .map(Self::Each);
        }
        let dict = object.dict()?;
        let domain = pairs(file, dict, "Domain");
        let range = pairs(file, dict, "Range");
        if domain.is_empty() || domain.len() > MAX_VALUES || range.len() > MAX_VALUES {
            return None;
        }
        match file.entry(dict, "FunctionType").int()? {
            0 => {
                let size: Vec<usize> = numbers(file, dict, "Size")
                    .iter()
                    .map(|v| (*v as usize).max(1))
                    .collect();
                let bits = file.entry(dict, "BitsPerSample").int()? as u32;
                if size.len() != domain.len()
                    || size.len() > 8
                    || range.is_empty()
                    || !matches!(bits, 1 | 2 | 4 | 8 | 12 | 16 | 24 | 32)
                {
                    return None;
                }
                let count = size
                    .iter()
                    .try_fold(range.len(), |n, s| n.checked_mul(*s))
                    .filter(|n| *n <= MAX_SAMPLES)?;
                let mut encode = pairs(file, dict, "Encode");
                if encode.len() != size.len() {
                    encode = size.iter().map(|s| [0., (*s - 1) as f64]).collect();
                }
                let mut decode = pairs(file, dict, "Decode");
                if decode.len() != range.len() {
                    decode.clone_from(&range);
                }
                let data = file.data_of(object.stream()?);
                let most = ((1u64 << bits) - 1) as f64;
                let mut read = Bits::new(&data);
                let samples = (0..count)
                    .map(|n| {
                        let v = f64::from(read.take(bits));
                        between(v, [0., most], decode[n % decode.len()]) as f32
                    })
                    .collect();
                Some(Self::Table {
                    domain,
                    range,
                    size,
                    encode,
                    samples,
                })
            }
            2 => {
                let or = |key: &str, otherwise: f64| {
                    let v = numbers(file, dict, key);
                    if v.is_empty() { vec![otherwise] } else { v }
                };
                let (from, to) = (or("C0", 0.), or("C1", 1.));
                (from.len() == to.len() && from.len() <= MAX_VALUES).then_some(())?;
                Some(Self::Power {
                    domain,
                    range,
                    from,
                    to,
                    power: file.entry(dict, "N").number()?,
                })
            }
            3 => {
                let list = file.entry(dict, "Functions");
                let list = list.list()?;
                let parts = list
                    .iter()
                    .map(|f| Self::inside(file, f, depth + 1))
                    .collect::<Option<Vec<_>>>()?;
                let bounds = numbers(file, dict, "Bounds");
                let encode = pairs(file, dict, "Encode");
                let whole = !parts.is_empty()
                    && bounds.len() + 1 == parts.len()
                    && encode.len() >= parts.len();
                whole.then_some(Self::Pieces {
                    domain: domain[0],
                    range,
                    parts,
                    bounds,
                    encode,
                })
            }
            4 => {
                let data = file.data_of(object.stream()?);
                let mut lexer = Lexer::new(&data, 0);
                lexer.takes(b"{").then_some(())?;
                let steps = program(&mut lexer, 0)?;
                (!range.is_empty()).then_some(Self::Program {
                    domain,
                    range,
                    steps,
                })
            }
            _ => None,
        }
    }

    pub fn run(&self, input: &[f64]) -> Vec<f64> {
        let within = |mut out: Vec<f64>, range: &[[f64; 2]]| {
            for (v, r) in out.iter_mut().zip(range) {
                *v = hold(*v, *r);
            }
            out
        };
        let one = input.first().copied().unwrap_or(0.);
        match self {
            Self::Same => input.to_vec(),
            Self::Each(parts) => parts.iter().flat_map(|f| f.run(input)).collect(),
            Self::Power {
                domain,
                range,
                from,
                to,
                power,
            } => {
                let x = hold(one, domain[0]);
                let x = if *power == 1. { x } else { x.powf(*power) };
                let out = from.iter().zip(to).map(|(a, b)| a + x * (b - a));
                within(out.collect(), range)
            }
            Self::Pieces {
                domain,
                range,
                parts,
                bounds,
                encode,
            } => {
                let x = hold(one, *domain);
                let n = bounds.iter().take_while(|b| x >= **b).count();
                let low = if n == 0 { domain[0] } else { bounds[n - 1] };
                let high = bounds.get(n).copied().unwrap_or(domain[1]);
                let out = parts[n].run(&[between(x, [low, high], encode[n])]);
                within(out, range)
            }
            Self::Table {
                domain,
                range,
                size,
                encode,
                samples,
            } => {
                // Between the two samples of each input, that is the corners of a box.
                let mut corners = vec![(0usize, 1f64)];
                let mut step = 1;
                for (n, count) in size.iter().enumerate() {
                    let x = hold(input.get(n).copied().unwrap_or(0.), domain[n]);
                    let top = (count - 1) as f64;
                    let at = hold(between(x, domain[n], encode[n]), [0., top]);
                    let (low, part) = (at.floor() as usize, at.fract());
                    let mut next = Vec::with_capacity(corners.len() * 2);
                    for (place, much) in corners {
                        next.push((place + low * step, much * (1. - part)));
                        if part > 0. {
                            next.push((place + (low + 1).min(count - 1) * step, much * part));
                        }
                    }
                    corners = next;
                    step *= count;
                }
                let many = range.len();
                let out = (0..many).map(|n| {
                    let parts = corners.iter();
                    parts
                        .map(|(at, much)| f64::from(samples[at * many + n]) * much)
                        .sum()
                });
                within(out.collect(), range)
            }
            Self::Program {
                domain,
                range,
                steps,
            } => {
                let mut stack: Vec<f64> = input
                    .iter()
                    .zip(domain)
                    .map(|(v, d)| hold(*v, *d))
                    .collect();
                let mut left = MAX_STEPS;
                let _ = run(steps, &mut stack, &mut left);
                let extra = stack.len().saturating_sub(range.len());
                let mut out = stack.split_off(extra);
                out.resize(range.len(), 0.);
                within(out, range)
            }
        }
    }
}

fn program(lexer: &mut Lexer<'_>, depth: usize) -> Option<Vec<Step>> {
    if depth > 32 {
        return None;
    }
    let mut out = Vec::new();
    let mut blocks = Vec::new();
    loop {
        match lexer.next(false)? {
            Token::Value(Object::Bool(b)) => out.push(Step::Number(f64::from(u8::from(b)))),
            Token::Value(v) => out.push(Step::Number(v.number()?)),
            Token::Word(b"{") => blocks.push(program(lexer, depth + 1)?),
            Token::Word(b"}") => return Some(out),
            Token::Word(b"if") => out.push(Step::If(blocks.pop()?)),
            Token::Word(b"ifelse") => {
                let no = blocks.pop()?;
                out.push(Step::IfElse(blocks.pop()?, no));
            }
            Token::Word(word) => out.push(Step::Word(Word::of(word)?)),
        }
    }
}

fn run(steps: &[Step], s: &mut Vec<f64>, left: &mut usize) -> Option<()> {
    for step in steps {
        *left = left.checked_sub(1)?;
        match step {
            Step::Number(v) => {
                (s.len() < 1000).then_some(())?;
                s.push(*v);
            }
            Step::If(yes) => {
                if s.pop()? != 0. {
                    run(yes, s, left)?;
                }
            }
            Step::IfElse(yes, no) => {
                let which = if s.pop()? != 0. { yes } else { no };
                run(which, s, left)?;
            }
            Step::Word(word) => work(*word, s)?,
        }
    }
    Some(())
}

fn work(word: Word, s: &mut Vec<f64>) -> Option<()> {
    use Word::*;
    let truth = |b: bool| f64::from(u8::from(b));
    let v = s.pop()?;
    let out = match word {
        Pop => return Some(()),
        Dup => {
            s.push(v);
            v
        }
        Copy => {
            let from = s.len().checked_sub(v as usize)?;
            (s.len() < 1000).then_some(())?;
            s.extend_from_within(from..);
            return Some(());
        }
        Index => *s.get(s.len().checked_sub(1 + v.max(0.) as usize)?)?,
        Roll => {
            let count = s.pop()?.max(0.) as usize;
            let from = s.len().checked_sub(count)?;
            if count > 0 {
                s[from..].rotate_right((v as i64).rem_euclid(count as i64) as usize);
            }
            return Some(());
        }
        Abs => v.abs(),
        Ceiling => v.ceil(),
        Floor => v.floor(),
        Round => (v + 0.5).floor(),
        Truncate | Cvi => v.trunc(),
        Cvr => v,
        Neg => -v,
        Sqrt => v.max(0.).sqrt(),
        Sin => v.to_radians().sin(),
        Cos => v.to_radians().cos(),
        Ln => v.ln(),
        Log => v.log10(),
        // The same word turns the truth and the bits of a number. A program that has a truth
        // here made it by comparing.
        Not => {
            if v == 0. || v == 1. {
                truth(v == 0.)
            } else {
                !(v as i64) as f64
            }
        }
        _ => {
            let a = s.pop()?;
            match word {
                Exch => {
                    s.push(v);
                    a
                }
                Add => a + v,
                Sub => a - v,
                Mul => a * v,
                Div => a / v,
                Idiv => (a as i64).checked_div(v as i64)? as f64,
                Mod => (a as i64).checked_rem(v as i64)? as f64,
                Exp => a.powf(v),
                Atan => a.atan2(v).to_degrees().rem_euclid(360.),
                And => (a as i64 & v as i64) as f64,
                Or => (a as i64 | v as i64) as f64,
                Xor => (a as i64 ^ v as i64) as f64,
                Bitshift => {
                    let by = (v.abs() as u32).min(63);
                    let a = a as i64;
                    (if v >= 0. { a << by } else { a >> by }) as f64
                }
                Eq => truth(a == v),
                Ne => truth(a != v),
                Gt => truth(a > v),
                Ge => truth(a >= v),
                Lt => truth(a < v),
                Le => truth(a <= v),
                _ => return None,
            }
        }
    };
    s.push(if out.is_finite() { out } else { 0. });
    Some(())
}

/// Numbers of any width, the first bit first. Zeros follow the end.
pub(super) struct Bits<'a> {
    data: &'a [u8],
    at: usize,
}
impl<'a> Bits<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self { data, at: 0 }
    }
    pub fn take(&mut self, count: u32) -> u32 {
        if count == 8 && self.at % 8 == 0 {
            self.at += 8;
            return u32::from(self.data.get(self.at / 8 - 1).copied().unwrap_or(0));
        }
        let mut v = 0u64;
        let mut need = count as usize;
        while need > 0 {
            let byte = self.data.get(self.at / 8).copied().unwrap_or(0);
            let have = 8 - self.at % 8;
            let take = have.min(need);
            let part = (byte >> (have - take)) & (0xffu16 >> (8 - take)) as u8;
            v = v << take | u64::from(part);
            self.at += take;
            need -= take;
        }
        v as u32
    }
    /// To the beginning of the next byte.
    pub fn align(&mut self) {
        self.at = self.at.next_multiple_of(8);
    }
    pub fn is_done(&self) -> bool {
        self.at / 8 >= self.data.len()
    }
}
