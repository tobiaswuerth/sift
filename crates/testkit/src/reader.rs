use std::collections::BTreeMap;
use std::error::Error;
use std::io::{Read, Write, pipe};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::held::{awaited, locked};
use sift_core::page::{PageEnd, PageTask, PageView};
use sift_core::wire::Damaged;
use sift_encode::reader::PageWorker;
use sift_encode::{Greeting, Wires, WorkerPatience};
use sift_model::reading_folder::ReadingFolder;
use sift_proto::message::{Message, Model, ModelWork, Timing};
use sift_proto::page::Picture;
use sift_proto::reading::{PageAtWork, PageMessage, PageText, ReadingPlaces};
use sift_proto::stream::{receive, send};

const LONGEST_WAIT: Duration = Duration::from_secs(8);
const PICTURE_SIDE: u32 = 3;
const PICTURE_BYTES: usize = 27;
const UNKNOWN_PAGE: &str = "the fake reader knows no such page";
const FIGURE_MARK: &str = " figure ";
pub const FIGURE_AS_A_PAGE: &str = "the fake reader was asked for a figure as if it were a page";
pub const STRANGER: &str = "a picture of no page";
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

#[must_use]
pub fn figure_name(file: &str, number: u32, part: u32) -> String {
    format!("{file} page {number}{FIGURE_MARK}{part}")
}

#[must_use]
pub fn view_name(file: &str, view: &PageView) -> String {
    if view.part == 0 { page_name(file, view.page) } else { figure_name(file, view.page, view.part) }
}

pub fn describe_figure(fake: &ReaderFake, name: String, lot: PageLot) {
    locked(&fake.room.desk).lots.insert(name, lot);
}

pub fn pictured(file: &str, number: u32) -> Result<Picture, Damaged> {
    shown_as(&page_name(file, number))
}

pub fn shown_as(name: &str) -> Result<Picture, Damaged> {
    let mut pixels = ContentHash::of(name.as_bytes()).bytes().to_vec();
    pixels.truncate(PICTURE_BYTES);
    Picture::new(PICTURE_SIDE, PICTURE_SIDE, pixels)
}

#[derive(Default)]
struct Desk {
    model: Option<ContentHash>,
    weights: Option<ContentHash>,
    lots: BTreeMap<String, PageLot>,
    asked: Vec<String>,
    waiting: BTreeMap<PageCall, String>,
    most_waiting: usize,
    signs_heard: usize,
    workers: u64,
    wires: BTreeMap<u64, Box<dyn Write + Send>>,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct PageCall {
    worker: u64,
    id: u64,
}

impl Desk {
    fn named(&self, picture: &Picture) -> Option<String> {
        self.lots.keys().find(|name| ContentHash::of(name.as_bytes()).bytes().starts_with(picture.pixels())).cloned()
    }

    fn begin(&mut self, said: Box<dyn Write + Send>) -> u64 {
        self.workers = self.workers.saturating_add(1);
        self.wires.insert(self.workers, said);
        self.workers
    }

    fn end(&mut self, worker: u64) {
        self.wires.remove(&worker);
        self.waiting.retain(|call, _| call.worker != worker);
    }

    fn answer(&mut self, call: PageCall, message: &Message) {
        self.waiting.remove(&call);
        self.say(call.worker, message);
    }

    fn say(&mut self, worker: u64, message: &Message) {
        if let Some(to) = self.wires.get_mut(&worker) {
            send(to, message).ok();
        }
    }

