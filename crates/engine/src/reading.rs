use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use sift_core::held::{awaited, locked};
use sift_core::time::{Clock, Moment};
use sift_index::collection::Collection;
use sift_sched::pool::unbroken;
use sift_sync::folder::Folder;
use sift_sync::lent::Lent;
use sift_sync::{Drawers, PagesErrand, PagesHeard, PagesReport, ReadingPlan};

use crate::fault::Fault;
use crate::jobs::Jobs;
use crate::lending::{Borrower, Lender, Lending, LentFrom, LentModel, YIELDED, lent};
use crate::local::Local;
use crate::models::PagesRead;
use crate::orders::Orders;
use crate::reply::STOPPED_READING;
use crate::setup::Setup;
use crate::starter::Starter;
use crate::turns::{PagesTurn, TurnAsked, TurnBook, cut_off, restarts};

const TURN_SPAN: Duration = Duration::from_mins(5);
const QUIET_LOOK: Duration = Duration::from_secs(1);
const NO_READER_SET: &str = "no reading model is set any more: the pages wait";
const UNPLACED: &str = "what was read is not found yet, and the next `sift sync` puts it in place";
const NO_LONGER_THERE: &str = "the collection was removed: its pages are read no further";

#[derive(Default)]
struct StillReading {
    threads: Mutex<usize>,
    released: Condvar,
}

struct CountedThread {
    still: Arc<StillReading>,
}

impl CountedThread {
    fn among(still: &Arc<StillReading>) -> Self {
        let mut threads = locked(&still.threads);
        *threads = threads.saturating_add(1);
        drop(threads);
        Self { still: Arc::clone(still) }
    }
}

impl Drop for CountedThread {
    fn drop(&mut self) {
        let mut threads = locked(&self.still.threads);
        *threads = threads.saturating_sub(1);
        drop(threads);
        self.still.released.notify_all();
    }
}

struct ReadingThread {
    readings: Arc<Readings>,
    _counted: CountedThread,
}

impl ReadingThread {
    fn run(self) {
        while self.readings.go_on() {}
    }
}

pub(crate) struct Readings {
    book: Mutex<TurnBook>,
    changed: Condvar,
    still: Arc<StillReading>,
    jobs: Arc<Jobs>,
    orders: Arc<Orders>,
    clock: Arc<dyn Clock>,
    starter: Starter,
}

struct PagesAt {
    name: String,
    local: Arc<Local>,
    folder: Folder,
    drawers: Drawers,
    slot: Arc<PagesRead>,
}

impl PagesAt {
    fn place(&self, jobs: &Arc<Jobs>, orders: &Orders) -> Result<Option<PagesTurn>, Fault> {
        let Self { name, local, .. } = self;
        let totals = || local.collection.snapshot().manifest().totals;
        let (before, setup) = (totals(), Arc::clone(&locked(&orders.live)));
        let held = matches!(setup.local.get(name), Some(Ok(held)) if Arc::ptr_eq(held, local));
        if before.to_place.pages == 0 || !held {
            return Ok(None);
        }
        if !jobs.stopped() {
            jobs.start(orders.order(&setup, name, local))?;
            keep_quiet(jobs);
        }
        let after = totals();
        if jobs.stopped() && after.to_place.pages > 0 {
            return Ok(Some(ended(STOPPED_READING)));
        }
        Ok((after.waiting.pages > before.waiting.pages).then_some(PagesTurn::Due))
    }
}

struct PagesBorrower {
    readings: Arc<Readings>,
    local: Arc<Local>,
    began: Moment,
    paused: Arc<AtomicBool>,
}

impl Borrower for PagesBorrower {
    fn overtaken(&self) -> Option<&'static str> {
        let Readings { jobs, book, clock, .. } = self.readings.as_ref();
        let wanted = || locked(book).one_due() || self.local.collection.snapshot().manifest().totals.to_place.pages > 0;
        let turn_over = || clock.now().since(self.began) >= TURN_SPAN && wanted();
        let paused = jobs.stopped() || !jobs.quiet(Duration::ZERO) || turn_over();
        self.paused.fetch_or(paused, Ordering::SeqCst);
        paused.then_some(YIELDED)
    }
}

impl Readings {
    pub(crate) fn new(jobs: Arc<Jobs>, orders: Arc<Orders>, clock: Arc<dyn Clock>, starter: Starter) -> Self {
        Self { book: Mutex::default(), changed: Condvar::new(), still: Arc::default(), jobs, orders, clock, starter }
    }

