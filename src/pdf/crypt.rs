//! Files with a password. The standard handler of PDF, from 40-bit RC4 to 256-bit AES.
//!
//! This reads what somebody else encrypted. Nothing is encrypted with these old methods here.
use super::file::File;
use super::object::{Dict, Id, Object};
use crate::crypto::{Sha512, sha256, sha512};

/// What a password that is too short is filled up with.
const FILL: [u8; 32] = [
    0x28, 0xbf, 0x4e, 0x5e, 0x4e, 0x75, 0x8a, 0x41, 0x64, 0x00, 0x4e, 0x56, 0xff, 0xfa, 0x01, 0x08,
    0x2e, 0x2e, 0x00, 0xb6, 0xd0, 0x68, 0x3e, 0x80, 0x2f, 0x0c, 0xa9, 0xfe, 0x64, 0x53, 0x69, 0x7a,
];

#[derive(Clone, Copy, PartialEq, Debug)]
enum Method {
    None,
    Rc4,
    Aes128,
    Aes256,
}

/// The key of an opened file.
pub(super) struct Crypt {
    key: Vec<u8>,
    texts: Method,
    streams: Method,
    /// Whether the description of the document is encrypted too.
    meta: bool,
}

pub(super) enum Refused {
    /// Another password is needed.
    Password,
    /// A method nobody but its maker knows.
    Unknown,
}

pub(super) fn md5(data: &[u8]) -> [u8; 16] {
    const TURN: [[u32; 4]; 4] = [[7, 12, 17, 22], [5, 9, 14, 20], [4, 11, 16, 23], [6, 10, 15, 21]];
    let mut state = [0x6745_2301u32, 0xefcd_ab89, 0x98ba_dcfe, 0x1032_5476];
    let mut all = data.to_vec();
    all.push(0x80);
    all.resize(all.len().next_multiple_of(64), 0);
    if all.len() - data.len() < 9 {
        all.resize(all.len() + 64, 0);
    }
    let end = all.len() - 8;
    all[end..].copy_from_slice(&(data.len() as u64 * 8).to_le_bytes());
    for block in all.chunks_exact(64) {
        let word = |i: usize| {
            u32::from_le_bytes([
                block[i * 4],
                block[i * 4 + 1],
                block[i * 4 + 2],
                block[i * 4 + 3],
            ])
        };
        let [mut a, mut b, mut c, mut d] = state;
        for i in 0..64 {
            let (f, g) = match i / 16 {
                0 => ((b & c) | (!b & d), i),
                1 => ((d & b) | (!d & c), (5 * i + 1) % 16),
                2 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), (7 * i) % 16),
            };
            let sine = (((i + 1) as f64).sin().abs() * 4_294_967_296.) as u32;
            let sum = a
                .wrapping_add(f)
                .wrapping_add(sine)
                .wrapping_add(word(g))
                .rotate_left(TURN[i / 16][i % 4]);
            (a, d, c, b) = (d, c, b, b.wrapping_add(sum));
        }
        for (s, v) in state.iter_mut().zip([a, b, c, d]) {
            *s = s.wrapping_add(v);
        }
    }
    let mut out = [0; 16];
    for (to, from) in out.chunks_exact_mut(4).zip(state) {
        to.copy_from_slice(&from.to_le_bytes());
    }
    out
}

fn rc4(key: &[u8], data: &[u8]) -> Vec<u8> {
    let mut s: [u8; 256] = std::array::from_fn(|i| i as u8);
    let mut j = 0u8;
    for i in 0..256 {
        j = j.wrapping_add(s[i]).wrapping_add(key[i % key.len()]);
        s.swap(i, j.into());
    }
    let (mut i, mut j) = (0u8, 0u8);
    data.iter()
        .map(|b| {
            i = i.wrapping_add(1);
            j = j.wrapping_add(s[usize::from(i)]);
            s.swap(i.into(), j.into());
            b ^ s[usize::from(s[usize::from(i)].wrapping_add(s[usize::from(j)]))]
        })
        .collect()
}

fn twice(b: u8) -> u8 {
    (b << 1) ^ (0x1b & 0u8.wrapping_sub(b >> 7))
}
fn times(mut a: u8, mut b: u8) -> u8 {
    let mut out = 0;
    while b != 0 {
        if b & 1 != 0 {
            out ^= a;
        }
        a = twice(a);
        b >>= 1;
    }
    out
}

