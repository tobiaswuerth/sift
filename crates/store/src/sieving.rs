use sift_core::hash::ContentHash;
use sift_core::num::wide;
use sift_core::time::Deadline;

use crate::failure::Failure;
use crate::sieve::{Probe, Sifting};
use crate::spool::Spool;

const SHORT: usize = 16;

pub(crate) struct Sieving<'a> {
    probes: Spool<'a>,
    entered: u64,
}

impl<'a> Sieving<'a> {
    pub(crate) const fn new(probes: Spool<'a>) -> Self {
        Self { probes, entered: 0 }
    }

    pub(crate) fn add(&mut self, hash: &ContentHash) -> Result<(), Failure> {
        self.entered = self.entered.saturating_add(1);
        self.probes.append(&hash.short().to_le_bytes())
    }

    pub(crate) fn sieve(self, most: usize, deadline: Deadline) -> Result<Vec<u8>, Failure> {
        let (spooled, piece) = (self.probes.spooled()?, wide(most.max(1)).saturating_mul(wide(SHORT)));
        let mut sifting = Sifting::new(self.entered);
        let mut from = 0;
        while from < spooled.length() {
            let length = spooled.length().saturating_sub(from).min(piece);
            let read = spooled.read(from, length, deadline)?;
            read.as_chunks::<SHORT>()
                .0
                .iter()
                .for_each(|short| sifting.add(&Probe::short(u128::from_le_bytes(*short))));
            from = from.saturating_add(length);
        }
        spooled.close()?;
        Ok(sifting.finish())
    }
}
