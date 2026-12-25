//! The coder of VP8: reads one decision after another, each with how likely it was.

pub(super) struct Bools<'a> {
    data: &'a [u8],
    /// The next bits, from the top.
    value: u64,
    range: u32,
    /// How many of them are there.
    bits: u32,
}
impl<'a> Bools<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            value: 0,
            range: 255,
            bits: 0,
        }
    }
    #[cold]
    fn fill(&mut self) {
        while self.bits <= 56 {
            // Zeros follow the end, as in every decoder.
            if let Some((first, rest)) = self.data.split_first() {
                self.value |= u64::from(*first) << (56 - self.bits);
                self.data = rest;
            }
            self.bits += 8;
        }
    }
    /// One decision. `no` is how likely it is to be `false`, out of 256.
    #[inline]
    pub fn get(&mut self, no: u8) -> bool {
        if self.bits < 8 {
            self.fill();
        }
        let split = 1 + (((self.range - 1) * u32::from(no)) >> 8);
        let high = u64::from(split) << 56;
        let yes = self.value >= high;
        if yes {
            self.value -= high;
            self.range -= split;
        } else {
            self.range = split;
        }
        let shift = self.range.leading_zeros() - 24;
        self.range <<= shift;
        self.value <<= shift;
        self.bits -= shift;
        yes
    }
    pub fn flag(&mut self) -> bool {
        self.get(128)
    }
    pub fn number(&mut self, bits: u32) -> u32 {
        (0..bits).fold(0, |v, _| v << 1 | u32::from(self.flag()))
    }
    /// A number with its sign after it.
    pub fn signed(&mut self, bits: u32) -> i32 {
        let v = self.number(bits) as i32;
        if self.flag() { -v } else { v }
    }
    /// The same behind a flag that says whether it is there.
    pub fn maybe(&mut self, bits: u32) -> Option<i32> {
        self.flag().then(|| self.signed(bits))
    }
    /// Walks a tree. Entries above zero are the next pair, the others an answer below zero.
    pub fn tree(&mut self, tree: &[i8], odds: &[u8]) -> u8 {
        let mut at = 0;
        loop {
            let next = tree[at + usize::from(self.get(odds[at / 2]))];
            if next <= 0 {
                return next.unsigned_abs();
            }
            at = next as usize;
        }
    }
}
