use std::fmt;

const DIGEST_BYTES: usize = 32;
const DIGIT_BASE: u32 = 16;
const DIGITS_PER_BYTE: usize = 2;

#[derive(Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ContentHash([u8; DIGEST_BYTES]);

impl ContentHash {
    #[must_use]
    pub fn short(&self) -> u128 {
        let (head, _) = self.0.split_first_chunk::<16>().unwrap_or((&[0; 16], &[]));
        u128::from_le_bytes(*head)
    }

    #[must_use]
    pub fn of(bytes: &[u8]) -> Self {
        Self(*blake3::hash(bytes).as_bytes())
    }

    #[must_use]
    pub const fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    #[must_use]
    pub fn parsed(text: &str) -> Option<Self> {
        let digits = text.chars().map(|digit| digit.to_digit(DIGIT_BASE)).collect::<Option<Vec<u32>>>()?;
        if digits.len() != DIGEST_BYTES * DIGITS_PER_BYTE {
            return None;
        }
        let mut bytes = [0_u8; DIGEST_BYTES];
        let (pairs, _) = digits.as_chunks::<DIGITS_PER_BYTE>();
        for (slot, [high, low]) in bytes.iter_mut().zip(pairs) {
            let [byte, ..] = high.checked_mul(DIGIT_BASE)?.checked_add(*low)?.to_le_bytes();
            *slot = byte;
        }
        Some(Self(bytes))
    }

    #[must_use]
    pub const fn bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl fmt::Display for ContentHash {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|byte| write!(formatter, "{byte:02x}"))
    }
}

impl fmt::Debug for ContentHash {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, formatter)
    }
}

#[derive(Default)]
pub struct Hashing(blake3::Hasher);

impl Hashing {
    pub fn add(&mut self, bytes: &[u8]) {
        self.0.update(bytes);
    }

    #[must_use]
    pub fn done(&self) -> ContentHash {
        ContentHash(*self.0.finalize().as_bytes())
    }
}

#[must_use]
pub fn checksum(bytes: &[u8]) -> u64 {
    let digest = blake3::hash(bytes);
    digest.as_bytes().first_chunk::<8>().map_or(0, |first| u64::from_le_bytes(*first))
}
