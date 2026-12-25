use std::error::Error;
use std::io;
use std::sync::{Mutex, MutexGuard, TryLockError};
use std::time::Duration;

use sift_core::page::PageTask;
use sift_core::time::{Clock, Deadline};
use sift_proto::message::{Message, Model};
use sift_proto::page::Picture;
use sift_proto::reading::SIGN_EVERY;
use sift_proto::stream::send;

use crate::listening::{CallerAt, CallerService};
use crate::pages::PageServing;
use crate::reading::{PagePlaces, PageStep};
use crate::serve::BROKEN;
use crate::session::Breakdown;
use crate::tether::Vigil;

pub const READER_TURN: Duration = Duration::from_secs(20);
const PLACES_LOOK: Duration = Duration::from_millis(50);
const READS_ELSEWHERE: &str =
    "the reading model on this address reads for another engine: ask again when that one has left";

pub type SharedPlaces = Box<dyn PagePlaces + Send>;
pub type LoadFault = Box<dyn Error + Send + Sync>;
pub type LoadedPlaces = Result<ReadyPlaces, LoadFault>;
pub type PlacesLoader = Box<dyn Fn() -> LoadedPlaces + Send + Sync>;

#[must_use]
pub fn accompanied(beside: &[&str]) -> String {
    if beside.is_empty() { String::new() } else { format!(", with {}", beside.join(" and ")) }
}

pub struct ReadyPlaces {
    pub places: SharedPlaces,
    pub described: Model,
}

pub struct ReadingService {
    places: Mutex<Option<SharedPlaces>>,
    anew: PlacesLoader,
    described: Model,
    vigil: Option<Vigil>,
}

struct WatchedPlaces<'a> {
    places: &'a mut SharedPlaces,
    vigil: Option<&'a Vigil>,
    spent: bool,
}

impl WatchedPlaces<'_> {
    fn run<T>(&mut self, call: impl FnOnce(&mut SharedPlaces) -> Result<T, Breakdown>) -> Result<T, Breakdown> {
        let running = self.vigil.map(Vigil::running);
        let answered = call(self.places);
        drop(running);
        self.spent |= answered.as_ref().err().is_some_and(|error| !error.harmless());
        answered
    }
}

impl PagePlaces for WatchedPlaces<'_> {
    fn fill(&mut self, place: usize, task: PageTask, picture: &Picture) -> Result<(), Breakdown> {
        self.run(|places| places.fill(place, task, picture))
    }

    fn step(&mut self, at_work: &[usize]) -> Result<Vec<PageStep>, Breakdown> {
        self.run(|places| places.step(at_work))
    }

    fn free(&mut self, place: usize) {
        self.places.free(place);
    }

    fn taken_a_turn(&self) -> usize {
        self.places.taken_a_turn()
    }
}

impl ReadingService {
    pub fn load(anew: PlacesLoader) -> Result<Self, LoadFault> {
        let ReadyPlaces { places, described } = anew()?;
        Ok(Self { places: Mutex::new(Some(places)), anew, described, vigil: None })
    }

    fn turn(&self, clock: &dyn Clock) -> Option<MutexGuard<'_, Option<SharedPlaces>>> {
        let deadline = Deadline::within(clock, READER_TURN);
        loop {
            match self.places.try_lock() {
                Ok(held) => return Some(held),
                Err(TryLockError::Poisoned(broken)) => return Some(broken.into_inner()),
                Err(TryLockError::WouldBlock) if deadline.passed(clock) => return None,
                Err(TryLockError::WouldBlock) => clock.rest(PLACES_LOOK),
            }
        }
    }

    fn loaded(&self, held: Option<SharedPlaces>) -> Result<SharedPlaces, LoadFault> {
        if let Some(places) = held {
            return Ok(places);
        }
        let running = self.vigil.as_ref().map(Vigil::running);
        let anew = (self.anew)();
        drop(running);
        anew.map(|ready| ready.places)
    }
}

impl CallerService for ReadingService {
    fn watch(&mut self, vigil: Vigil) {
        vigil.attend();
        self.vigil = Some(vigil);
    }

    fn device(&self) -> &str {
        &self.described.device
    }

    fn attend(&self, caller: &CallerAt<'_>) -> io::Result<()> {
        let mut talking = caller.link.clone();
        let Some(mut held) = self.turn(caller.clock.as_ref()) else {
            caller.journal.note_caller("a caller was turned away: the model reads for another engine");
            return send(&mut talking, &Message::Failed { id: 0, reason: READS_ELSEWHERE.to_owned() });
        };
        let mut places = match self.loaded(held.take()) {
            Ok(places) => places,
            Err(error) => {
                caller.journal.note_run(&format!("the reading model was not loaded anew: {error}"));
                return send(&mut talking, &Message::Failed { id: 0, reason: BROKEN.to_owned() });
            }
        };
        caller.link.settle(Some(caller.patience.silent), Some(caller.patience.reply))?;
        let mut watched = WatchedPlaces { places: &mut places, vigil: self.vigil.as_ref(), spent: false };
        let serving = PageServing {
            decoder: &mut watched,
            described: &self.described,
            journal: Some(caller.journal),
            sign_every: SIGN_EVERY,
        };
        let answered = serving.answer(caller.link.clone(), &mut talking);
        *held = if watched.spent { None } else { Some(places) };
        answered
    }
}
