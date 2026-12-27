use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::sync::mpsc::{Receiver, RecvTimeoutError, sync_channel};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use sift_core::held::{awaited, locked};
use sift_core::num::at;
use sift_core::page::PageTask;
use sift_proto::message::{Message, Model, ModelWork};
use sift_proto::page::{MOST_PIXELS, PIXEL_BYTES, Picture};
use sift_proto::reading::{PageAtWork, PageMessage};
use sift_proto::stream::{receive_within, send};
use sift_sched::pool::{alongside, spawned};

use crate::journal::Journal;
use crate::reading::{PageLoop, PagePlaces, PagesUnread};
use crate::serve::{greeted, unanswered};

const LOOK_WAIT: Duration = Duration::from_mins(15);
const LOOK_ROOM: u64 = 1 << 10;
const HEARD_A_PLACE: usize = 2;
const READS_NOTHING: &str = "this model reads no pages: start the worker with the package of a reading model";
const UNLOOKED: &str = "a reading worker only looks at pages and takes them back";
const PAGE_TAKEN_BACK: &str = "the page was taken back before it was read";
const ENGINE_GONE: &str = "it fell silent, so its engine counts as gone, and the reading model is free for another";
const PLACELESS: &str = "every place of the reading worker is taken: send a page when one before it was answered";

pub struct PageServing<'a> {
    pub decoder: &'a mut dyn PagePlaces,
    pub described: &'a Model,
    pub journal: Option<&'a Journal>,
    pub sign_every: Duration,
}

#[derive(Default)]
struct LooksHeard {
    asked: VecDeque<Message>,
    read: bool,
    gone: bool,
    error: Option<io::Error>,
}

impl LooksHeard {
    fn full(&self, most: usize) -> bool {
        self.asked.len() >= most && !self.gone
    }

    fn quiet(&self) -> bool {
        self.asked.is_empty() && !self.read && self.error.is_none()
    }
}

struct PageInbox {
    held: Mutex<LooksHeard>,
    changed: Condvar,
    most: usize,
}

fn most_look() -> u64 {
    u64::from(MOST_PIXELS).saturating_mul(u64::from(PIXEL_BYTES)).saturating_add(LOOK_ROOM)
}

impl PageInbox {
    fn hear(&self, mut from: impl Read) {
        loop {
            let heard = receive_within(&mut from, most_look());
            let mut held = locked(&self.held);
            while held.full(self.most) {
                held = awaited(&self.changed, held, LOOK_WAIT, |held| held.full(self.most));
            }
            match heard {
                Ok(Some(Message::Page(PageMessage::Heard))) => {}
                Ok(Some(Message::Bye) | None) => held.read = true,
                Ok(Some(asked)) => held.asked.push_back(asked),
                Err(error) => held.error = Some(unheard(error)),
            }
            let stop = held.read || held.gone || held.error.is_some();
            drop(held);
            self.changed.notify_all();
            if stop {
                break;
            }
        }
    }

    fn so_far(&self) -> io::Result<Vec<Message>> {
        let mut held = locked(&self.held);
        let asked = held.error.take().map_or_else(|| Ok(held.asked.drain(..).collect()), Err);
        drop(held);
        self.changed.notify_all();
        asked
    }

    fn awaited_more(&self) -> io::Result<Option<Vec<Message>>> {
        let mut held = locked(&self.held);
        while held.quiet() {
            held = awaited(&self.changed, held, LOOK_WAIT, |held| held.quiet());
        }
        drop(held);
        self.so_far().map(|asked| Some(asked).filter(|asked| !asked.is_empty()))
    }

    fn fail(&self, error: io::Error) {
        locked(&self.held).error = Some(error);
        self.changed.notify_all();
    }

    fn leave(&self) {
        locked(&self.held).gone = true;
        self.changed.notify_all();
    }
}

fn unheard(error: io::Error) -> io::Error {
    if error.kind() == io::ErrorKind::TimedOut { io::Error::new(error.kind(), ENGINE_GONE) } else { error }
}

struct ReaderVoice<'a> {
    to: &'a mut (dyn Write + Send),
    at_work: Vec<PageAtWork>,
}

impl ReaderVoice<'_> {
    fn say(&mut self, answers: &[Message], at_work: Vec<PageAtWork>) -> io::Result<()> {
        self.at_work = at_work;
        answers.iter().try_for_each(|answer| send(&mut self.to, answer))
    }

    fn sign(&mut self) -> io::Result<()> {
        send(&mut self.to, &Message::Page(PageMessage::Alive { pages: self.at_work.clone() }))
    }
}

