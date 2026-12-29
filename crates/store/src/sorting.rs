use std::cmp::Reverse;
use std::collections::{BinaryHeap, VecDeque};

use sift_core::hash::ContentHash;
use sift_core::num::wide;
use sift_core::time::Deadline;

use crate::container::{Grain, Packer};
use crate::failure::Failure;
use crate::hashed::{HASHED, HeadedRows, Holding, contents_block, counted, order};
use crate::manifest::HASH_LENGTH;
use crate::spool::{Spool, Spooled};

const STORED: usize = HASH_LENGTH + 8;

pub(crate) struct Sorting<'a> {
    spool: Spool<'a>,
    held: Vec<Holding>,
    ends: Vec<u64>,
    most: usize,
}

struct Tape {
    queue: VecDeque<Holding>,
    next: u64,
    end: u64,
}

struct Merging<'a> {
    spooled: Spooled<'a>,
    tapes: Vec<Tape>,
    piece: u64,
    deadline: Deadline,
}

fn restored(stored: &[u8; STORED]) -> Holding {
    let (content, ordinal) = stored.split_first_chunk::<HASH_LENGTH>().unwrap_or((&[0; HASH_LENGTH], &[]));
    let ordinal = ordinal.first_chunk::<8>().map_or(0, |eight| u64::from_le_bytes(*eight));
    Holding { content: ContentHash::from_bytes(*content), ordinal }
}

impl Merging<'_> {
    fn pull(&mut self, number: usize) -> Result<Option<Holding>, Failure> {
        let Some(tape) = self.tapes.get_mut(number) else { return Ok(None) };
        if tape.queue.is_empty() && tape.next < tape.end {
            let length = tape.end.saturating_sub(tape.next).min(self.piece);
            let read = self.spooled.read(tape.next, length, self.deadline)?;
            tape.next = tape.next.saturating_add(length);
            tape.queue.extend(read.as_chunks::<STORED>().0.iter().map(restored));
        }
        Ok(tape.queue.pop_front())
    }
}

impl<'a> Sorting<'a> {
    pub(crate) const fn new(spool: Spool<'a>, most: usize) -> Self {
        Self { spool, held: Vec::new(), ends: Vec::new(), most }
    }

    pub(crate) fn add(&mut self, holding: Holding) -> Result<(), Failure> {
        self.held.push(holding);
        if self.held.len() >= self.most { self.spill() } else { Ok(()) }
    }

    fn spill(&mut self) -> Result<(), Failure> {
        order(&mut self.held);
        for holding in self.held.drain(..) {
            self.spool.append(holding.content.bytes())?;
            self.spool.append(&holding.ordinal.to_le_bytes())?;
        }
        self.spool.spill()?;
        self.ends.push(self.spool.written());
        Ok(())
    }

    fn merging(mut self, deadline: Deadline) -> Result<Merging<'a>, Failure> {
        order(&mut self.held);
        let piece = self.most.checked_div(self.ends.len()).unwrap_or_default().max(1);
        let starts = std::iter::once(&0).chain(&self.ends);
        let spilled =
            starts.zip(&self.ends).map(|(start, end)| Tape { queue: VecDeque::new(), next: *start, end: *end });
        let rest = Tape { queue: self.held.into(), next: 0, end: 0 };
        let tapes = spilled.chain([rest]).collect();
        Ok(Merging { spooled: self.spool.spooled()?, tapes, piece: wide(piece).saturating_mul(wide(STORED)), deadline })
    }

    fn merge(self, deadline: Deadline, take: &mut dyn FnMut(Holding) -> Result<(), Failure>) -> Result<(), Failure> {
        let mut merging = self.merging(deadline)?;
        let mut fronts = BinaryHeap::new();
        for number in 0..merging.tapes.len() {
            fronts.extend(merging.pull(number)?.map(|first| Reverse((first.content, first.ordinal, number))));
        }
        while let Some(Reverse((content, ordinal, number))) = fronts.pop() {
            take(Holding { content, ordinal })?;
            fronts.extend(merging.pull(number)?.map(|next| Reverse((next.content, next.ordinal, number))));
        }
        merging.spooled.close()
    }

    pub(crate) fn index(
        self,
        packer: &mut Packer,
        mut heads: Spool<'_>,
        sections: &HeadedRows,
        deadline: Deadline,
    ) -> Result<(), Failure> {
        packer.section_in(sections.rows, Grain::Fine)?;
        let (mut open, mut entered) = (Vec::new(), 0_u64);
        self.merge(deadline, &mut |holding| {
            entered = entered.saturating_add(1);
            open.push(holding);
            if open.len() == HASHED { group(&mut open, packer, &mut heads) } else { Ok(()) }
        })?;
        if !open.is_empty() {
            group(&mut open, packer, &mut heads)?;
        }
        packer.section(sections.heads)?;
        packer.write(&counted(entered, HASHED))?;
        heads.pour(packer, deadline)
    }
}

fn group(open: &mut Vec<Holding>, packer: &mut Packer, heads: &mut Spool<'_>) -> Result<(), Failure> {
    let block = contents_block(open, packer.written());
    open.clear();
    packer.write(&block.bytes)?;
    heads.append(&block.head)
}
