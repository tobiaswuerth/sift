use std::sync::Arc;
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::num::{at, wide};
use sift_core::page::PageEnd;
use sift_core::time::Moment;
use sift_core::wire::Damaged;
use sift_encode::{PageReader, Submitted, WorkerFault};
use sift_proto::page::{PIXEL_BYTES, Picture};
use sift_proto::reading::{PageText, ReadingPlaces};
use sift_store::failure::Failure;

use super::bench::{BenchState, PAGE_LOOK, PAGE_TRIES, PageAt, PageBench, PageDrawn, PageSight};
use super::halt::ReadingHalt;
use super::keeping::{Keeping, packed};
use crate::promise::Loan;
use crate::report::PagesHeard;

const HEARD_EVERY: Duration = Duration::from_secs(1);
const CONTROL_SIDE: u32 = 64;
const CONTROL_SHADE: u8 = u8::MAX;
const ENDED_BY_A_PAGE: &str = "ended the reading model";
const ENDED_BY_ANY: &str = "the reading model ends on a blank page too, so no page is blamed";

type PageLooked = Result<Submitted<PageText>, WorkerFault>;

pub(super) struct AtReader {
    pages: Vec<PageAt>,
    picture: ContentHash,
    looked: PageLooked,
}

struct LostPages {
    pages: Vec<PageAt>,
    fault: WorkerFault,
}

pub(super) struct ReadingDesk<'a> {
    pub(super) bench: &'a PageBench,
    pub(super) loan: &'a Loan<dyn PageReader>,
    pub(super) reader: Arc<dyn PageReader>,
    pub(super) keeping: Keeping<'a>,
    pub(super) hear: &'a (dyn Fn(PagesHeard) + Sync),
    pub(super) at_reader: Vec<AtReader>,
    pub(super) heard: Moment,
}

