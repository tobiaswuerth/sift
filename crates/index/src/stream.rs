use std::collections::VecDeque;
use std::sync::Arc;

use sift_core::help::shared;
use sift_core::num::{at, thin, wide};
use sift_core::rows::RowSet;
use sift_store::container::{Container, Grain, Imprint, Packer};
use sift_store::failure::Failure;
use sift_store::files::Io;
use sift_store::publish::drafted;
use sift_store::spool::Spool;

use crate::blanks::{self, blank, note};
use crate::cluster::{Clusters, Coarse, Coded, Widths, grouped, rowed};
use crate::clustered::{short, started};
use crate::collection::Collection;
use crate::probe::even;
use crate::vectors::{Clustering, Extent, head};

const SAMPLE_ROWS: u32 = 1 << 16;
const CELL_ROWS: u32 = 1 << 12;
const LEAST_CELL_SAMPLE: usize = 8;
const RUN_ROWS: usize = 1 << 16;
const ROW_BYTES: usize = 4;
const SHARED_BYTES: usize = 64 << 20;
const UNGROUPED: &str = "its clusters could not be made";
const SPOOLED: [&str; 3] = ["centres", "members", "signs"];

type Duty<T> = Box<dyn FnOnce() -> T + Send>;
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

impl Pouring<'_> {
    fn shared<T: Send + 'static>(&self, tasks: Vec<Duty<T>>) -> Result<Vec<T>, Failure> {
        shared(self.collection.helpers.as_ref(), tasks).map_err(|unfinished| Failure::Refused {
            path: self.collection.folder().join(self.name),
            reason: format!("{UNGROUPED}: {}", unfinished.why),
        })
    }
}

fn coded(record: &[u8]) -> Coded<'_> {
    let row = record.as_chunks::<ROW_BYTES>().0.first().map_or(0, |four| u32::from_le_bytes(*four));
    Coded { row, code: record.get(ROW_BYTES..).unwrap_or_default() }
}

fn placed(coarse: &Coarse, code: &[u8]) -> u32 {
    if blank(code) { coarse.cells() } else { coarse.cell(code) }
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
    fn push(&mut self, coarse: &Arc<Coarse>, row: u32, code: &[u8]) -> Result<(), Failure> {
        self.held.extend_from_slice(&row.to_le_bytes());
        self.held.extend_from_slice(code);
        if self.held.len() >= self.pouring.allowance.run_rows.saturating_mul(self.record) {
            self.spill(coarse)
        } else {
            Ok(())
        }
    }

    fn cells(&self, coarse: &Arc<Coarse>, held: &Arc<Vec<u8>>) -> Result<Vec<u32>, Failure> {
        let (record, rows) = (self.record, held.len().div_euclid(self.record));
        let lots = even(rows, rows.div_ceil(self.pouring.collection.helpers.hands().max(1)));
        let tasks = lots.into_iter().map(|lot| -> Duty<Vec<u32>> {
            let (coarse, held) = (Arc::clone(coarse), Arc::clone(held));
            Box::new(move || {
                let records = held.chunks_exact(record).skip(lot.start).take(lot.len());
                records.map(|one| placed(&coarse, coded(one).code)).collect()
            })
        });
        Ok(self.pouring.shared(tasks.collect())?.concat())
    }

    fn spill(&mut self, coarse: &Arc<Coarse>) -> Result<(), Failure> {
        if self.held.is_empty() {
            return Ok(());
        }
        let held = Arc::new(std::mem::take(&mut self.held));
        let cells = self.cells(coarse, &held)?;
        let mut records: Vec<_> = cells.into_iter().zip(held.chunks_exact(self.record)).collect();
        records.sort_by_key(|record| record.0);
        let name = format!("{}.run-{}", self.pouring.name, self.names.len());
        let draft = self.pouring.collection.files().draft(&name)?;
        self.names.push(name.clone());
        let mut packer = Packer::begin(draft, "records")?;
        for record in &records {
            packer.write(record.1)?;
        }
        packer.finish()?;
        let groups = records.chunk_by(|one, next| one.0 == next.0);
        let spells = groups
            .map(|group| Spell { cell: group.first().map_or(0, |one| one.0), records: thin(group.len()) })
            .collect();
        let container = Container::open(self.pouring.io, &drafted(self.pouring.collection.folder(), &name))?;
        self.spilled.push(Spilled { container, spells, cursor: 0 });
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
        let record = self.record;
        let tasks = std::mem::take(&mut self.waiting).into_iter().map(|held| -> Duty<Clusters> {
            Box::new(move || grouped(held.chunks_exact(record).map(coded).collect(), widths))
        });
        self.held = 0;
        for Clusters { centres, sizes, members, signs } in pouring.shared(tasks.collect())? {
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
            packer.section_in(tag, Grain::Scattered)?;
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
    let coarse = Arc::new(coarse(pouring, pour)?);
    let (mut row, mut blanks) = (0_u32, RowSet::empty(pouring.span.rows));
    pour(&mut |code| {
        packer.write(code)?;
        note(&mut blanks, row, code);
        runs.push(&coarse, row, code)?;
        row = row.saturating_add(1);
        Ok(())
    })?;
    let written = packer.written();
    runs.spill(&coarse)?;
    let spools = pouring.collection.files().spools(pouring.name, SPOOLED);
    let mut sections =
        Sections { pouring, spools, sizes: Vec::new(), record: runs.record, waiting: Vec::new(), held: 0 };
    for cell in 0..=coarse.cells() {
        sections.gather(pouring.io, &mut runs.spilled, cell)?;
    }
    sections.group()?;
    sections.pour(packer, pouring)?;
    blanks::pour(packer, &blanks)?;
    Ok(written)
}

pub struct Poured {
    pub imprint: Imprint,
    pub codes: u64,
}

pub fn write(pouring: &Pouring<'_>, pour: &Pour<'_>) -> Result<Poured, Failure> {
    let mut packer = Packer::begin_in(pouring.collection.files().draft(pouring.name)?, "codes", Grain::Scattered)?;
    let record = at(pouring.span.width).saturating_add(ROW_BYTES);
    let mut runs = Runs { pouring, held: Vec::new(), record, names: Vec::new(), spilled: Vec::new() };
    let written = poured(&mut runs, pour, &mut packer);
    let whole = written.and_then(|codes| Ok(Poured { imprint: packer.finish()?, codes }));
    let scrapped = runs.scrap();
    whole.and_then(|poured| scrapped.map(|()| poured))
}
