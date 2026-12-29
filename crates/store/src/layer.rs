use sift_core::hash::ContentHash;
use sift_core::num::wide;
use sift_core::time::Deadline;

use crate::container::{Grain, Imprint, Packer};
use crate::entries::{BLOCKS, CONTENTS, COUNTS, Entry, PATHS, PATHS_BLOCK, ROWS, rows_block};
use crate::failure::Failure;
use crate::files::Draft;
use crate::hashed::{Holding, counted};
use crate::layer_writing::LayerWriting;
use crate::sieving::Sieving;
use crate::sorting::Sorting;
use crate::spool::Spool;

pub const HELD_AT_ONCE: usize = 1 << 19;

pub struct LayerWriter<'a> {
    packer: Packer,
    rows: Spool<'a>,
    blocks: Spool<'a>,
    probes: Sieving<'a>,
    holdings: Sorting<'a>,
    heads: Spool<'a>,
    open: Vec<Entry>,
    entered: u64,
    most: usize,
    deadline: Deadline,
}

impl<'a> LayerWriter<'a> {
    pub fn sorting(
        draft: Box<dyn Draft>,
        spools: [Spool<'a>; 5],
        most: usize,
        deadline: Deadline,
    ) -> Result<Self, Failure> {
        let packer = Packer::begin(draft, COUNTS)?;
        let [rows, blocks, probes, holdings, heads] = spools;
        let (probes, holdings) = (Sieving::new(probes), Sorting::new(holdings, most));
        Ok(Self { packer, rows, blocks, probes, holdings, heads, open: Vec::new(), entered: 0, most, deadline })
    }

    pub fn add(&mut self, entry: Entry) -> Result<(), Failure> {
        if let Some(content) = entry.state.content() {
            self.holdings.add(Holding { content: *content, ordinal: self.entered })?;
        }
        self.probes.add(&ContentHash::of(entry.path.as_bytes()))?;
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
}

impl<'a> LayerWriting<'a, 5> for LayerWriter<'a> {
    const SPOOLS: [&'static str; 5] = ["rows", "blocks", "probes", "holdings", "heads"];

    fn begin(draft: Box<dyn Draft>, spools: [Spool<'a>; 5], deadline: Deadline) -> Result<Self, Failure> {
        Self::sorting(draft, spools, HELD_AT_ONCE, deadline)
    }

    fn entered(&self) -> u64 {
        self.entered
    }

    fn finish(mut self) -> Result<Imprint, Failure> {
        if !self.open.is_empty() {
            self.flush()?;
        }
        let (packer, deadline) = (&mut self.packer, self.deadline);
        packer.write(&counted(self.entered, 1))?;
        packer.section_in(ROWS, Grain::Fine)?;
        self.rows.pour(packer, deadline)?;
        packer.section(BLOCKS)?;
        packer.write(&counted(self.entered, PATHS_BLOCK))?;
        self.blocks.pour(packer, deadline)?;
        self.holdings.index(packer, self.heads, &CONTENTS, deadline)?;
        packer.section(PATHS)?;
        packer.write(&self.probes.sieve(self.most, deadline)?)?;
        self.packer.finish()
    }
}
