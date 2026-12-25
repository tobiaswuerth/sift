use std::collections::BTreeMap;
use std::error::Error;
use std::io::{Read, Write, pipe};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::held::{awaited, locked};
use sift_core::page::{PageEnd, PageTask, PageView};
use sift_core::wire::Damaged;
use sift_encode::reader::PageWorker;
use sift_encode::{Greeting, PageReader, Running, Wires, WorkerPatience};
use sift_proto::message::{Message, Model, ModelWork, Timing};
use sift_proto::page::Picture;
use sift_proto::reading::{PageAtWork, PageMessage, PageText, ReadingPlaces};
use sift_proto::stream::{receive, send};
use sift_sync::promise::{Lent, Promised};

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
    lots: BTreeMap<String, PageLot>,
    asked: Vec<String>,
    waiting: BTreeMap<u64, String>,
    most_waiting: usize,
    to: Option<Box<dyn Write + Send>>,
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

    fn take(&mut self, id: u64, task: PageTask, picture: &Picture) {
        let stranger = || self.lots.contains_key(STRANGER).then(|| STRANGER.to_owned());
        let Some(name) = self.named(picture).or_else(stranger) else {
            return self.answer(id, &refused(id, UNKNOWN_PAGE));
        };
        if name.contains(FIGURE_MARK) && task != PageTask::Figure {
            return self.answer(id, &refused(id, FIGURE_AS_A_PAGE));
        }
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

    pub fn become_model(&self, model: ContentHash) {
        locked(&self.room.desk).model = Some(model);
    }

    pub fn stranger(&self, lot: PageLot) {
        locked(&self.room.desk).lots.insert(STRANGER.to_owned(), lot);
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

    pub fn end(&self) {
        locked(&self.room.desk).to = None;
        self.room.changed.notify_all();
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
        open(&self.room, Box::new(said));
        let room = Arc::clone(&self.room);
        std::thread::spawn(move || attend(&room, heard));
        let model = locked(&self.room.desk).model.unwrap_or_else(reading_model);
        let greeting = Greeting { model, token: "", allowance: None };
        Ok(PageWorker::attended(Wires { to: Box::new(to), from: Box::new(from) }, &greeting, patience)?)
    }
}

#[derive(Default)]
pub struct LineRecall {
    why: Mutex<Option<String>>,
    heeded: AtomicBool,
}

impl LineRecall {
    pub fn begin(&self, why: &str) {
        *locked(&self.why) = Some(why.to_owned());
    }

    pub fn end(&self) {
        *locked(&self.why) = None;
    }

    pub fn heeded(&self) -> bool {
        self.heeded.load(Ordering::SeqCst)
    }

    fn told(&self) -> Option<String> {
        let why = locked(&self.why).clone();
        self.heeded.fetch_or(why.is_some(), Ordering::SeqCst);
        why
    }
}

pub struct ReaderLine {
    fake: ReaderFake,
    patience: WorkerPatience,
    serving: Mutex<Option<Arc<PageWorker>>>,
    started: AtomicU64,
    recall: LineRecall,
    next: Mutex<Option<NextWorker>>,
    put_off: AtomicU64,
}

pub enum Following {
    Fails(String),
    Loads,
}

struct NextWorker {
    from: u64,
    following: Following,
}

impl ReaderLine {
    #[must_use]
    pub fn of(fake: ReaderFake, patience: WorkerPatience) -> Self {
        let (serving, next, recall) = (Mutex::default(), Mutex::default(), LineRecall::default());
        let (started, put_off) = (AtomicU64::new(0), AtomicU64::new(0));
        Self { fake, patience, serving, started, recall, next, put_off }
    }

    pub const fn fake(&self) -> &ReaderFake {
        &self.fake
    }

    pub const fn recall(&self) -> &LineRecall {
        &self.recall
    }

    pub fn leave(&self) {
        *locked(&self.serving) = None;
    }

    pub fn plan(&self, from: u64, following: Following) {
        *locked(&self.next) = Some(NextWorker { from, following });
    }

    pub fn put_off(&self) -> u64 {
        self.put_off.load(Ordering::SeqCst)
    }

    pub fn started(&self) -> u64 {
        self.started.load(Ordering::SeqCst)
    }
}

impl Promised<dyn PageReader> for ReaderLine {
    fn lent(&self, _patience: Duration) -> Lent<dyn PageReader> {
        let mut serving = locked(&self.serving);
        if let Some(whole) = serving.as_ref().filter(|worker| worker.broken().is_none()) {
            let lent: Arc<dyn PageReader> = Arc::<PageWorker>::clone(whole);
            return Lent::Ready(lent);
        }
        let next = locked(&self.next);
        match next.as_ref().filter(|next| next.from <= self.started()).map(|next| &next.following) {
            Some(Following::Fails(why)) => return Lent::Failed(why.clone()),
            Some(Following::Loads) => {
                self.put_off.fetch_add(1, Ordering::SeqCst);
                return Lent::Loading;
            }
            None => {}
        }
        drop(next);
        let worker = match self.fake.worker(&self.patience) {
            Ok(worker) => Arc::new(worker),
            Err(why) => return Lent::Failed(why.to_string()),
        };
        self.started.fetch_add(1, Ordering::SeqCst);
        *serving = Some(Arc::clone(&worker));
        let lent: Arc<dyn PageReader> = worker;
        Lent::Ready(lent)
    }

    fn recalled(&self) -> Option<String> {
        self.recall.told()
    }
}

#[must_use]
pub fn reading_model() -> ContentHash {
    ContentHash::of(b"the fake reading model")
}

fn open(room: &ReadingRoom, said: Box<dyn Write + Send>) {
    let mut desk = locked(&room.desk);
    desk.to = Some(said);
    desk.waiting.clear();
}

pub(crate) fn attend_caller(fake: &ReaderFake, said: Box<dyn Write + Send>, heard: impl Read) {
    open(&fake.room, said);
    attend(&fake.room, heard);
}

fn attend(room: &ReadingRoom, mut heard: impl Read) {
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
        Message::Hello { .. } => {
            let model = desk.model.unwrap_or_else(reading_model);
            desk.say(&Message::Ready(described(model, places)));
        }
        Message::Page(PageMessage::Look { id, task, picture }) => desk.take(id, task, &picture),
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

pub fn sign_idle(fake: &ReaderFake) {
    locked(&fake.room.desk).say(&Message::Page(PageMessage::Alive { pages: Vec::new() }));
}