/// AES with a key of 16 or 32 bytes.
struct Aes {
    rounds: Vec<[u8; 16]>,
    forward: [u8; 256],
    back: [u8; 256],
    /// Every byte times 14, 11, 13 and 9.
    apart: [[u8; 256]; 4],
}
impl Aes {
    fn new(key: &[u8]) -> Self {
        let (mut forward, mut back) = ([0u8; 256], [0u8; 256]);
        // Powers of 3 meet every byte but 0, and those of its inverse go the other way round.
        let (mut p, mut q) = (1u8, 1u8);
        loop {
            p ^= twice(p);
            q = times(q, 0xf6);
            let x = q
                ^ q.rotate_left(1)
                ^ q.rotate_left(2)
                ^ q.rotate_left(3)
                ^ q.rotate_left(4)
                ^ 0x63;
            forward[usize::from(p)] = x;
            if p == 1 {
                break;
            }
        }
        forward[0] = 0x63;
        for (i, v) in forward.iter().enumerate() {
            back[usize::from(*v)] = i as u8;
        }
        let words = key.len() / 4;
        let mut w: Vec<[u8; 4]> = key
            .chunks_exact(4)
            .map(|c| [c[0], c[1], c[2], c[3]])
            .collect();
        let mut round = 1u8;
        for i in words..4 * (words + 7) {
            let mut t = w[i - 1];
            if i % words == 0 {
                t = [t[1], t[2], t[3], t[0]].map(|b| forward[usize::from(b)]);
                t[0] ^= round;
                round = twice(round);
            } else if words > 6 && i % words == 4 {
                t = t.map(|b| forward[usize::from(b)]);
            }
            let old = w[i - words];
            w.push(std::array::from_fn(|n| old[n] ^ t[n]));
        }
        let rounds = w
            .chunks_exact(4)
            .map(|c| std::array::from_fn(|n| c[n / 4][n % 4]))
            .collect();
        Self {
            rounds,
            forward,
            back,
            apart: [14, 11, 13, 9].map(|by| std::array::from_fn(|b| times(b as u8, by))),
        }
    }
    /// Mixes each column. `by(n, b)` is the byte times the number in place `n`.
    fn mix(s: &mut [u8; 16], by: impl Fn(usize, u8) -> u8) {
        for col in s.chunks_exact_mut(4) {
            let old = [col[0], col[1], col[2], col[3]];
            for (row, to) in col.iter_mut().enumerate() {
                *to = (0..4).fold(0, |sum, n| sum ^ by((n + 4 - row) % 4, old[n]));
            }
        }
    }
    fn add(s: &mut [u8; 16], with: &[u8; 16]) {
        s.iter_mut().zip(with).for_each(|(a, b)| *a ^= b);
    }
    fn encrypt(&self, block: &mut [u8; 16]) {
        let last = self.rounds.len() - 1;
        Self::add(block, &self.rounds[0]);
        for (n, round) in self.rounds.iter().enumerate().skip(1) {
            let t = block.map(|b| self.forward[usize::from(b)]);
            *block = std::array::from_fn(|i| t[(i + 4 * (i % 4)) % 16]);
            if n != last {
                Self::mix(block, |n, b| match n {
                    0 => twice(b),
                    1 => twice(b) ^ b,
                    _ => b,
                });
            }
            Self::add(block, round);
        }
    }
    fn decrypt(&self, block: &mut [u8; 16]) {
        let last = self.rounds.len() - 1;
        for (n, round) in self.rounds.iter().enumerate().skip(1).rev() {
            Self::add(block, round);
            if n != last {
                Self::mix(block, |n, b| self.apart[n][usize::from(b)]);
            }
            let t = *block;
            for (i, b) in t.iter().enumerate() {
                block[(i + 4 * (i % 4)) % 16] = self.back[usize::from(*b)];
            }
        }
        Self::add(block, &self.rounds[0]);
    }
    /// Chained blocks. An unfinished one at the end is left out.
    fn open(&self, start: &[u8; 16], data: &[u8]) -> Vec<u8> {
        let mut before = *start;
        let mut out = Vec::with_capacity(data.len());
        for block in data.chunks_exact(16) {
            let mut b: [u8; 16] = std::array::from_fn(|i| block[i]);
            let next = b;
            self.decrypt(&mut b);
            Self::add(&mut b, &before);
            out.extend_from_slice(&b);
            before = next;
        }
        out
    }
    fn seal(&self, start: &[u8], data: &[u8]) -> Vec<u8> {
        let mut before: [u8; 16] = std::array::from_fn(|i| start[i]);
        let mut out = Vec::with_capacity(data.len());
        for block in data.chunks_exact(16) {
            Self::add(&mut before, &std::array::from_fn(|i| block[i]));
            self.encrypt(&mut before);
            out.extend_from_slice(&before);
        }
        out
    }
}

/// Encrypted bytes with their start in front and their fill behind.
fn aes(key: &[u8], data: &[u8]) -> Vec<u8> {
    let Some((start, rest)) = data.split_first_chunk::<16>() else {
        return Vec::new();
    };
    let mut out = Aes::new(key).open(start, rest);
    let fill = usize::from(out.last().copied().unwrap_or(0));
    if (1..=16).contains(&fill) && fill <= out.len() {
        out.truncate(out.len() - fill);
    }
    out
}

