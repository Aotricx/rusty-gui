//! Reads single bits, the highest of a byte first. Past the end there are only zeros, and
//! [`Bits::over`] tells.
pub(super) struct Bits<'a> {
    bytes: &'a [u8],
    at: usize,
}
impl<'a> Bits<'a> {
    pub fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, at: 0 }
    }
    pub fn bit(&mut self) -> bool {
        let byte = self.bytes.get(self.at / 8).copied().unwrap_or(0);
        let bit = byte >> (7 - self.at % 8) & 1;
        self.at += 1;
        bit == 1
    }
    /// The next `n` bits, 32 at most.
    pub fn take(&mut self, n: u32) -> u32 {
        (0..n).fold(0, |v, _| v << 1 | u32::from(self.bit()))
    }
    pub fn skip(&mut self, n: usize) {
        self.at += n;
    }
    pub fn at(&self) -> usize {
        self.at
    }
    pub fn go_to(&mut self, at: usize) {
        self.at = at;
    }
    pub fn left(&self) -> usize {
        (self.bytes.len() * 8).saturating_sub(self.at)
    }
    pub fn over(&self) -> bool {
        self.at > self.bytes.len() * 8
    }
    /// A number of the Exp-Golomb code of H.264.
    pub fn golomb(&mut self) -> u32 {
        let mut zeros = 0;
        while !self.bit() {
            zeros += 1;
            if zeros > 31 || self.over() {
                return 0;
            }
        }
        // `zeros` is 31 at most.
        (1 << zeros) - 1 + self.take(zeros)
    }
    /// The same with a sign.
    pub fn signed(&mut self) -> i32 {
        let v = self.golomb();
        let half = v.div_ceil(2) as i32;
        if v % 2 == 1 { half } else { -half }
    }
}
