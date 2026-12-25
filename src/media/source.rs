//! Reads an outside file from front to back. No size in it is believed before it is checked.
use super::{Input, MediaError};
use std::io::{BufReader, Read, SeekFrom};

/// The largest single picture or packet.
const MOST: u64 = 256 << 20;

pub(super) struct Source<'a> {
    from: BufReader<&'a mut dyn Input>,
    at: u64,
    len: u64,
    /// Hears how far it is, from 0 to 1, and answers whether to go on.
    tell: &'a dyn Fn(f32) -> bool,
}
impl<'a> Source<'a> {
    pub fn new(from: &'a mut dyn Input, tell: &'a dyn Fn(f32) -> bool) -> Result<Self, MediaError> {
        let len = from.seek(SeekFrom::End(0))?;
        from.seek(SeekFrom::Start(0))?;
        let from = BufReader::with_capacity(1 << 18, from);
        Ok(Self {
            from,
            at: 0,
            len,
            tell,
        })
    }
    pub fn at(&self) -> u64 {
        self.at
    }
    pub fn left(&self) -> u64 {
        self.len - self.at
    }
    pub fn go_on(&self) -> Result<(), MediaError> {
        if (self.tell)(self.at as f32 / self.len.max(1) as f32) {
            Ok(())
        } else {
            Err(MediaError::Stopped)
        }
    }
    /// The next `n` bytes, into `into`.
    pub fn read(&mut self, n: u64, into: &mut Vec<u8>) -> Result<(), MediaError> {
        into.clear();
        if n > self.left() || n > MOST {
            return Err(MediaError::Damaged);
        }
        let got = (&mut self.from).take(n).read_to_end(into)? as u64;
        self.at += got;
        if got < n {
            return Err(MediaError::Damaged);
        }
        Ok(())
    }
    pub fn bytes(&mut self, n: u64) -> Result<Vec<u8>, MediaError> {
        let mut out = Vec::new();
        self.read(n, &mut out)?;
        Ok(out)
    }
    pub fn array<const N: usize>(&mut self) -> Result<[u8; N], MediaError> {
        let mut out = [0; N];
        if N as u64 > self.left() {
            return Err(MediaError::Damaged);
        }
        self.from.read_exact(&mut out)?;
        self.at += N as u64;
        Ok(out)
    }
    /// Up to `into.len()` bytes; 0 at the end.
    pub fn some(&mut self, into: &mut [u8]) -> Result<usize, MediaError> {
        let got = self.from.read(into)?;
        self.at += got as u64;
        Ok(got)
    }
    pub fn go_to(&mut self, at: u64) -> Result<(), MediaError> {
        if at > self.len {
            return Err(MediaError::Damaged);
        }
        // Both are positions in a file, which fit.
        self.from.seek_relative(at as i64 - self.at as i64)?;
        self.at = at;
        Ok(())
    }
    pub fn skip(&mut self, n: u64) -> Result<(), MediaError> {
        self.go_to(self.at.saturating_add(n))
    }
}