/// The hash of files from 2010 on. `more` is the owner's entry when it is about them.
fn hash(edition: i64, password: &[u8], salt: &[u8], more: &[u8]) -> Vec<u8> {
    let mut k = sha256(&[password, salt, more].concat()).to_vec();
    if edition < 6 {
        return k;
    }
    let mut round = 0;
    loop {
        let one = [password, &k, more].concat();
        let many = one.repeat(64);
        let e = Aes::new(&k[..16]).seal(&k[16..32], &many);
        k = match e[..16].iter().map(|b| u32::from(*b)).sum::<u32>() % 3 {
            0 => sha256(&e).to_vec(),
            1 => {
                let mut h = Sha512::short();
                h.update(&e);
                h.finalize()[..48].to_vec()
            }
            _ => sha512(&e).to_vec(),
        };
        round += 1;
        if round >= 64 && e.last().is_some_and(|b| u32::from(*b) <= round - 32) {
            k.truncate(32);
            return k;
        }
    }
}

struct Lock<'a> {
    edition: i64,
    bytes: usize,
    owner: &'a [u8],
    user: &'a [u8],
    rights: i64,
    file: &'a [u8],
    meta: bool,
}
impl Lock<'_> {
    fn filled(password: &[u8]) -> [u8; 32] {
        let len = password.len().min(32);
        std::array::from_fn(|i| if i < len { password[i] } else { FILL[i - len] })
    }
    fn old_key(&self, filled: &[u8; 32]) -> Vec<u8> {
        let mut all = filled.to_vec();
        all.extend_from_slice(self.owner.get(..32).unwrap_or(self.owner));
        all.extend_from_slice(&(self.rights as u32).to_le_bytes());
        all.extend_from_slice(self.file);
        if self.edition >= 4 && !self.meta {
            all.extend_from_slice(&[255; 4]);
        }
        let mut key = md5(&all);
        if self.edition >= 3 {
            for _ in 0..50 {
                key = md5(&key[..self.bytes]);
            }
        }
        key[..self.bytes].to_vec()
    }
    fn old_user(&self, filled: &[u8; 32]) -> Option<Vec<u8>> {
        let key = self.old_key(filled);
        let right = if self.edition < 3 {
            rc4(&key, &FILL) == self.user.get(..32)?
        } else {
            let mut out = md5(&[&FILL[..], self.file].concat()).to_vec();
            for n in 0..20u8 {
                let key: Vec<u8> = key.iter().map(|b| b ^ n).collect();
                out = rc4(&key, &out);
            }
            out == self.user.get(..16)?
        };
        right.then_some(key)
    }
    fn old(&self, password: &[u8]) -> Option<Vec<u8>> {
        let filled = Self::filled(password);
        if let Some(key) = self.old_user(&filled) {
            return Some(key);
        }
        // The owner's password hides the other one.
        let mut key = md5(&filled);
        if self.edition >= 3 {
            for _ in 0..50 {
                key = md5(&key);
            }
        }
        let key = &key[..self.bytes];
        let mut out = self.owner.get(..32)?.to_vec();
        if self.edition < 3 {
            out = rc4(key, &out);
        } else {
            for n in (0..20u8).rev() {
                let key: Vec<u8> = key.iter().map(|b| b ^ n).collect();
                out = rc4(&key, &out);
            }
        }
        self.old_user(&out.try_into().ok()?)
    }
    fn newest(&self, password: &[u8], for_user: &[u8], for_owner: &[u8]) -> Option<Vec<u8>> {
        let password = &password[..password.len().min(127)];
        let (user, owner) = (self.user.get(..48)?, self.owner.get(..48)?);
        let (key, sealed) = if hash(self.edition, password, &user[32..40], &[]) == user[..32] {
            (
                hash(self.edition, password, &user[40..48], &[]),
                for_user,
            )
        } else if hash(self.edition, password, &owner[32..40], user) == owner[..32] {
            (
                hash(self.edition, password, &owner[40..48], user),
                for_owner,
            )
        } else {
            return None;
        };
        Some(Aes::new(&key).open(&[0; 16], sealed.get(..32)?))
    }
}

