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
use sift_encode::{LinkLost, Submitted, WorkerFault};
use sift_proto::page::{PIXEL_BYTES, Picture};
use sift_proto::reading::PageText;
use sift_store::failure::Failure;

use super::bench::{BenchState, PAGE_LOOK, PAGE_TRIES, PageAt, PageBench, PageDrawn, PageSight};
use super::halt::ReadingHalt;
use super::keeping::{Keeping, count_loss, losses_counted, packed};
use super::witness::{Witness, WrittenPage};
use crate::lent::Recall;
use crate::losses::PageLosses;
use crate::report::{AgentLosses, LostWork, PagesHeard};

const HEARD_EVERY: Duration = Duration::from_secs(1);
const CONTROL_SIDE: u32 = 64;
const CONTROL_SHADE: u8 = u8::MAX;
const ENDED_BY_A_PAGE: &str = "ended the reading model";
const ENDED_BY_ANY: &str = "the reading model ends on a blank page too, so no page is blamed";
const UNPROVEN: &str = "the reading model ended on every page it had to write for, so no page is blamed and all wait";
const UNREAD_SINCE: &str = "no page was read since, so none is blamed and all wait";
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
    put_off: bool,
}

pub(super) struct ReadingDesk<'a> {
    pub(super) bench: &'a PageBench,
    pub(super) recall: &'a Recall,
    pub(super) looker: Arc<PageLooker>,
    pub(super) keeping: Keeping<'a>,
    pub(super) hear: &'a (dyn Fn(PagesHeard) + Sync),
    pub(super) at_reader: Vec<AtReader>,
    pub(super) doubts: Doubts,
    pub(super) losses: PageLosses,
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
            if self.losses.eased() || self.keeping.now().since(self.heard) >= HEARD_EVERY {
                self.tell();
            }
            self.keeping.publish_due()?;
            match self.bench.state() {
                BenchState::Closed => return Ok(None),
                BenchState::Over if self.at_reader.is_empty() && !self.doubts.put_off => {
                    return Ok(self.doubts.unproven.first().map(|one| unproven(&one.fault)));
                }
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
            None if (crowded || self.doubts.put_off) && self.at_reader.is_empty() => nap(PAGE_LOOK),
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
            let looked = looked.and_then(Submitted::finish);
            note_loss(self, &looked);
            if matches!(looked, Ok(_) | Err(WorkerFault::Refused(_))) {
                self.losses.answer(pages.iter().map(PageAt::key));
            }
            match looked {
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
        if std::mem::replace(&mut self.doubts.put_off, false) {
            self.judge()?;
        }
        for LostPages { pages, fault } in lost {
            match &fault {
                WorkerFault::Unreachable(reason) => return Err(ReadingHalt::Said(reason.clone())),
                WorkerFault::Crowded | WorkerFault::NotNow(_) => {
                    put_back(self.bench, pages);
                    continue;
                }
                WorkerFault::Ended(_) | WorkerFault::Lost(_) | WorkerFault::Refused(_) => {}
            }
            self.doubts.witness.end();
            let run = |page: PageAt| PageAt { runs: page.runs.after(&fault), ..page };
            let (blamed, again): (Vec<PageAt>, Vec<PageAt>) =
                pages.into_iter().map(run).partition(|page| page.runs.reach(PAGE_TRIES));
            for page in again.iter().filter(|page| page.runs.lost > 0) {
                self.losses.hold(page.key(), page.runs.lost);
            }
            self.losses.answer(blamed.iter().map(PageAt::key));
            put_back(self.bench, again);
            if matches!(fault, WorkerFault::Lost(_)) {
                self.tell();
            }
            if !blamed.is_empty() {
                self.prove(&fault)?;
                self.doubts.unproven.push(LostPages { pages: blamed, fault });
                self.judge()?;
            }
        }
        if self.doubts.witness.wrote_since_a_page_began_to_fail() {
            self.losses.answer_witness();
            refuse(&mut self.keeping, std::mem::take(&mut self.doubts.unproven));
        }
        Ok(())
    }

    fn judge(&mut self) -> Result<(), ReadingHalt> {
        if self.doubts.witness.wrote_since_a_page_began_to_fail() {
            return Ok(());
        }
        let Some(page) = self.doubts.witness.page() else {
            let full = self.doubts.unproven.first().filter(|_| self.doubts.unproven.len() >= MOST_UNPROVEN);
            return full.map_or(Ok(()), |lost| Err(ReadingHalt::Said(unproven(&lost.fault))));
        };
        if !self.looker.outliner.standing().roomy {
            self.doubts.put_off = true;
            return Ok(());
        }
        let WrittenPage { picture, hash } = page.clone();
        let wordless = |why: &dyn Display| ReadingHalt::Said(format!("{WITHOUT_WORDS}: {why}"));
        let looked = answered(self.recall, self.looker.look(picture))?;
        note_loss(self, &looked);
        let seen = match looked {
            Ok(seen) => seen,
            Err(WorkerFault::Unreachable(reason) | WorkerFault::Ended(reason)) => {
                return Err(ReadingHalt::Said(reason));
            }
            Err(WorkerFault::Crowded | WorkerFault::NotNow(_)) => {
                self.doubts.put_off = true;
                return Ok(());
            }
            Err(fault @ WorkerFault::Lost(_)) => return lose_witness(self, &fault),
            Err(fault @ WorkerFault::Refused(_)) => return Err(wordless(&fault)),
        };
        self.doubts.witness.hear(&hash, Some(&seen));
        if seen.lettered() { Ok(()) } else { Err(wordless(&WORDLESS)) }
    }

    fn prove(&mut self, fault: &WorkerFault) -> Result<(), ReadingHalt> {
        let unblamed = || ReadingHalt::Said(format!("{ENDED_BY_ANY}: {fault}"));
        let control = control().map_err(|Damaged| unblamed())?;
        let looked = answered(self.recall, self.looker.look(control))?;
        note_loss(self, &looked);
        match looked {
            Ok(_)
            | Err(WorkerFault::Refused(_) | WorkerFault::Crowded | WorkerFault::NotNow(_) | WorkerFault::Lost(_)) => {
                Ok(())
            }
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
                self.losses.answer(std::iter::once(at.key()));
                self.keeping.keep(&[at], hash, &packed(&nothing)?);
                return Ok(());
            }
            PageSight::Undrawn(reason) => {
                self.losses.answer(std::iter::once(at.key()));
                self.keeping.refuse(&[at], ContentHash::default(), &reason);
                return Ok(());
            }
        };
        if let Some(same) = self.at_reader.iter_mut().find(|one| one.picture == hash) {
            same.pages.push(at);
            return Ok(());
        }
        if let Some(known) = self.keeping.known(&hash)? {
            self.losses.answer(std::iter::once(at.key()));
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
        let (read, at_work) = (self.keeping.count(), wide(self.at_reader.len()));
        let restarts = losses_counted(&self.keeping);
        (self.hear)(PagesHeard { read, at_work, restarts, losses: self.losses.held() });
    }
}

