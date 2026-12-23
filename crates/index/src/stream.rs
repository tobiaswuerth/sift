use std::collections::VecDeque;

use sift_core::help::{Unfinished, shared};
use sift_core::num::{at, thin, wide};
use sift_store::container::{Container, Grain, Imprint, Packer};
use sift_store::failure::Failure;
use sift_store::files::Io;
use sift_store::publish::drafted;
use sift_store::spool::Spool;

use crate::cluster::{Clusters, Coarse, Coded, Widths, grouped, rowed};
use crate::clustered::{short, started};
use crate::collection::Collection;
use crate::vectors::{Clustering, Extent, blank, head};

const SAMPLE_ROWS: u32 = 1 << 16;
const CELL_ROWS: u32 = 1 << 12;
const LEAST_CELL_SAMPLE: usize = 8;
const RUN_ROWS: usize = 1 << 16;
const KEY_BYTES: usize = 8;
const SHARED_BYTES: usize = 64 << 20;
const UNGROUPED: &str = "its clusters could not be made";
const SPOOLED: [&str; 3] = ["centres", "members", "signs"];

pub type Sink<'a> = dyn FnMut(&[u8]) -> Result<(), Failure> + 'a;
pub type Pour<'a> = dyn Fn(&mut Sink<'_>) -> Result<(), Failure> + 'a;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Allowance {
    pub sample_rows: u32,
    pub cell_rows: u32,
    pub run_rows: usize,
    pub shared_bytes: usize,
}

impl Default for Allowance {
    fn default() -> Self {
        Self { sample_rows: SAMPLE_ROWS, cell_rows: CELL_ROWS, run_rows: RUN_ROWS, shared_bytes: SHARED_BYTES }
    }
}

pub struct Pouring<'a> {
    pub collection: &'a Collection,
    pub io: Io<'a>,
    pub name: &'a str,
    pub span: Extent,
    pub allowance: Allowance,
}

fn celled(record: &[u8]) -> u32 {
    record.as_chunks::<4>().0.first().map_or(0, |four| u32::from_le_bytes(*four))
}

fn coded(record: &[u8]) -> Coded<'_> {
    let row = record.as_chunks::<4>().0.get(1).map_or(0, |four| u32::from_le_bytes(*four));
    Coded { row, code: record.get(KEY_BYTES..).unwrap_or_default() }
}

struct Spell {
    cell: u32,
    records: u32,
}

struct Spilled {
    container: Container,
    spells: VecDeque<Spell>,
    cursor: u64,
}

struct Runs<'a> {
    pouring: &'a Pouring<'a>,
    held: Vec<u8>,
    record: usize,
    names: Vec<String>,
    spilled: Vec<Spilled>,
}

impl Runs<'_> {
    fn push(&mut self, cell: u32, row: u32, code: &[u8]) -> Result<(), Failure> {
        self.held.extend_from_slice(&cell.to_le_bytes());
        self.held.extend_from_slice(&row.to_le_bytes());
        self.held.extend_from_slice(code);
        if self.held.len() >= self.pouring.allowance.run_rows.saturating_mul(self.record) {
            self.spill()
        } else {
            Ok(())
        }
    }

    fn spill(&mut self) -> Result<(), Failure> {
        if self.held.is_empty() {
            return Ok(());
        }
        let mut records: Vec<&[u8]> = self.held.chunks_exact(self.record.max(1)).collect();
        records.sort_by_key(|record| celled(record));
        let name = format!("{}.run-{}", self.pouring.name, self.names.len());
        let draft = self.pouring.collection.files().draft(&name)?;
        self.names.push(name.clone());
        let mut packer = Packer::begin(draft, "records")?;
        for record in &records {
            packer.write(record)?;
        }
        packer.finish()?;
        let groups = records.chunk_by(|one, next| celled(one) == celled(next));
        let spells = groups
            .map(|group| Spell { cell: group.first().map_or(0, |one| celled(one)), records: thin(group.len()) })
            .collect();
        let container = Container::open(self.pouring.io, &drafted(self.pouring.collection.folder(), &name))?;
        self.spilled.push(Spilled { container, spells, cursor: 0 });
        self.held.clear();
        Ok(())
    }

    fn scrap(&self) -> Result<(), Failure> {
        self.names.iter().try_for_each(|name| self.pouring.collection.files().scrap(name))
    }
}

fn taken(io: Io<'_>, run: &mut Spilled, cell: u32, record: usize) -> Result<Vec<u8>, Failure> {
    let Some(spell) = run.spells.pop_front_if(|spell| spell.cell == cell) else { return Ok(Vec::new()) };
    let until = run.cursor.saturating_add(u64::from(spell.records));
    let each = wide(record);
    let held = run.container.read(io, "records", run.cursor.saturating_mul(each)..until.saturating_mul(each))?;
    run.cursor = until;
    Ok(held)
}

struct Sections<'a> {
    pouring: &'a Pouring<'a>,
    spools: [Spool<'a>; 3],
    sizes: Vec<u32>,
    record: usize,
    waiting: Vec<Vec<u8>>,
    held: usize,
}

