use std::collections::BTreeMap;
use std::error::Error;
use std::io::{PipeReader, PipeWriter, pipe};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::held::{awaited, locked};
use sift_core::page::PageEnd;
use sift_core::wire::Damaged;
use sift_encode::reader::PageWorker;
use sift_encode::{Greeting, Wires, WorkerPatience};
use sift_proto::message::{Message, Model, ModelWork, Timing};
use sift_proto::page::Picture;
use sift_proto::reading::{PageAtWork, PageMessage, PageText, ReadingPlaces};
use sift_proto::stream::{receive, send};

const LONGEST_WAIT: Duration = Duration::from_secs(8);
const PICTURE_SIDE: u32 = 3;
const PICTURE_BYTES: usize = 27;
const UNKNOWN_PAGE: &str = "the fake reader knows no such page";
const REFUSED_PAGE: &str = "the fake reader refuses this page";
const TAKEN_BACK: &str = "the page was taken back";

#[derive(Clone, Debug)]
pub enum PageLot {
    Read(PageText),
    Refused,
    EndsOnce(PageText),
    Ends,
    Silent,
    Held(PageText),
}

#[must_use]
pub fn whole(text: &str) -> PageText {
    PageText { text: text.to_owned(), end: PageEnd::Whole }
}

#[must_use]
pub fn page_name(file: &str, number: u32) -> String {
    format!("{file} page {number}")
}

pub fn pictured(file: &str, number: u32) -> Result<Picture, Damaged> {
    let mut pixels = ContentHash::of(page_name(file, number).as_bytes()).bytes().to_vec();
    pixels.truncate(PICTURE_BYTES);
    Picture::new(PICTURE_SIDE, PICTURE_SIDE, pixels)
}

#[derive(Default)]
struct Desk {
    lots: BTreeMap<String, PageLot>,
    asked: Vec<String>,
    waiting: BTreeMap<u64, String>,
    most_waiting: usize,
    to: Option<PipeWriter>,
}

impl Desk {
    fn named(&self, picture: &Picture) -> Option<String> {
        self.lots.keys().find(|name| ContentHash::of(name.as_bytes()).bytes().starts_with(picture.pixels())).cloned()
    }

    fn answer(&mut self, id: u64, message: &Message) {
        self.waiting.remove(&id);
        self.say(message);
    }

    fn say(&mut self, message: &Message) {
        if let Some(to) = self.to.as_mut() {
            send(to, message).ok();
        }
    }

    fn take(&mut self, id: u64, picture: &Picture) {
        let Some(name) = self.named(picture) else { return self.answer(id, &refused(id, UNKNOWN_PAGE)) };
        self.asked.push(name.clone());
        self.waiting.insert(id, name.clone());
        self.most_waiting = self.most_waiting.max(self.waiting.len());
        match self.lots.get(&name).cloned() {
            Some(PageLot::Read(text)) => self.answer(id, &seen(id, text)),
            Some(PageLot::EndsOnce(text)) => {
                self.lots.insert(name, PageLot::Read(text));
                self.to = None;
            }
            Some(PageLot::Ends) => self.to = None,
            Some(PageLot::Refused) => self.answer(id, &refused(id, REFUSED_PAGE)),
            Some(PageLot::Silent | PageLot::Held(_)) | None => {}
        }
    }
}

struct ReadingRoom {
    desk: Mutex<Desk>,
    changed: Condvar,
    places: ReadingPlaces,
}

pub struct ReaderFake {
    room: Arc<ReadingRoom>,
}

impl ReaderFake {
    #[must_use]
    pub fn with(places: ReadingPlaces) -> Self {
        Self { room: Arc::new(ReadingRoom { desk: Mutex::default(), changed: Condvar::new(), places }) }
    }

    pub fn page(&self, file: &str, number: u32, lot: PageLot) -> Result<Picture, Damaged> {
        locked(&self.room.desk).lots.insert(page_name(file, number), lot);
        pictured(file, number)
    }