    fn take(&mut self, call: PageCall, task: PageTask, picture: &Picture) {
        let PageCall { worker, id } = call;
        let stranger = || self.lots.contains_key(STRANGER).then(|| STRANGER.to_owned());
        let Some(name) = self.named(picture).or_else(stranger) else {
            return self.answer(call, &refused(id, UNKNOWN_PAGE));
        };
        if name.contains(FIGURE_MARK) && task != PageTask::Figure {
            return self.answer(call, &refused(id, FIGURE_AS_A_PAGE));
        }
        self.asked.push(name.clone());
        self.waiting.insert(call, name.clone());
        let beside = self.waiting.keys().filter(|waiting| waiting.worker == worker).count();
        self.most_waiting = self.most_waiting.max(beside);
        match self.lots.get(&name).cloned() {
            Some(PageLot::Read(text)) => self.answer(call, &seen(id, text)),
            Some(PageLot::EndsOnce(text)) => {
                self.lots.insert(name, PageLot::Read(text));
                self.end(worker);
            }
            Some(PageLot::Ends) => self.end(worker),
            Some(PageLot::Refused) => self.answer(call, &refused(id, REFUSED_PAGE)),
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

    pub fn become_model(&self, model: ContentHash) {
        let mut desk = locked(&self.room.desk);
        (desk.model, desk.weights) = (Some(model), None);
    }

    pub fn stranger(&self, lot: PageLot) {
        locked(&self.room.desk).lots.insert(STRANGER.to_owned(), lot);
    }

    pub fn let_go(&self, file: &str, number: u32) {
        let name = page_name(file, number);
        let mut desk = locked(&self.room.desk);
        let Some(PageLot::Held(text)) = desk.lots.get(&name).cloned() else { return };
        let found: Vec<PageCall> =
            desk.waiting.iter().filter(|(_, held)| **held == name).map(|(call, _)| *call).collect();
        for call in found {
            desk.answer(call, &seen(call.id, text.clone()));
        }
    }

    pub fn end(&self) {
        let mut desk = locked(&self.room.desk);
        desk.wires.clear();
        desk.waiting.clear();
        drop(desk);
        self.room.changed.notify_all();
    }

    pub fn sign(&self, tokens: u32) {
        let mut desk = locked(&self.room.desk);
        let newest = desk.workers;
        let held = desk.waiting.keys().filter(|call| call.worker == newest);
        let pages = held.map(|call| PageAtWork { id: call.id, tokens }).collect();
        desk.say(newest, &Message::Page(PageMessage::Alive { pages }));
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
        let worker = locked(&self.room.desk).begin(Box::new(said));
        let room = Arc::clone(&self.room);
        std::thread::spawn(move || attend(&room, worker, heard));
        let model = locked(&self.room.desk).model.unwrap_or_else(reading_model);
        let greeting = Greeting { model, token: "", allowance: None };
        Ok(PageWorker::attended(Wires { to: Box::new(to), from: Box::new(from) }, &greeting, patience)?)
    }
}

#[must_use]
pub fn reading_model() -> ContentHash {
    ContentHash::of(b"the fake reading model")
}

pub(crate) fn attend_caller(fake: &ReaderFake, said: Box<dyn Write + Send>, heard: impl Read) {
    let worker = locked(&fake.room.desk).begin(said);
    attend(&fake.room, worker, heard);
}

fn attend(room: &ReadingRoom, worker: u64, mut heard: impl Read) {
    while let Ok(Some(message)) = receive(&mut heard) {
        let mut desk = locked(&room.desk);
        let staying = served(&mut desk, worker, message, room.places) && desk.wires.contains_key(&worker);
        drop(desk);
        room.changed.notify_all();
        if !staying {
            break;
        }
    }
    locked(&room.desk).end(worker);
}

fn served(desk: &mut MutexGuard<'_, Desk>, worker: u64, message: Message, places: ReadingPlaces) -> bool {
    match message {
        Message::Hello { .. } => {
            let model = desk.model.unwrap_or_else(reading_model);
            let weights = desk.weights.unwrap_or(model);
            desk.say(worker, &Message::Ready(Model { weights, ..described(model, places) }));
        }
        Message::Page(PageMessage::Look { id, task, picture }) => desk.take(PageCall { worker, id }, task, &picture),
        Message::Page(PageMessage::TakeBack { id }) => {
            let call = PageCall { worker, id };
            if desk.waiting.get(&call).is_some_and(|name| !matches!(desk.lots.get(name), Some(PageLot::Silent))) {
                desk.answer(call, &refused(id, TAKEN_BACK));
            }
        }
        Message::Page(PageMessage::Heard) => desk.signs_heard = desk.signs_heard.saturating_add(1),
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

fn described(model: ContentHash, places: ReadingPlaces) -> Model {
    Model {
        front: model,
        weights: model,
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

#[must_use]
pub fn sign_was_heard(fake: &ReaderFake) -> bool {
    let unheard = |desk: &mut Desk| desk.signs_heard == 0;
    awaited(&fake.room.changed, locked(&fake.room.desk), LONGEST_WAIT, unheard).signs_heard > 0
}

pub fn become_folder(fake: &ReaderFake, folder: &ReadingFolder) {
    let mut desk = locked(&fake.room.desk);
    (desk.model, desk.weights) = (Some(folder.name()), Some(folder.weights()));
}

pub fn sign_idle(fake: &ReaderFake) {
    let mut desk = locked(&fake.room.desk);
    let newest = desk.workers;
    desk.say(newest, &Message::Page(PageMessage::Alive { pages: Vec::new() }));
}
