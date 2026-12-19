use sift_core::hash::ContentHash;
use sift_core::num::{far, wide};
use sift_core::wire::Damaged;

const BITS_PER_PATH: u64 = 10;
const PROBES: u64 = 7;
const WORD_BITS: u64 = 64;

pub struct Probe {
    low: u64,
    step: u64,
}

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
        Self { low, step: high | 1 }
    }
}

pub struct Sifting {
    words: Vec<u64>,
}

impl Sifting {
    #[must_use]
    pub fn new(entries: u64) -> Self {
        let bits = entries.saturating_mul(BITS_PER_PATH);
        Self { words: vec![0; far(bits.div_ceil(WORD_BITS).max(1))] }
    }

    pub fn add(&mut self, probe: &Probe) {
        for bit in places(probe, bits_of(&self.words)) {
            let Some(word) = self.words.get_mut(far(bit / WORD_BITS)) else { continue };
            *word |= 1 << (bit % WORD_BITS);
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
        places(probe, bits_of(&self.words))
            .all(|bit| self.words.get(far(bit / WORD_BITS)).is_some_and(|word| word >> (bit % WORD_BITS) & 1 == 1))
    }
}

fn bits_of(words: &[u64]) -> u64 {
    wide(words.len()).saturating_mul(WORD_BITS)
}

fn places(probe: &Probe, bits: u64) -> impl Iterator<Item = u64> + '_ {
    (0..PROBES).map(move |number| {
        probe.low.wrapping_add(number.wrapping_mul(probe.step)).checked_rem(bits).unwrap_or_default()
    })
}
