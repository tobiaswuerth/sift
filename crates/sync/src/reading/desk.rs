use std::fmt::Display;
use std::sync::Arc;
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::held::nap;
use sift_core::num::{at, wide};
use sift_core::page::PageEnd;
use sift_core::time::Moment;
use sift_core::wire::Damaged;
use sift_encode::paging::PageLooker;
use sift_encode::{Submitted, WorkerFault};
use sift_proto::page::{PIXEL_BYTES, Picture};
use sift_proto::reading::PageText;
use sift_store::failure::Failure;

use super::bench::{BenchState, PAGE_LOOK, PAGE_TRIES, PageAt, PageBench, PageDrawn, PageSight};
use super::halt::ReadingHalt;
use super::keeping::{Keeping, packed};
use super::witness::{Witness, WrittenPage};
use crate::lent::Recall;
use crate::report::PagesHeard;

const HEARD_EVERY: Duration = Duration::from_secs(1);
const CONTROL_SIDE: u32 = 64;
const CONTROL_SHADE: u8 = u8::MAX;
const ENDED_BY_A_PAGE: &str = "ended the reading model";
const ENDED_BY_ANY: &str = "the reading model ends on a blank page too, so no page is blamed";
const UNPROVEN: &str = "the reading model ended on every page it had to write for, so no page is blamed and all wait";
const WITHOUT_WORDS: &str = "the reading model no longer writes the text of a page it had read, so no page is blamed";
const WORDLESS: &str = "it answers without a letter";
const MOST_UNPROVEN: usize = 8;
const MOST_GATHERED: usize = 1 << 10;
const MOST_AT_READER: usize = 64;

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

#[derive(Default)]
pub(super) struct Doubts {
    witness: Witness,
    unproven: Vec<LostPages>,
}

