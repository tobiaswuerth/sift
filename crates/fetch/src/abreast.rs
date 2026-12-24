use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use sift_core::held::locked;
use sift_core::time::Deadline;
use sift_sched::pool::{Lost, alongside};
use sift_store::failure::Failure;
use sift_store::lock::Lock;

use crate::fetch::{Fetching, LOCK_SUFFIX, Load, LoadFile};
use crate::progress::{Headway, Hearer, LoadTally, Onlooker};
use crate::staged::Staging;
use crate::transport::host;
use crate::unfetched::{Marred, Unfetched};

pub const FILES_AT_ONCE: usize = 8;
pub const TO_A_HOST: usize = 4;

#[derive(Clone, Copy)]
pub struct LoadOrder<'a> {
    pub fetching: Fetching<'a>,
    pub load: &'a dyn Load,
}

struct LoadReached {
    left: usize,
    ended: Option<Result<PathBuf, Unfetched>>,
}

struct LoadUnderway<'a> {
    order: LoadOrder<'a>,
    place: PathBuf,
    stage: PathBuf,
    tally: LoadTally<'a>,
    reached: Mutex<LoadReached>,
    _lock: Lock,
}

enum Begun<'a> {
    Here(PathBuf),
    Underway(Box<LoadUnderway<'a>>),
}

struct FileErrand<'a> {
    underway: &'a LoadUnderway<'a>,
    share: Box<dyn LoadFile + 'a>,
}

struct Ledger<'a> {
    waiting: Vec<FileErrand<'a>>,
    busy: BTreeMap<String, usize>,
}

struct DiskRoom {
    promised: u64,
}

impl DiskRoom {
    fn promise(&mut self, order: &LoadOrder<'_>, stage: &Path) -> Result<(), Unfetched> {
        let Fetching { files, places, .. } = order.fetching;
        let needed = self.promised.saturating_add(order.load.room(files, stage)?);
        let free = files.free(places.staging)?;
        if free < needed {
            return Err(Unfetched::Cramped { folder: places.staging.to_owned(), needed, free });
        }
        self.promised = needed;
        Ok(())
    }
}

impl<'a> LoadOrder<'a> {
    fn whole(&self, place: &Path) -> Result<bool, Unfetched> {
        let Fetching { files, clock, checking, .. } = self.fetching;
        self.load.whole(files, place, Deadline::within(clock, checking))
    }

    fn lock(&self) -> Result<Lock, Unfetched> {
        let label = || self.load.label().to_owned();
        Lock::file(&self.fetching.places.staging.join(format!("{}{LOCK_SUFFIX}", self.load.folder()))).map_err(
            |failure| {
                let owned = matches!(failure, Failure::Owned(_));
                if owned { Unfetched::Busy { label: label() } } else { Unfetched::Stored(failure) }
            },
        )
    }

    fn begin(self, room: &mut DiskRoom, hearer: &'a dyn Hearer) -> Result<Begun<'a>, Unfetched> {
        let Self { fetching, load } = self;
        let place = fetching.places.shelf.join(load.folder());
        if self.whole(&place)? {
            return Ok(Begun::Here(place));
        }
        let lock = self.lock()?;
        if self.whole(&place)? {
            return Ok(Begun::Here(place));
        }
        let stage = fetching.places.staging.join(load.folder());
        room.promise(&self, &stage)?;
        let shares = load.shares();
        let length = shares.iter().map(|share| share.arriving()).fold(0, u64::saturating_add);
        let tally = LoadTally::begin(load.label(), length, fetching.clock, hearer);
        tally.tell(Headway::Arriving);
        let reached = Mutex::new(LoadReached { left: shares.len(), ended: None });
        Ok(Begun::Underway(Box::new(LoadUnderway { order: self, place, stage, tally, reached, _lock: lock })))
    }

    fn placed(&self, stage: &Path, place: &Path) -> Result<PathBuf, Unfetched> {
        let Fetching { files, clock, checking, .. } = self.fetching;
        let proof = self.load.prove(files, stage, Deadline::within(clock, checking));
        if matches!(proof, Err(Unfetched::Marred { .. })) {
            files.erase(stage)?;
        }
        proof?;
        files.erase(place)?;
        files.rename(stage, place)?;
        files.settle(self.fetching.places.shelf)?;
        Ok(place.to_owned())
    }
}

impl LoadUnderway<'_> {
    fn fetch(&self, share: &dyn LoadFile) -> Result<(), Unfetched> {
        if locked(&self.reached).ended.is_some() {
            return Ok(());
        }
        let Fetching { files, transport, clock, patience, .. } = self.order.fetching;
        let place = self.stage.join(share.name());
        self.tally.start();
        share.stage(&Staging { files, transport, clock, patience }, &place, &self.tally)?;
        let mut holding = place.ancestors().skip(1).take_while(|folder| folder.starts_with(&self.stage));
        Ok(holding.try_for_each(|folder| files.settle(folder))?)
    }

