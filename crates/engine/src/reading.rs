use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use sift_core::held::{awaited, locked};
use sift_core::time::{Clock, Moment};
use sift_encode::PageReader;
use sift_index::collection::Collection;
use sift_sync::folder::Folder;
use sift_sync::{Drawers, PagesErrand, PagesHeard, PagesReport, ReadingPlan};

use crate::jobs::Jobs;
use crate::lending::{Borrowed, Borrower, Lender, Lending};
use crate::model::ModelSlot;
use crate::setup::{Local, Setup};
use crate::starter::Starter;
use crate::turns::{PagesTurn, TurnBook};

const TURN_SPAN: Duration = Duration::from_mins(5);
const QUIET_LOOK: Duration = Duration::from_secs(1);
const STOPPED_READING: &str = "the engine was stopped while pages were read: `sift sync` goes on with them";
const NO_READER_SET: &str = "no reading model is set any more: the pages wait";
const NO_LONGER_THERE: &str = "the collection was removed: its pages are read no further";

pub(crate) struct Readings {
    book: Mutex<TurnBook>,
    changed: Condvar,
    jobs: Arc<Jobs>,
    live: Arc<Mutex<Arc<Setup>>>,
    clock: Arc<dyn Clock>,
    starter: Starter,
}

struct PagesAt {
    name: String,
    local: Arc<Local>,
    folder: Folder,
    drawers: Drawers,
    slot: Arc<ModelSlot<dyn PageReader>>,
}

struct PagesBorrower {
    readings: Arc<Readings>,
    began: Moment,
    paused: Arc<AtomicBool>,
}

impl Borrower for PagesBorrower {
    fn overtaken(&self) -> bool {
        let Readings { jobs, book, clock, .. } = self.readings.as_ref();
        let turn_over = || clock.now().since(self.began) >= TURN_SPAN && locked(book).one_due();
        let paused = jobs.stopped() || !jobs.quiet(Duration::ZERO) || turn_over();
        self.paused.fetch_or(paused, Ordering::SeqCst);
        paused
    }
}

impl Readings {
    pub(crate) fn new(jobs: Arc<Jobs>, live: Arc<Mutex<Arc<Setup>>>, clock: Arc<dyn Clock>, starter: Starter) -> Self {
        Self { book: Mutex::default(), changed: Condvar::new(), jobs, live, clock, starter }
    }

    pub(crate) fn begin(self: &Arc<Self>, names: impl Iterator<Item = String>) {
        let idle = self.update(|book| {
            book.ask(names);
            book.attend()
        });
        if !idle {
            return;
        }
        let readings = Arc::clone(self);
        let work = move || while readings.go_on() {};
        if let Err(error) = (self.starter)("sift-reading".to_owned(), Box::new(work)) {
            self.update(|book| {
                book.abandon(&format!("no thread could be started to read pages: {error}"));
                book.leave();
            });
        }
    }

    pub(crate) fn attended(&self) -> bool {
        locked(&self.book).attended()
    }

    pub(crate) fn turn(&self, name: &str, patience: Duration) -> Option<PagesTurn> {
        let open = |book: &mut TurnBook| !self.jobs.stopped() && book.open(name);
        awaited(&self.changed, locked(&self.book), patience, open).turn(name).cloned()
    }

    pub(crate) fn stop(&self, patience: Duration) {
        self.jobs.stop();
        let book = locked(&self.book);
        self.changed.notify_all();
        awaited(&self.changed, book, patience, |book| book.attended()).abandon(STOPPED_READING);
    }

    fn update<T>(&self, change: impl FnOnce(&mut TurnBook) -> T) -> T {
        let changed = change(&mut locked(&self.book));
        self.changed.notify_all();
        changed
    }

    fn go_on(self: &Arc<Self>) -> bool {
        while !self.jobs.quiet(QUIET_LOOK) && !self.jobs.stopped() {}
        let stopped = self.jobs.stopped();
        let next = self.update(|book| {
            if stopped {
                book.abandon(STOPPED_READING);
            }
            book.next()
        });
        let Some(name) = next else { return false };
        let turn = self.pages_at(&name).map_or_else(|over| over, |pages| self.read(&pages));
        self.update(|book| book.settle(&name, turn));
        true
    }

    fn pages_at(&self, name: &str) -> Result<PagesAt, PagesTurn> {
        let setup = Arc::clone(&locked(&self.live));
        let slot = match lending(&setup, name) {
            Lending::Slot(slot) => slot,
            Lending::Gone(why) => return Err(ended(why)),
        };
        let Some(Ok(local)) = setup.local.get(name) else { return Err(ended(NO_LONGER_THERE)) };
        let folder = Folder::new(setup.folder(name));
        Ok(PagesAt { name: name.to_owned(), local: Arc::clone(local), folder, drawers: setup.drawers.clone(), slot })
    }

    fn read(self: &Arc<Self>, pages: &PagesAt) -> PagesTurn {
        let collection: &Collection = &pages.local.collection;
        let (live, name) = (Arc::clone(&self.live), pages.name.clone());
        let lender: Lender<dyn PageReader> = Arc::new(move || lending(&locked(&live), &name));
        let paused = Arc::new(AtomicBool::new(false));
        let borrower =
            PagesBorrower { readings: Arc::clone(self), began: self.clock.now(), paused: Arc::clone(&paused) };
        let loan = Borrowed::from(Arc::clone(&lender), Box::new(borrower));
        let plan = ReadingPlan { reader: Arc::new(loan), drawers: pages.drawers.clone() };
        let hear = |heard: PagesHeard| self.update(|book| book.settle(&pages.name, PagesTurn::Underway(heard)));
        let read = PagesErrand { collection, source: &pages.folder, plan: &plan, hear: &hear }.read();
        let anew = matches!(lender(), Lending::Slot(slot) if !Arc::ptr_eq(&slot, &pages.slot));
        match read {
            Ok(PagesReport { ended: None, left, .. }) => PagesTurn::Over(left),
            Ok(_) if anew || paused.load(Ordering::SeqCst) => PagesTurn::Due,
            Ok(PagesReport { ended, .. }) => PagesTurn::Over(ended),
            Err(failure) => ended(&failure.to_string()),
        }
    }
}

fn lending(setup: &Setup, name: &str) -> Lending<dyn PageReader> {
    if !setup.config.collections.contains_key(name) {
        return Lending::Gone(NO_LONGER_THERE);
    }
    setup.models.readers.clone().map_or(Lending::Gone(NO_READER_SET), Lending::Slot)
}

fn ended(why: &str) -> PagesTurn {
    PagesTurn::Over(Some(why.to_owned()))
}
