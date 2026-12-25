use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use sift_core::held::{awaited, locked};
use sift_core::num::at;
use sift_core::page::PageTask;
use sift_core::time::{Clock, Deadline};
use sift_proto::message::{Message, Model, ModelWork};
use sift_proto::page::{MOST_PIXELS, PIXEL_BYTES, Picture};
use sift_proto::reading::PageMessage;
use sift_proto::stream::{receive_within, send};
use sift_sched::pool::spawned;

use crate::journal::Journal;
use crate::reading::{PageLoop, PagePlaces, PagesUnread};
use crate::serve::{greeted, unanswered};

const ALIVE_EVERY: Duration = Duration::from_secs(1);
const LOOK_WAIT: Duration = Duration::from_mins(15);
pub const IDLE_SIGN: Duration = Duration::from_mins(1);
const LOOK_ROOM: u64 = 1 << 10;
const HEARD_A_PLACE: usize = 2;
const READS_NOTHING: &str = "this model reads no pages: start the worker with the package of a reading model";
const UNLOOKED: &str = "a reading worker only looks at pages and takes them back";
const PAGE_TAKEN_BACK: &str = "the page was taken back before it was read";
const PLACELESS: &str = "every place of the reading worker is taken: send a page when one before it was answered";

pub struct PageServing<'a> {
    pub decoder: &'a mut dyn PagePlaces,
    pub described: &'a Model,
    pub clock: &'a Arc<dyn Clock>,
    pub journal: Option<&'a Journal>,
    pub idle_sign: Duration,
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
                Ok(Some(Message::Bye) | None) => held.read = true,
                Ok(Some(asked)) => held.asked.push_back(asked),
                Err(error) => held.error = Some(error),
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

    fn awaited_more(&self, most: Duration) -> io::Result<Option<Vec<Message>>> {
        let held = awaited(&self.changed, locked(&self.held), most, |held| held.quiet());
        let quiet = held.quiet();
        drop(held);
        if quiet {
            return Ok(Some(Vec::new()));
        }
        self.so_far().map(|asked| Some(asked).filter(|asked| !asked.is_empty()))
    }

    fn leave(&self) {
        locked(&self.held).gone = true;
        self.changed.notify_all();
    }
}

struct PageTable<'a> {
    desk: PageLoop,
    longest: u32,
    decoder: &'a mut dyn PagePlaces,
    journal: Option<&'a Journal>,
    idle_sign: Duration,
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
            PageMessage::Seen { .. } | PageMessage::Alive { .. } => Some(unlooked()),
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
            Err(PagesUnread { ids, error }) => ids.into_iter().map(unanswered(self.journal, &error)).collect(),
        }
    }

    fn read_each(&mut self, heard: &PageInbox, clock: &dyn Clock, to: &mut dyn Write) -> io::Result<()> {
        let mut alive = Deadline::within(clock, ALIVE_EVERY);
        loop {
            let idle = self.desk.idle();
            let asked = if idle { heard.awaited_more(self.idle_sign)? } else { Some(heard.so_far()?) };
            let Some(asked) = asked else { return Ok(()) };
            let still_here = idle && asked.is_empty();
            let refused: Vec<Message> = asked.into_iter().filter_map(|asked| self.taken(asked)).collect();
            refused.iter().chain(&self.turned()).try_for_each(|answer| send(to, answer))?;
            if still_here || (!self.desk.idle() && alive.passed(clock)) {
                send(to, &Message::Page(PageMessage::Alive { pages: self.desk.at_work() }))?;
                alive = Deadline::within(clock, ALIVE_EVERY);
            }
        }
    }
}

impl PageServing<'_> {
    pub fn serve(self, token: &str, mut from: impl Read + Send + 'static, to: &mut dyn Write) -> io::Result<()> {
        if greeted(token, &mut from, to)? { self.answer(from, to) } else { Ok(()) }
    }

    pub(crate) fn answer(self, from: impl Read + Send + 'static, to: &mut dyn Write) -> io::Result<()> {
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
        let Self { decoder, clock, journal, idle_sign, .. } = self;
        let mut table = PageTable { desk, longest: u32::from(places.longest), decoder, journal, idle_sign };
        let done = table.read_each(&heard, clock.as_ref(), to);
        table.desk.cleared(table.decoder);
        heard.leave();
        done
    }
}