    pub fn let_go(&self, file: &str, number: u32) {
        let name = page_name(file, number);
        let mut desk = locked(&self.room.desk);
        let Some(PageLot::Held(text)) = desk.lots.get(&name).cloned() else { return };
        let found: Vec<u64> = desk.waiting.iter().filter(|(_, held)| **held == name).map(|(id, _)| *id).collect();
        for id in found {
            desk.answer(id, &seen(id, text.clone()));
        }
    }

    pub fn sign(&self, tokens: u32) {
        let mut desk = locked(&self.room.desk);
        let pages = desk.waiting.keys().map(|id| PageAtWork { id: *id, tokens }).collect();
        desk.say(&Message::Page(PageMessage::Alive { pages }));
    }

    #[must_use]
    pub fn asked(&self, count: usize) -> Vec<String> {
        let fewer = |desk: &mut Desk| desk.asked.len() < count;
        awaited(&self.room.changed, locked(&self.room.desk), LONGEST_WAIT, fewer).asked.clone()
    }

    #[must_use]
    pub fn most_side_by_side(&self) -> usize {
        locked(&self.room.desk).most_waiting
    }

    pub fn worker(&self, patience: &WorkerPatience) -> Result<PageWorker, Box<dyn Error>> {
        let (heard, to) = pipe()?;
        let (from, said) = pipe()?;
        let room = Arc::clone(&self.room);
        let mut desk = locked(&room.desk);
        desk.to = Some(said);
        desk.waiting.clear();
        drop(desk);
        std::thread::spawn(move || attend(&room, heard));
        let greeting = Greeting { model: reading_model(), token: "", allowance: None };
        Ok(PageWorker::attended(Wires { to: Box::new(to), from: Box::new(from) }, &greeting, patience)?)
    }
}

#[must_use]
pub fn reading_model() -> ContentHash {
    ContentHash::of(b"the fake reading model")
}

fn attend(room: &ReadingRoom, mut heard: PipeReader) {
    while let Ok(Some(message)) = receive(&mut heard) {
        let mut desk = locked(&room.desk);
        if !served(&mut desk, message, room.places) {
            desk.to = None;
        }
        let closed = desk.to.is_none();
        drop(desk);
        room.changed.notify_all();
        if closed {
            return;
        }
    }
}

fn served(desk: &mut MutexGuard<'_, Desk>, message: Message, places: ReadingPlaces) -> bool {
    match message {
        Message::Hello { .. } => desk.say(&Message::Ready(described(places))),
        Message::Page(PageMessage::Look { id, picture, .. }) => desk.take(id, &picture),
        Message::Page(PageMessage::TakeBack { id }) => {
            if desk.waiting.get(&id).is_some_and(|name| !matches!(desk.lots.get(name), Some(PageLot::Silent))) {
                desk.answer(id, &refused(id, TAKEN_BACK));
            }
        }
        Message::Page(PageMessage::Seen { .. } | PageMessage::Alive { .. })
        | Message::Ready(_)
        | Message::Encode { .. }
        | Message::Vectors { .. }
        | Message::Rank { .. }
        | Message::Scores { .. }
        | Message::Failed { .. }
        | Message::Refused { .. }
        | Message::Convert { .. }
        | Message::Reading { .. }
        | Message::Part { .. }
        | Message::Readouts { .. }
        | Message::Draw { .. }
        | Message::Drawn { .. }
        | Message::Undrawn { .. }
        | Message::Bye => return false,
    }
    true
}

fn described(places: ReadingPlaces) -> Model {
    Model {
        front: reading_model(),
        weights: reading_model(),
        width: 0,
        most_tokens: 8192,
        most_rows: 1,
        work: ModelWork::Reads(places),
        device: "cpu".to_owned(),
        timing: Timing::default(),
    }
}

const fn seen(id: u64, seen: PageText) -> Message {
    Message::Page(PageMessage::Seen { id, seen })
}

fn refused(id: u64, reason: &str) -> Message {
    Message::Refused { id, reason: reason.to_owned() }
}
