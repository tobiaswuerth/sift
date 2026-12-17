use sift_core::hash::ContentHash;
use sift_core::num::{far, wide};
use sift_core::wire::Damaged;

const BITS_PER_PATH: u64 = 10;
const PROBES: u64 = 7;

/// Where a path falls in every sieve: two hashes of it, from which each sieve derives its probes.
pub struct Probe(u64, u64);

impl Probe {
    #[must_use]
    pub fn of(path: &str) -> Self {
        let short = ContentHash::of(path.as_bytes()).short();
        let (low, high) = (u64::try_from(short & u128::from(u64::MAX)), u64::try_from(short >> 64));
        Self(low.unwrap_or_default(), high.unwrap_or_default() | 1)
    }
}

/// A Bloom filter over the paths of a catalog file: "maybe" for every path it holds, "no" for most others, so a
/// lookup reads a block only of the files that may hold the path.
pub struct Sieve {
    words: Vec<u64>,
}

impl Sieve {
    #[must_use]
    pub fn built<'a>(paths: impl ExactSizeIterator<Item = &'a str>) -> Vec<u8> {
        let mut words = vec![0_u64; far((wide(paths.len()) * BITS_PER_PATH).div_ceil(64).max(1))];
        let sieve_bits = wide(words.len()) * 64;
        for path in paths {
            for bit in places(&Probe::of(path), sieve_bits) {
                if let Some(word) = words.get_mut(far(bit / 64)) {
                    *word |= 1 << (bit % 64);
                }
            }
        }
        words.iter().flat_map(|word| word.to_le_bytes()).collect()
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
