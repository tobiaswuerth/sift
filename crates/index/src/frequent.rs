use std::collections::HashMap;

use sift_core::hash::checksum;
use sift_core::num::wide;
use sift_core::wire::{Damaged, Reader, Writer};

pub(crate) const COUNTED: usize = 10_000;
pub const LISTED: usize = 64;
pub(crate) const LISTED_BYTES: usize = 256;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tallied {
    pub value: String,
    pub count: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Commonest {
    values: Vec<Tallied>,
}

impl Commonest {
    #[must_use]
    pub fn values(&self) -> &[Tallied] {
        &self.values
    }

    pub(crate) fn read(reader: &mut Reader<'_>, distinct: u64) -> Result<Self, Damaged> {
        let count = reader.number()?;
        if count > distinct {
            return Err(Damaged);
        }
        let mut read = Self::default();
        for _ in 0..count {
            let value = reader.text()?.to_owned();
            read.take(Tallied { value, count: reader.number()? })?;
        }
        Ok(read)
    }

    fn take(&mut self, next: Tallied) -> Result<(), Damaged> {
        let fits = self.values.len() < LISTED && next.value.len() <= LISTED_BYTES && next.count >= 1;
        if !fits || self.values.last().is_some_and(|before| !ranked(before, &next)) {
            return Err(Damaged);
        }
        self.values.push(next);
        Ok(())
    }

    pub(crate) fn write(&self, writer: &mut Writer) {
        writer.number(wide(self.values.len()));
        for tallied in &self.values {
            writer.text(&tallied.value);
            writer.number(tallied.count);
        }
    }
}

fn ranked(before: &Tallied, next: &Tallied) -> bool {
    next.count < before.count || (next.count == before.count && next.value > before.value)
}

#[derive(Default)]
pub(crate) struct Frequent {
    values: HashMap<String, u64>,
    long: HashMap<u64, u64>,
    shed: bool,
}

impl Frequent {
    pub(crate) fn add(&mut self, value: &str) {
        let long = (value.len() > LISTED_BYTES).then(|| checksum(value.as_bytes()));
        let held = match long {
            Some(key) => self.long.get_mut(&key),
            None => self.values.get_mut(value),
        };
        if let Some(count) = held {
            *count = count.saturating_add(1);
            return;
        }
        if self.values.len().saturating_add(self.long.len()) >= COUNTED {
            self.give_up();
            return;
        }
        match long {
            Some(key) => self.long.insert(key, 1),
            None => self.values.insert(value.to_owned(), 1),
        };
    }

    fn give_up(&mut self) {
        self.shed = true;
        self.values.retain(|_, count| lowered(count));
        self.long.retain(|_, count| lowered(count));
    }

    pub(crate) fn distinct(&self) -> u64 {
        wide(if self.shed { COUNTED } else { self.values.len().saturating_add(self.long.len()) })
    }

    pub(crate) fn listed(&self) -> Commonest {
        let mut values: Vec<Tallied> =
            self.values.iter().map(|(value, count)| Tallied { value: value.clone(), count: *count }).collect();
        values.sort_unstable_by(|one, other| other.count.cmp(&one.count).then_with(|| one.value.cmp(&other.value)));
        values.truncate(LISTED);
        Commonest { values }
    }
}

const fn lowered(count: &mut u64) -> bool {
    *count = count.saturating_sub(1);
    *count > 0
}
