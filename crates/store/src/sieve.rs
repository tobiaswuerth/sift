use sift_core::hash::ContentHash;
use sift_core::num::{far, wide};
use sift_core::wire::Damaged;

const BITS_PER_PATH: u64 = 10;
const PROBES: u64 = 7;

pub struct Probe(u64, u64);

impl Probe {
    #[must_use]
    pub fn of(path: &str) -> Self {
        Self::hashed(&ContentHash::of(path.as_bytes()))
    }

    #[must_use]
    pub fn hashed(hash: &ContentHash) -> Self {
        let short = hash.short();
        let (low, high) = (u64::try_from(short & u128::from(u64::MAX)), u64::try_from(short >> 64));
        Self::halves(low.unwrap_or_default(), high.unwrap_or_default())
    }

    #[must_use]
    pub const fn halves(low: u64, high: u64) -> Self {
        Self(low, high | 1)
    }
}

pub struct Sifting {
    words: Vec<u64>,
}

impl Sifting {
    #[must_use]
    pub fn new(entries: u64) -> Self {
        Self { words: vec![0; far((entries * BITS_PER_PATH).div_ceil(64).max(1))] }
    }

    pub fn add(&mut self, probe: &Probe) {
        let sieve_bits = wide(self.words.len()) * 64;
        for bit in places(probe, sieve_bits) {
            self.words.get_mut(far(bit / 64)).into_iter().for_each(|word| *word |= 1 << (bit % 64));
        }
    }

    #[must_use]
    pub fn finish(self) -> Vec<u8> {
        self.words.iter().flat_map(|word| word.to_le_bytes()).collect()
    }
}

pub struct Sieve {
    words: Vec<u64>,
}

impl Sieve {
    #[must_use]
    pub fn built<'a>(paths: impl ExactSizeIterator<Item = &'a str>) -> Vec<u8> {
        let mut sifting = Sifting::new(wide(paths.len()));
        paths.for_each(|path| sifting.add(&Probe::of(path)));
        sifting.finish()
    }

    pub fn read(bytes: &[u8]) -> Result<Self, Damaged> {
        let (words, rest) = bytes.as_chunks::<8>();
        if words.is_empty() || !rest.is_empty() {
            return Err(Damaged);
        }
        Ok(Self { words: words.iter().map(|word| u64::from_le_bytes(*word)).collect() })
    }

    #[must_use]
    pub fn maybe(&self, probe: &Probe) -> bool {
        let sieve_bits = wide(self.words.len()) * 64;
        places(probe, sieve_bits)
            .all(|bit| self.words.get(far(bit / 64)).is_some_and(|word| word >> (bit % 64) & 1 == 1))
    }
}

fn places(probe: &Probe, bits: u64) -> impl Iterator<Item = u64> + '_ {
    (0..PROBES).map(move |probe_number| probe.0.wrapping_add(probe_number.wrapping_mul(probe.1)) % bits)
}