impl Crypt {
    /// Finds the key with a password. Many files are encrypted with an empty one.
    pub fn open(file: &File, lock: &Dict, password: &str) -> Result<Self, Refused> {
        let get = |key: &str| file.get(lock.raw(key));
        let whole = |key: &str| get(key).int();
        let version = whole("V").unwrap_or(0);
        let edition = whole("R").unwrap_or(0);
        if get("Filter").name() != Some("Standard") || !matches!(version, 1..=5) {
            return Err(Refused::Unknown);
        }
        let filters = get("CF");
        let method = |key: &str| -> Result<Method, Refused> {
            let name = get(key);
            let name = name.name().unwrap_or("Identity");
            if name == "Identity" {
                return Ok(Method::None);
            }
            let filter = filters.dict().map(|d| file.get(d.raw(name)));
            let method = filter
                .as_ref()
                .and_then(Object::dict)
                .map(|d| file.get(d.raw("CFM")));
            match method.as_ref().and_then(Object::name) {
                Some("None") => Ok(Method::None),
                Some("V2") => Ok(Method::Rc4),
                Some("AESV2") => Ok(Method::Aes128),
                Some("AESV3") => Ok(Method::Aes256),
                _ => Err(Refused::Unknown),
            }
        };
        let (texts, streams) = match version {
            4 | 5 => (method("StrF")?, method("StmF")?),
            _ => (Method::Rc4, Method::Rc4),
        };
        let bytes = match version {
            1 => 5,
            4 => 16,
            _ => (whole("Length").unwrap_or(40).clamp(40, 128) / 8) as usize,
        };
        let text = |key: &str| get(key).text().unwrap_or_default().to_vec();
        let (owner, user) = (text("O"), text("U"));
        let ids = file.get(file.trailer().raw("ID"));
        let first = ids.list().and_then(|l| l.first()).map(|id| file.get(id));
        let first = first.as_ref().and_then(Object::text).unwrap_or_default();
        let meta = !matches!(get("EncryptMetadata"), Object::Bool(false));
        let lock = Lock {
            edition,
            bytes,
            owner: &owner,
            user: &user,
            rights: whole("P").unwrap_or(0),
            file: first,
            meta,
        };
        // Old files wrote passwords in Latin letters of one byte.
        let latin: Option<Vec<u8>> = password
            .chars()
            .map(|c| u8::try_from(u32::from(c)).ok())
            .collect();
        let key = if version == 5 {
            lock.newest(password.as_bytes(), &text("UE"), &text("OE"))
        } else {
            latin
                .and_then(|p| lock.old(&p))
                .or_else(|| lock.old(password.as_bytes()))
        };
        Ok(Self {
            key: key.ok_or(Refused::Password)?,
            texts,
            streams,
            meta,
        })
    }
    fn decrypt(&self, method: Method, (number, edition): Id, data: &[u8]) -> Vec<u8> {
        if method == Method::None {
            return data.to_vec();
        }
        if method == Method::Aes256 {
            return aes(&self.key, data);
        }
        let mut key = self.key.clone();
        key.extend_from_slice(&number.to_le_bytes()[..3]);
        key.extend_from_slice(&edition.to_le_bytes());
        if method == Method::Aes128 {
            key.extend_from_slice(b"sAlT");
        }
        let hash = md5(&key);
        let key = &hash[..(self.key.len() + 5).min(16)];
        match method {
            Method::Aes128 => aes(&hash, data),
            _ => rc4(key, data),
        }
    }
    pub fn text(&self, id: Id, data: &[u8]) -> Vec<u8> {
        self.decrypt(self.texts, id, data)
    }
    pub fn stream(&self, id: Id, dict: &Dict, data: &[u8]) -> Vec<u8> {
        let kind = dict.raw("Type").name();
        if kind == Some("XRef") || (kind == Some("Metadata") && !self.meta) {
            return data.to_vec();
        }
        self.decrypt(self.streams, id, data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ciphers_and_hashes_give_the_published_answers() {
        let hex = |b: &[u8]| crate::crypto::hex_encode(b);
        assert_eq!(hex(&md5(b"")), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(
            hex(&md5(&b"1234567890".repeat(8))),
            "57edf4a22be3c955ac49da2e2107b67a"
        );
        assert_eq!(hex(&rc4(b"Key", b"Plaintext")), "bbf316e8d940af0ad3");
        let mut sha = Sha512::short();
        sha.update(b"abc");
        assert!(hex(&sha.finalize()[..48]).starts_with("cb00753f45a35e8bb5a03d699ac65007"));
        // FIPS 197, appendix C.
        let plain: [u8; 16] = std::array::from_fn(|i| i as u8 * 17);
        for (len, sealed) in [
            (16, "69c4e0d86a7b0430d8cdb78070b4c55a"),
            (32, "8ea2b7ca516745bfeafc49904b496089"),
        ] {
            let key: Vec<u8> = (0..len).collect();
            let aes = Aes::new(&key);
            let mut block = plain;
            aes.encrypt(&mut block);
            assert_eq!(hex(&block), sealed);
            aes.decrypt(&mut block);
            assert_eq!(block, plain);
        }
    }
}