fn note_loss(desk: &mut ReadingDesk<'_>, looked: &Result<PageText, WorkerFault>) {
    if let Err(WorkerFault::Lost(link)) = looked
        && desk.losses.part(link)
    {
        count_loss(&desk.keeping);
    }
}

fn lose_witness(desk: &mut ReadingDesk<'_>, fault: &WorkerFault) -> Result<(), ReadingHalt> {
    if desk.losses.lose_witness() >= PAGE_TRIES {
        return Err(ReadingHalt::Said(unproven(fault)));
    }
    desk.doubts.put_off = true;
    desk.tell();
    Ok(())
}

fn put_back(bench: &PageBench, pages: Vec<PageAt>) {
    for page in pages {
        bench.repeat(page);
    }
}

fn refuse(keeping: &mut Keeping<'_>, unproven: Vec<LostPages>) {
    for LostPages { pages, fault } in unproven {
        keeping.refuse(&pages, keeping.by().model, &given_up(&fault));
    }
}

fn unproven(fault: &WorkerFault) -> String {
    if matches!(fault, WorkerFault::Lost(_)) {
        return format!("{}: {UNREAD_SINCE}", given_up(fault));
    }
    format!("{UNPROVEN}: {fault}")
}

fn given_up(fault: &WorkerFault) -> String {
    if let WorkerFault::Lost(LinkLost { agent, .. }) = fault {
        return AgentLosses { agent: agent.clone(), times: PAGE_TRIES }.over(LostWork::Page);
    }
    format!("{ENDED_BY_A_PAGE} {PAGE_TRIES} times: {fault}")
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