impl Sections<'_> {
    fn queue(&mut self, portion: Vec<u8>) -> Result<(), Failure> {
        if portion.is_empty() {
            return Ok(());
        }
        self.held = self.held.saturating_add(portion.len());
        self.waiting.push(portion);
        let hands = self.pouring.collection.helpers.hands();
        if self.waiting.len() >= hands || self.held >= self.pouring.allowance.shared_bytes {
            self.group()
        } else {
            Ok(())
        }
    }

    fn group(&mut self) -> Result<(), Failure> {
        if self.waiting.is_empty() {
            return Ok(());
        }
        let pouring = self.pouring;
        let widths = Widths { width: at(pouring.span.width), short: at(short(pouring.span)) };
        let record = self.record.max(1);
        let jobs = std::mem::take(&mut self.waiting).into_iter().map(|held| -> Box<dyn FnOnce() -> Clusters + Send> {
            Box::new(move || grouped(held.chunks_exact(record).map(coded).collect(), widths))
        });
        self.held = 0;
        let cut = |unfinished: Unfinished| Failure::Refused {
            path: pouring.collection.folder().join(pouring.name),
            reason: format!("{UNGROUPED}: {}", unfinished.why),
        };
        for Clusters { centres, sizes, members, signs } in
            shared(pouring.collection.helpers.as_ref(), jobs.collect()).map_err(cut)?
        {
            for (spool, bytes) in self.spools.iter_mut().zip([centres, members, signs]) {
                spool.append(&bytes)?;
            }
            self.sizes.extend(sizes);
        }
        Ok(())
    }

    fn gather(&mut self, io: Io<'_>, runs: &mut [Spilled], cell: u32) -> Result<(), Failure> {
        let most = self.pouring.allowance.run_rows.saturating_mul(self.record);
        let mut held = Vec::new();
        for run in runs.iter_mut() {
            held.extend(taken(io, run, cell, self.record)?);
            if held.len() >= most {
                self.queue(std::mem::take(&mut held))?;
            }
        }
        self.queue(held)
    }

    fn pour(self, packer: &mut Packer, pouring: &Pouring<'_>) -> Result<(), Failure> {
        let clustering = Clustering { clusters: thin(self.sizes.len()), short: short(pouring.span) };
        packer.section("head")?;
        packer.write(&head(pouring.span, clustering))?;
        if self.sizes.is_empty() {
            return packer.section("bits");
        }
        packer.section("starts")?;
        packer.write(&started(&self.sizes))?;
        let [centres, members, signs] = self.spools;
        packer.section("centres")?;
        centres.pour(packer, pouring.io.deadline)?;
        for (tag, spool) in [("members", members), ("signs", signs)] {
            packer.section_in(tag, Grain::Fine)?;
            spool.pour(packer, pouring.io.deadline)?;
        }
        Ok(())
    }
}

fn coarse(pouring: &Pouring<'_>, pour: &Pour<'_>) -> Result<Coarse, Failure> {
    let stride = pouring.span.rows.div_ceil(pouring.allowance.sample_rows.max(1)).max(1);
    let (mut sample, mut seen) = (Vec::new(), 0_u32);
    pour(&mut |code| {
        if seen.is_multiple_of(stride) && !blank(code) {
            sample.extend_from_slice(code);
        }
        seen = seen.saturating_add(1);
        Ok(())
    })?;
    let width = at(pouring.span.width);
    let most = at(pouring.allowance.cell_rows.div_ceil(stride)).max(LEAST_CELL_SAMPLE);
    Ok(Coarse::grown(&rowed(&sample, width), width, most))
}

fn poured(runs: &mut Runs<'_>, pour: &Pour<'_>, packer: &mut Packer) -> Result<u64, Failure> {
    let pouring = runs.pouring;
    let coarse = coarse(pouring, pour)?;
    let apart = coarse.cells();
    let mut row = 0_u32;
    pour(&mut |code| {
        packer.write(code)?;
        runs.push(if blank(code) { apart } else { coarse.cell(code) }, row, code)?;
        row = row.saturating_add(1);
        Ok(())
    })?;
    let written = packer.written();
    runs.spill()?;
    let spools = pouring.collection.files().spools(pouring.name, SPOOLED);
    let mut sections =
        Sections { pouring, spools, sizes: Vec::new(), record: runs.record, waiting: Vec::new(), held: 0 };
    for cell in 0..=apart {
        sections.gather(pouring.io, &mut runs.spilled, cell)?;
    }
    sections.group()?;
    sections.pour(packer, pouring)?;
    Ok(written)
}

pub struct Poured {
    pub imprint: Imprint,
    pub codes: u64,
}

pub fn write(pouring: &Pouring<'_>, pour: &Pour<'_>) -> Result<Poured, Failure> {
    let mut packer = Packer::begin_in(pouring.collection.files().draft(pouring.name)?, "codes", Grain::Fine)?;
    let record = at(pouring.span.width).saturating_add(KEY_BYTES);
    let mut runs = Runs { pouring, held: Vec::new(), record, names: Vec::new(), spilled: Vec::new() };
    let written = poured(&mut runs, pour, &mut packer);
    let whole = written.and_then(|codes| Ok(Poured { imprint: packer.finish()?, codes }));
    let scrapped = runs.scrap();
    whole.and_then(|poured| scrapped.map(|()| poured))
}
