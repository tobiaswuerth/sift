use std::collections::HashSet;
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::held::locked;
use sift_store::records::ReadBy;

use crate::calls_out::CallsOut;
use crate::drawing_desk::DrawingDesk;
use crate::first_pages::FirstPages;
use crate::hold_queue::HoldQueue;
use crate::picture_room::PictureRoom;
use crate::plan::PageReaders;
use crate::reader_mailbox::ReaderMailbox;
use crate::report::{FileNeeding, PagesEntered, ReadingEnd, ReadingTold, Shortfall, Skipped, WithoutRoom};

pub(crate) struct PageReading {
    pub(crate) plan: PageReaders,
    pub(crate) mailbox: Arc<ReaderMailbox>,
    pub(crate) desk: DrawingDesk,
    pub(crate) holds: HoldQueue,
    pub(crate) first: FirstPages,
    pub(crate) calls_out: CallsOut,
    pub(crate) room: PictureRoom,
    pub(crate) told: Mutex<ReadingTold>,
    named: Mutex<HashSet<ContentHash>>,
    pub(crate) links_lost: AtomicU64,
}

impl PageReading {
    pub(crate) fn new(plan: PageReaders) -> Self {
        let mailbox = Arc::default();
        let (desk, holds) = (DrawingDesk::beside(&mailbox), HoldQueue::beside(&mailbox));
        let first = FirstPages::of(&plan.reading);
        Self {
            plan,
            mailbox,
            desk,
            holds,
            first,
            calls_out: CallsOut::default(),
            room: PictureRoom::default(),
            told: Mutex::default(),
            named: Mutex::default(),
            links_lost: AtomicU64::new(0),
        }
    }

    pub(crate) fn by(&self) -> ReadBy {
        ReadBy { readers: self.plan.identity().unwrap_or_default(), longest: self.plan.longest }
    }

    pub(crate) fn end(&self, why: ReadingEnd) {
        locked(&self.told).ended.get_or_insert(why);
        self.close();
    }

    pub(crate) fn close(&self) {
        self.mailbox.close();
        self.desk.close();
        self.holds.close();
        self.calls_out.note(0);
    }

    pub(crate) fn rests(&self, most: Duration) -> bool {
        self.holds.rest(most) && self.calls_out.none(most)
    }

    pub(crate) fn tally_pages(&self, entered: PagesEntered) {
        let mut told = locked(&self.told);
        told.entered = told.entered.plus(entered);
    }

    pub(crate) fn leave_files(&self, files: Vec<Skipped>) {
        for file in files {
            self.tell_once(ContentHash::of(file.path.as_bytes()), |told| told.left.add(file));
        }
    }

    pub(crate) fn lose_readings(&self, content: ContentHash, address: &str) {
        self.tell_once(content, |told| told.lost_readings.add(address.to_owned()));
    }

    fn tell_once(&self, named: ContentHash, tell: impl FnOnce(&mut ReadingTold)) {
        if locked(&self.named).insert(named) {
            tell(&mut locked(&self.told));
        }
    }

    pub(crate) fn lack_room(&self, path: String, short: &Shortfall) {
        let Shortfall { free, needed } = *short;
        let mut told = locked(&self.told);
        told.without_room.get_or_insert_with(WithoutRoom::default).add(FileNeeding { path, needed }, free);
    }
}