pub(super) struct ReadingDesk<'a> {
    pub(super) bench: &'a PageBench,
    pub(super) recall: &'a Recall,
    pub(super) looker: Arc<PageLooker>,
    pub(super) keeping: Keeping<'a>,
    pub(super) hear: &'a (dyn Fn(PagesHeard) + Sync),
    pub(super) at_reader: Vec<AtReader>,
    pub(super) doubts: Doubts,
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
            if (self.recall)().is_some() {
                self.at_reader.clear();
                break;
            }
            self.collect(PAGE_LOOK)?;
        }
        self.keeping.publish()?;
        self.tell();
        Ok(ended)
    }

    fn carried_on(&mut self) -> Result<Option<String>, ReadingHalt> {
        let mut patience = Duration::ZERO;
        loop {
            let lost = self.collect(patience)?;
            if let Some(why) = (self.recall)() {
                return Ok(Some(why));
            }
            self.recover(lost)?;
            self.keeping.publish_due()?;
            if self.keeping.now().since(self.heard) >= HEARD_EVERY {
                self.tell();
            }
            match self.bench.state() {
                BenchState::Closed => return Ok(None),
                BenchState::Over if self.at_reader.is_empty() => return Ok(self.doubts.unproven.first().map(unproven)),
                BenchState::Bare | BenchState::Laden | BenchState::Over => {}
            }
            patience = self.go_on()?;
        }
    }

    fn go_on(&mut self) -> Result<Duration, ReadingHalt> {
        let crowded = full(&self.at_reader, &self.looker);
        let page = if crowded { None } else { self.bench.take(self.at_reader.len()) };
        match page {
            Some(page) => self.begin(page)?,
            None if crowded && self.at_reader.is_empty() => nap(PAGE_LOOK),
            None if self.awaits_the_bench() => self.bench.rest(),
            None => return Ok(PAGE_LOOK),
        }
        Ok(Duration::ZERO)
    }

    fn collect(&mut self, mut patience: Duration) -> Result<Vec<LostPages>, Failure> {
        let mut lost = Vec::new();
        for AtReader { pages, picture, looked } in std::mem::take(&mut self.at_reader) {
            if awaits(&looked, std::mem::take(&mut patience)) {
                self.at_reader.push(AtReader { pages, picture, looked });
                continue;
            }
            match looked.and_then(Submitted::finish) {
                Ok(seen) => {
                    self.doubts.witness.hear(&picture, Some(&seen));
                    self.keeping.keep(&pages, picture, &packed(&seen)?);
                }
                Err(WorkerFault::Refused(reason)) => {
                    self.doubts.witness.hear(&picture, None);
                    self.keeping.refuse(&pages, self.keeping.by().model, &reason);
                }
                Err(fault) => {
                    self.doubts.witness.hear(&picture, None);
                    lost.push(LostPages { pages, fault });
                }
            }
        }
        Ok(lost)
    }

    fn recover(&mut self, lost: Vec<LostPages>) -> Result<(), ReadingHalt> {
        for LostPages { pages, fault } in lost {
            if let WorkerFault::Unreachable(reason) = fault {
                return Err(ReadingHalt::Said(reason));
            }
            let crowded = fault == WorkerFault::Crowded;
            for page in pages.iter().filter(|_| crowded) {
                self.bench.repeat(page.clone());
            }
            if crowded {
                continue;
            }
            self.doubts.witness.end();
            let (blamed, again): (Vec<PageAt>, Vec<PageAt>) = pages.into_iter().partition(PageAt::alone);
            for page in again {
                self.bench.repeat(PageAt { tries: page.tries.saturating_add(1), ..page });
            }
            if !blamed.is_empty() {
                self.prove(&fault)?;
                self.doubts.unproven.push(LostPages { pages: blamed, fault });
                self.judge()?;
            }
        }
        if self.doubts.witness.wrote_since_a_page_began_to_fail() {
            refuse(&mut self.keeping, std::mem::take(&mut self.doubts.unproven));
        }
        Ok(())
    }

    fn judge(&mut self) -> Result<(), ReadingHalt> {
        if self.doubts.witness.wrote_since_a_page_began_to_fail() {
            return Ok(());
        }
        let Some(WrittenPage { picture, hash }) = self.doubts.witness.page() else {
            let full = self.doubts.unproven.first().filter(|_| self.doubts.unproven.len() >= MOST_UNPROVEN);
            return full.map_or(Ok(()), |lost| Err(ReadingHalt::Said(unproven(lost))));
        };
        let wordless = |why: &dyn Display| ReadingHalt::Said(format!("{WITHOUT_WORDS}: {why}"));
        let seen = match answered(self.recall, self.looker.look(picture))? {
            Ok(seen) => seen,
            Err(WorkerFault::Unreachable(reason) | WorkerFault::Ended(reason)) => {
                return Err(ReadingHalt::Said(reason));
            }
            Err(WorkerFault::Crowded) => return Ok(()),
            Err(fault @ WorkerFault::Refused(_)) => return Err(wordless(&fault)),
        };
        self.doubts.witness.hear(&hash, Some(&seen));
        if seen.lettered() { Ok(()) } else { Err(wordless(&WORDLESS)) }
    }

    fn prove(&self, fault: &WorkerFault) -> Result<(), ReadingHalt> {
        let unblamed = || ReadingHalt::Said(format!("{ENDED_BY_ANY}: {fault}"));
        let control = control().map_err(|Damaged| unblamed())?;
        match answered(self.recall, self.looker.look(control))? {
            Ok(_) | Err(WorkerFault::Refused(_) | WorkerFault::Crowded) => Ok(()),
            Err(WorkerFault::Unreachable(reason)) => Err(ReadingHalt::Said(reason)),
            Err(WorkerFault::Ended(_)) => Err(unblamed()),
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
        self.doubts.witness.offer(|| WrittenPage { picture: picture.clone(), hash });
        let looked = self.looker.look(picture);
        self.at_reader.push(AtReader { pages: vec![at], picture: hash, looked });
        Ok(())
    }

    fn awaits_the_bench(&self) -> bool {
        let places_free = !full(&self.at_reader, &self.looker);
        self.at_reader.is_empty() || (places_free && self.bench.state() == BenchState::Bare)
    }

    fn tell(&mut self) {
        self.heard = self.keeping.now();
        (self.hear)(PagesHeard { read: self.keeping.count(), at_work: wide(self.at_reader.len()) });
    }
}

fn refuse(keeping: &mut Keeping<'_>, unproven: Vec<LostPages>) {
    for LostPages { pages, fault } in unproven {
        keeping.refuse(&pages, keeping.by().model, &format!("{ENDED_BY_A_PAGE} {PAGE_TRIES} times: {fault}"));
    }
}

fn unproven(lost: &LostPages) -> String {
    format!("{UNPROVEN}: {}", lost.fault)
}

fn full(at_reader: &[AtReader], looker: &PageLooker) -> bool {
    let pages = || at_reader.iter().flat_map(|one| &one.pages);
    let crowded = at_reader.len() >= MOST_AT_READER || !looker.outliner.standing().roomy;
    pages().any(PageAt::alone) || pages().count() >= MOST_GATHERED || crowded
}

fn control() -> Result<Picture, Damaged> {
    let blank = [CONTROL_SHADE].repeat(at(CONTROL_SIDE.saturating_mul(CONTROL_SIDE).saturating_mul(PIXEL_BYTES)));
    Picture::new(CONTROL_SIDE, CONTROL_SIDE, blank)
}

fn awaits(looked: &PageLooked, patience: Duration) -> bool {
    looked.as_ref().is_ok_and(|pending| !pending.arrived(patience))
}

fn answered(recall: &Recall, looked: PageLooked) -> Result<Result<PageText, WorkerFault>, ReadingHalt> {
    while awaits(&looked, PAGE_LOOK) {
        recall().map_or(Ok(()), |why| Err(ReadingHalt::Said(why)))?;
    }
    Ok(looked.and_then(Submitted::finish))
}