    fn end(&self, outcome: Result<(), Unfetched>) {
        let mut reached = locked(&self.reached);
        reached.left = reached.left.saturating_sub(1);
        if let Err(unfetched) = outcome {
            reached.ended.get_or_insert(Err(unfetched));
        }
        if reached.left == 0 {
            let ended = reached.ended.take().unwrap_or_else(|| self.order.placed(&self.stage, &self.place));
            self.tally.tell(if ended.is_ok() { Headway::Whole } else { Headway::Stopped });
            reached.ended = Some(ended);
        }
    }
}

impl<'a> Begun<'a> {
    fn errands(&'a self) -> Vec<FileErrand<'a>> {
        let Self::Underway(underway) = self else { return Vec::new() };
        underway.order.load.shares().into_iter().map(|share| FileErrand { underway, share }).collect()
    }

    fn outcome(self, lost: Option<&Lost>) -> Result<PathBuf, Unfetched> {
        let underway = match self {
            Self::Here(place) => return Ok(place),
            Self::Underway(underway) => underway,
        };
        let cause = lost.map_or_default(Lost::to_string);
        let broken = Unfetched::Marred { file: underway.order.load.label().to_owned(), how: Marred::Broken { cause } };
        locked(&underway.reached).ended.take().unwrap_or(Err(broken))
    }
}

impl<'a> Ledger<'a> {
    fn next(&mut self) -> Option<FileErrand<'a>> {
        let open =
            |errand: &FileErrand<'_>| self.busy.get(host(errand.share.address())).is_none_or(|busy| *busy < TO_A_HOST);
        let at = self.waiting.iter().position(open)?;
        let errand = self.waiting.remove(at);
        let busy = self.busy.entry(host(errand.share.address()).to_owned()).or_default();
        *busy = busy.saturating_add(1);
        Some(errand)
    }

    fn free(&mut self, errand: &FileErrand<'_>) {
        self.busy.entry(host(errand.share.address()).to_owned()).and_modify(|busy| *busy = busy.saturating_sub(1));
    }
}

fn work(ledger: &Mutex<Ledger<'_>>) {
    let next = || locked(ledger).next();
    while let Some(errand) = next() {
        let outcome = errand.underway.fetch(errand.share.as_ref());
        locked(ledger).free(&errand);
        errand.underway.end(outcome);
    }
}

fn carried<'a>(begun: &'a [Result<Begun<'a>, Unfetched>], at_once: usize) -> Option<Lost> {
    let mut waiting: Vec<FileErrand<'a>> = begun.iter().flatten().flat_map(Begun::errands).collect();
    waiting.sort_by_key(|errand| Reverse(errand.share.arriving()));
    let ledger = Mutex::new(Ledger { waiting, busy: BTreeMap::new() });
    alongside("sift-fetch", vec![|| work(&ledger); at_once], |_refused| ()).jobs.into_iter().find_map(Result::err)
}

pub fn abreast(
    orders: &[LoadOrder<'_>],
    at_once: usize,
    onlooker: &mut dyn Onlooker,
) -> Vec<Result<PathBuf, Unfetched>> {
    let onlooker = Mutex::new(onlooker);
    let mut room = DiskRoom { promised: 0 };
    let begun: Vec<_> = orders.iter().map(|order| order.begin(&mut room, &onlooker)).collect();
    let lost = carried(&begun, at_once);
    begun.into_iter().map(|begun| begun?.outcome(lost.as_ref())).collect()
}
