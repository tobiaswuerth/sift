use sift_core::hash::ContentHash;
use sift_core::num::wide;
use sift_core::time::Deadline;

use crate::container::{Imprint, Packer};
use crate::entries::{
    BLOCKS, CONTENT_BLOCKS, CONTENTS, COUNTS, Entry, HASHED, Holding, PATHS, PATHS_BLOCK, ROWS, contents_block,
    counted, rows_block,
};
use crate::failure::Failure;
use crate::files::Draft;
use crate::sieve::{Probe, Sifting};
use crate::sorting::Sorting;
use crate::spool::Spool;

pub const LAYER_SPOOLS: [&str; 5] = ["rows", "blocks", "probes", "holdings", "heads"];
pub const HELD_AT_ONCE: usize = 1 << 19;
const SHORT: usize = 16;

pub struct LayerWriter<'a> {
    packer: Packer,
    rows: Spool<'a>,
    blocks: Spool<'a>,
    probes: Spool<'a>,
    holdings: Sorting<'a>,
    heads: Spool<'a>,
    open: Vec<Entry>,
    entered: u64,
    most: usize,
    deadline: Deadline,
}

impl<'a> LayerWriter<'a> {
    pub fn begin(
        draft: Box<dyn Draft>,
        spools: [Spool<'a>; 5],
        most: usize,
        deadline: Deadline,
    ) -> Result<Self, Failure> {
        let packer = Packer::begin(draft, COUNTS)?;
        let [rows, blocks, probes, holdings, heads] = spools;
        let holdings = Sorting::new(holdings, most);
        Ok(Self { packer, rows, blocks, probes, holdings, heads, open: Vec::new(), entered: 0, most, deadline })
    }

    #[must_use]
    pub const fn entered(&self) -> u64 {
        self.entered
    }

    pub fn add(&mut self, entry: Entry) -> Result<(), Failure> {
        if let Some(content) = entry.state.content() {
            self.holdings.add(Holding { content: *content, ordinal: self.entered })?;
        }
        self.probes.append(&ContentHash::of(entry.path.as_bytes()).short().to_le_bytes())?;
        self.entered = self.entered.saturating_add(1);
        self.open.push(entry);
        if self.open.len() == PATHS_BLOCK { self.flush() } else { Ok(()) }
    }

    fn flush(&mut self) -> Result<(), Failure> {
        let first = self.entered.saturating_sub(wide(self.open.len()));
        let block = rows_block(&self.open, self.rows.written(), first);
        self.open.clear();
        self.rows.append(&block.bytes)?;
        self.blocks.append(&block.head)
    }

    pub fn finish(mut self) -> Result<Imprint, Failure> {
        if !self.open.is_empty() {
            self.flush()?;
        }
        let (packer, deadline) = (&mut self.packer, self.deadline);
        packer.write(&counted(self.entered, 1))?;
        packer.section(ROWS)?;
        self.rows.pour(packer, deadline)?;
        packer.section(BLOCKS)?;
        packer.write(&counted(self.entered, PATHS_BLOCK))?;
        self.blocks.pour(packer, deadline)?;
        packer.section(CONTENTS)?;
        let holdings = index(self.holdings, packer, &mut self.heads, deadline)?;
        packer.section(CONTENT_BLOCKS)?;
        packer.write(&counted(holdings, HASHED))?;
        self.heads.pour(packer, deadline)?;
        packer.section(PATHS)?;
        packer.write(&sieve(self.probes, self.entered, self.most, deadline)?)?;
        self.packer.finish()
    }
}

fn index(
    holdings: Sorting<'_>,
    packer: &mut Packer,
    heads: &mut Spool<'_>,
    deadline: Deadline,
) -> Result<u64, Failure> {
    let (mut open, mut entered) = (Vec::new(), 0_u64);
    holdings.merge(deadline, &mut |holding| {
        entered = entered.saturating_add(1);
        open.push(holding);
        if open.len() == HASHED { group(&mut open, packer, heads) } else { Ok(()) }
    })?;
    if !open.is_empty() {
        group(&mut open, packer, heads)?;
    }
    Ok(entered)
}

fn group(open: &mut Vec<Holding>, packer: &mut Packer, heads: &mut Spool<'_>) -> Result<(), Failure> {
    let block = contents_block(open, packer.written());
    open.clear();
    packer.write(&block.bytes)?;
    heads.append(&block.head)
}

fn sieve(probes: Spool<'_>, entered: u64, most: usize, deadline: Deadline) -> Result<Vec<u8>, Failure> {
    let (spooled, piece) = (probes.spooled()?, wide(most.max(1)).saturating_mul(wide(SHORT)));
    let mut sifting = Sifting::new(entered);
    let mut from = 0;
    while from < spooled.length() {
        let length = spooled.length().saturating_sub(from).min(piece);
        let read = spooled.read(from, length, deadline)?;
        read.as_chunks::<SHORT>().0.iter().for_each(|short| sifting.add(&Probe::short(u128::from_le_bytes(*short))));
        from = from.saturating_add(length);
    }
    spooled.close()?;
    Ok(sifting.finish())
}
