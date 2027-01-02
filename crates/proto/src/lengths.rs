use sift_core::num::at;
use sift_core::wire::{Damaged, Reader, Writer};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RowLengths {
    pub most: u32,
    pub step: u32,
    pub parts: u32,
}

impl RowLengths {
    #[must_use]
    pub const fn every(most: u32) -> Self {
        Self { most, step: 1, parts: 1 << 31 }
    }

    #[must_use]
    pub const fn stepped(self) -> bool {
        self.step > 1
    }

    #[must_use]
    pub fn rung(self, tokens: usize) -> usize {
        let [most, step, parts] = [self.most, self.step, self.parts].map(at);
        let part = tokens.checked_next_power_of_two().and_then(|whole| whole.checked_div(parts)).unwrap_or(0);
        let step = part.max(step).max(1);
        tokens.div_ceil(step).saturating_mul(step).min(most).max(tokens)
    }

    pub fn rungs(self, fewest: usize) -> impl Iterator<Item = usize> {
        let longer = move |rung: &usize| (*rung < at(self.most)).then(|| self.rung(rung.saturating_add(1)));
        std::iter::successors(Some(self.rung(fewest.max(1))), longer)
    }
}

pub(crate) fn write_lengths(writer: &mut Writer, lengths: RowLengths) {
    for number in [lengths.most, lengths.step, lengths.parts] {
        writer.number(u64::from(number));
    }
}

pub(crate) fn read_lengths(reader: &mut Reader<'_>) -> Result<RowLengths, Damaged> {
    let lengths = RowLengths { most: reader.small()?, step: reader.small()?, parts: reader.small()? };
    let halves = lengths.step.is_power_of_two() && lengths.parts.is_power_of_two();
    if halves { Ok(lengths) } else { Err(Damaged) }
}