fn keep_signing(voice: &Mutex<ReaderVoice<'_>>, heard: &PageInbox, every: Duration, reading: &Receiver<()>) {
    while reading.recv_timeout(every) == Err(RecvTimeoutError::Timeout) {
        let signed = locked(voice).sign();
        if let Err(error) = signed {
            return heard.fail(error);
        }
    }
}

struct PageTable<'a> {
    desk: PageLoop,
    longest: u32,
    decoder: &'a mut dyn PagePlaces,
    journal: Option<&'a Journal>,
    spent: bool,
}

impl PageTable<'_> {
    fn taken(&mut self, asked: Message) -> Option<Message> {
        let unlooked = || Message::Failed { id: 0, reason: UNLOOKED.to_owned() };
        let Message::Page(page) = asked else { return Some(unlooked()) };
        match page {
            PageMessage::Look { id, task, picture } => self.seated(id, task, picture),
            PageMessage::TakeBack { id } => {
                let held = self.desk.take_back(id, self.decoder);
                held.then(|| Message::Refused { id, reason: PAGE_TAKEN_BACK.to_owned() })
            }
            PageMessage::Seen { .. } | PageMessage::Alive { .. } | PageMessage::Heard => Some(unlooked()),
        }
    }

    fn seated(&mut self, id: u64, task: PageTask, picture: Picture) -> Option<Message> {
        let (side, longest) = (picture.width().max(picture.height()), self.longest);
        let reason = if side > longest {
            format!("a page of {side} pixels on its longer side is more than the {longest} this worker reads")
        } else if self.desk.take(id, task, picture) {
            return None;
        } else {
            PLACELESS.to_owned()
        };
        Some(Message::Refused { id, reason })
    }

    fn turned(&mut self) -> Vec<Message> {
        match self.desk.turn(self.decoder) {
            Ok(seen) => seen.into_iter().map(Message::Page).collect(),
            Err(PagesUnread { ids, error }) => {
                self.spent = !error.harmless();
                ids.into_iter().map(unanswered(self.journal, &error)).collect()
            }
        }
    }

    fn read_each(&mut self, heard: &PageInbox, voice: &Mutex<ReaderVoice<'_>>) -> io::Result<()> {
        loop {
            let asked = if self.desk.idle() { heard.awaited_more()? } else { Some(heard.so_far()?) };
            let Some(asked) = asked else { return Ok(()) };
            let mut answers: Vec<Message> = asked.into_iter().filter_map(|asked| self.taken(asked)).collect();
            answers.extend(self.turned());
            locked(voice).say(&answers, self.desk.at_work())?;
            if self.spent {
                return Ok(());
            }
        }
    }
}

impl PageServing<'_> {
    pub fn serve(
        self,
        token: &str,
        mut from: impl Read + Send + 'static,
        to: &mut (dyn Write + Send),
    ) -> io::Result<()> {
        if greeted(token, &mut from, to)? { self.answer(from, to) } else { Ok(()) }
    }

    pub(crate) fn answer(self, from: impl Read + Send + 'static, to: &mut (dyn Write + Send)) -> io::Result<()> {
        let ModelWork::Reads(places) = self.described.work else {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, READS_NOTHING));
        };
        send(to, &Message::Ready(self.described.clone()))?;
        let count = at(places.count);
        let most = count.saturating_mul(HEARD_A_PLACE);
        let heard = Arc::new(PageInbox { held: Mutex::default(), changed: Condvar::new(), most });
        let hearing = Arc::clone(&heard);
        let running = spawned("sift-model-pages", move || hearing.hear(from))?;
        drop(running);
        let desk = PageLoop::new(count, self.described.most_tokens);
        let Self { decoder, journal, sign_every, .. } = self;
        let mut table = PageTable { desk, longest: u32::from(places.longest), decoder, journal, spent: false };
        let voice = Mutex::new(ReaderVoice { to, at_work: Vec::new() });
        let (reading, read) = sync_channel::<()>(0);
        let (saying, inbox) = (&voice, heard.as_ref());
        let sign = move || keep_signing(saying, inbox, sign_every, &read);
        let served = alongside("sift-model-signs", vec![sign], |_unstarted| {
            let _reading = reading;
            let done = table.read_each(inbox, saying);
            table.desk.cleared(table.decoder);
            done
        });
        heard.leave();
        served.jobs.into_iter().try_for_each(|signed| signed.map_err(io::Error::other))?;
        served.main
    }
}