    pub(crate) fn begin(self: &Arc<Self>, asked: impl Iterator<Item = TurnAsked>) {
        let idle = self.update(|book| {
            book.ask(asked);
            book.attend()
        });
        if !idle {
            return;
        }
        let thread = ReadingThread { readings: Arc::clone(self), _counted: CountedThread::among(&self.still) };
        if let Err(error) = (self.starter)("sift-reading".to_owned(), Box::new(move || thread.run())) {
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
        let book = awaited(&self.changed, locked(&self.book), patience, open);
        if self.jobs.stopped() && book.open(name) { Some(ended(STOPPED_READING)) } else { book.turn(name).cloned() }
    }

    pub(crate) fn stop(&self, patience: Duration) -> bool {
        self.jobs.stop();
        let book = locked(&self.book);
        self.changed.notify_all();
        drop(book);
        let ended = *awaited(&self.still.released, locked(&self.still.threads), patience, |threads| *threads > 0) == 0;
        locked(&self.book).abandon(STOPPED_READING);
        ended
    }

    fn update<T>(&self, change: impl FnOnce(&mut TurnBook) -> T) -> T {
        let changed = change(&mut locked(&self.book));
        self.changed.notify_all();
        changed
    }

    fn go_on(self: &Arc<Self>) -> bool {
        keep_quiet(&self.jobs);
        let stopped = self.jobs.stopped();
        let next = self.update(|book| {
            if stopped {
                book.abandon(STOPPED_READING);
            }
            book.next()
        });
        let Some(name) = next else { return false };
        let turn = unbroken(|| self.pages_at(&name).map_or_else(|over| over, |pages| self.read_on(&pages)));
        let turn = turn.unwrap_or_else(|lost| ended(&lost.to_string()));
        self.update(|book| book.settle(&name, turn));
        true
    }

    fn read_on(self: &Arc<Self>, pages: &PagesAt) -> PagesTurn {
        let read = self.read(pages);
        if read == PagesTurn::Due && !self.jobs.quiet(Duration::ZERO) {
            return read;
        }
        let placed = pages.place(&self.jobs, &self.orders);
        placed.map_or_else(|fault| ended(&format!("{UNPLACED}: {fault}")), |turn| turn.unwrap_or(read))
    }

    fn pages_at(&self, name: &str) -> Result<PagesAt, PagesTurn> {
        let setup = Arc::clone(&locked(&self.orders.live));
        let slot = match lending(&setup, name) {
            Lending::Model(LentModel { model, .. }) => model,
            Lending::Gone(why) => return Err(ended(&why)),
        };
        slot.agents.begin();
        let local = match setup.local.get(name) {
            Some(Ok(local)) => local,
            Some(Err(fault)) => return Err(ended(&fault.to_string())),
            None => return Err(ended(NO_LONGER_THERE)),
        };
        let folder = Folder::new(setup.folder(name));
        Ok(PagesAt { name: name.to_owned(), local: Arc::clone(local), folder, drawers: setup.drawers.clone(), slot })
    }

    fn read(self: &Arc<Self>, pages: &PagesAt) -> PagesTurn {
        let collection: &Collection = &pages.local.collection;
        let (live, name) = (Arc::clone(&self.orders.live), pages.name.clone());
        let lender: Lender<PagesRead> = Arc::new(move || lending(&locked(&live), &name));
        let paused = Arc::new(AtomicBool::new(false));
        let borrower = PagesBorrower {
            readings: Arc::clone(self),
            local: Arc::clone(&pages.local),
            began: self.clock.now(),
            paused: Arc::clone(&paused),
        };
        let Lent { model: read_by, recall } = match lent(Arc::clone(&lender), Box::new(borrower)) {
            Ok(taken) => taken,
            Err(why) => return ended(&why.to_string()),
        };
        let plan = ReadingPlan {
            looker: Arc::clone(&read_by.looker),
            model: read_by.model,
            longest: read_by.longest,
            recall,
            drawers: pages.drawers.clone(),
        };
        let hear = |heard: PagesHeard| self.update(|book| book.settle(&pages.name, PagesTurn::Underway(heard)));
        let read = PagesErrand { collection, source: &pages.folder, plan: &plan, hear: &hear }.read();
        let anew = matches!(lender(), Lending::Model(lent) if !Arc::ptr_eq(&lent.model, &pages.slot));
        let over = PagesTurn::Over;
        match read {
            Ok(PagesReport { ended: None, left, .. }) => over(left),
            Ok(_) if anew || paused.load(Ordering::SeqCst) => PagesTurn::Due,
            Ok(PagesReport { ended, .. }) => over(ended),
            Err(failure) => ended(&failure.to_string()),
        }
    }
}

pub(crate) fn given_up(readings: &Readings) -> bool {
    let stores = cut_off(&locked(&readings.book), STOPPED_READING);
    let left = |local: &Arc<Local>| {
        let totals = local.collection.snapshot().manifest().totals;
        totals.waiting.pages > 0 || totals.to_place.pages > 0
    };
    stores.iter().any(left)
}

pub(crate) fn restarted(readings: &Readings, name: &str) -> u64 {
    restarts(&locked(&readings.book), name)
}

fn keep_quiet(jobs: &Jobs) {
    while !jobs.quiet(QUIET_LOOK) && !jobs.stopped() {}
}

fn lending(setup: &Setup, name: &str) -> Lending<PagesRead> {
    if !setup.config.collections.contains_key(name) {
        return Lending::Gone(NO_LONGER_THERE.to_owned());
    }
    match &setup.models.readers {
        None => Lending::Gone(NO_READER_SET.to_owned()),
        Some(Ok(pages)) => Lending::Model(LentModel {
            model: Arc::clone(pages),
            from: LentFrom::of(&setup.config, &setup.config.reader),
        }),
        Some(Err(why)) => Lending::Gone(why.to_string()),
    }
}

fn ended(why: &str) -> PagesTurn {
    PagesTurn::Over(Some(why.to_owned()))
}