impl ReadingDesk<'_> {
    pub(super) fn read(mut self) -> Result<Option<String>, Failure> {
        let ended = match self.carried_on() {
            Ok(ended) => ended,
            Err(ReadingHalt::Said(why)) => Some(why),
            Err(ReadingHalt::Store(failure)) => return Err(failure),
        };
        self.bench.close();
        self.keeping.publish()?;
        while !self.at_reader.is_empty() {
            self.collect(PAGE_LOOK)?;
        }
        self.keeping.publish()?;
        self.tell();
        Ok(ended)
    }

    fn carried_on(&mut self) -> Result<Option<String>, ReadingHalt> {
        let mut patience = Duration::ZERO;
        loop {
            let lost = self.collect(std::mem::take(&mut patience))?;
            if let Some(why) = self.loan.recalled() {
                return Ok(Some(why));
            }
            self.recover(lost)?;
            self.keeping.publish_due()?;
            if self.keeping.now().since(self.heard) >= HEARD_EVERY {
                self.tell();
            }
            match self.bench.state() {
                BenchState::Closed => return Ok(None),
                BenchState::Over if self.at_reader.is_empty() => return Ok(None),
                BenchState::Bare | BenchState::Laden | BenchState::Over => {}
            }
            let page =
                if full(&self.at_reader, self.reader.places()) { None } else { self.bench.take(self.at_reader.len()) };
            match page {
                Some(page) => self.begin(page)?,
                None if self.awaits_the_bench() => self.bench.rest(),
                None => patience = PAGE_LOOK,
            }
        }
    }

    fn collect(&mut self, mut patience: Duration) -> Result<Vec<LostPages>, Failure> {
        let mut lost = Vec::new();
        for AtReader { pages, picture, looked } in std::mem::take(&mut self.at_reader) {
            if awaits(&looked, std::mem::take(&mut patience)) {
                self.at_reader.push(AtReader { pages, picture, looked });
                continue;
            }
            match looked.and_then(Submitted::finish) {
                Ok(seen) => self.keeping.keep(&pages, picture, &packed(&seen)?),
                Err(WorkerFault::Refused(reason)) => self.keeping.refuse(&pages, self.keeping.by().model, &reason),
                Err(fault) => lost.push(LostPages { pages, fault }),
            }
        }
        Ok(lost)
    }

    fn recover(&mut self, lost: Vec<LostPages>) -> Result<(), ReadingHalt> {
        for LostPages { pages, fault } in lost {
            self.renew()?;
            let (blamed, again): (Vec<PageAt>, Vec<PageAt>) = pages.into_iter().partition(PageAt::alone);
            for page in again {
                self.bench.repeat(PageAt { tries: page.tries.saturating_add(1), ..page });
            }
            if !blamed.is_empty() {
                self.prove(&fault)?;
                self.keeping.refuse(
                    &blamed,
                    self.keeping.by().model,
                    &format!("{ENDED_BY_A_PAGE} {PAGE_TRIES} times: {fault}"),
                );
            }
        }
        Ok(())
    }

    fn renew(&mut self) -> Result<(), ReadingHalt> {
        if self.reader.broken().is_none() {
            return Ok(());
        }
        let renewed = self.loan.renewed(self.reader.as_ref(), &|| self.loan.recalled().is_some());
        let renewed = renewed.map_err(|why| ReadingHalt::Said(why.to_string()))?;
        self.reader = renewed.ok_or_else(|| ReadingHalt::Said(self.loan.recalled().unwrap_or_default()))?;
        Ok(())
    }

    fn prove(&self, fault: &WorkerFault) -> Result<(), ReadingHalt> {
        let unblamed = || ReadingHalt::Said(format!("{ENDED_BY_ANY}: {fault}"));
        let control = control().map_err(|Damaged| unblamed())?;
        match answered(self.loan, self.reader.look(self.keeping.by().task, control))? {
            Ok(_) | Err(WorkerFault::Refused(_)) => Ok(()),
            Err(WorkerFault::Unreachable(_) | WorkerFault::Ended(_) | WorkerFault::Late(_) | WorkerFault::Crowded) => {
                Err(unblamed())
            }
        }
    }

    fn begin(&mut self, page: PageDrawn) -> Result<(), ReadingHalt> {
        let PageDrawn { at, sight } = page;
        let (picture, hash) = match sight {
            PageSight::Shown { picture, hash } => (picture, hash),
            PageSight::Blank(hash) => {
                let nothing = PageText { text: String::new(), end: PageEnd::Whole };
                self.keeping.keep(&[at], hash, &packed(&nothing)?);
                return Ok(());
            }
            PageSight::Undrawn(reason) => {
                self.keeping.refuse(&[at], ContentHash::default(), &reason);
                return Ok(());
            }
        };
        if let Some(same) = self.at_reader.iter_mut().find(|one| one.picture == hash) {
            same.pages.push(at);
            return Ok(());
        }
        if let Some(known) = self.keeping.known(&hash)? {
            self.keeping.keep(&[at], hash, &known);
            return Ok(());
        }
        let looked = self.reader.look(at.view.task(), picture);
        self.at_reader.push(AtReader { pages: vec![at], picture: hash, looked });
        Ok(())
    }

    fn awaits_the_bench(&self) -> bool {
        let places_free = !full(&self.at_reader, self.reader.places());
        self.at_reader.is_empty() || (places_free && self.bench.state() == BenchState::Bare)
    }

    fn tell(&mut self) {
        self.heard = self.keeping.now();
        let tokens = self.reader.at_work().iter().map(|page| u64::from(page.tokens)).fold(0, u64::saturating_add);
        (self.hear)(PagesHeard { read: self.keeping.count(), at_work: wide(self.at_reader.len()), tokens });
    }
}

fn full(at_reader: &[AtReader], places: ReadingPlaces) -> bool {
    let alone = at_reader.iter().flat_map(|one| &one.pages).any(PageAt::alone);
    alone || at_reader.len() >= at(places.count)
}

fn control() -> Result<Picture, Damaged> {
    let blank = [CONTROL_SHADE].repeat(at(CONTROL_SIDE.saturating_mul(CONTROL_SIDE).saturating_mul(PIXEL_BYTES)));
    Picture::new(CONTROL_SIDE, CONTROL_SIDE, blank)
}

fn awaits(looked: &PageLooked, patience: Duration) -> bool {
    looked.as_ref().is_ok_and(|pending| !pending.arrived(patience))
}

fn answered(loan: &Loan<dyn PageReader>, looked: PageLooked) -> Result<Result<PageText, WorkerFault>, ReadingHalt> {
    while awaits(&looked, PAGE_LOOK) {
        loan.recalled().map_or(Ok(()), |why| Err(ReadingHalt::Said(why)))?;
    }
    Ok(looked.and_then(Submitted::finish))
}
