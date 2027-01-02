use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex};

use sift_core::hash::ContentHash;
use sift_core::held::locked;
use sift_store::failure::Failure;

use crate::reader_mailbox::ReaderMailbox;

#[derive(Clone, Copy, PartialEq, Eq)]
enum HoldTurn {
    AtRest,
    Waiting,
    InHand { wanted_again: bool },
    HandedOn,
}

struct PagesAndTurn {
    pages: u64,
    turn: HoldTurn,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Rank {
    pub(crate) pages: u64,
    pub(crate) content: ContentHash,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct PagesToGo {
    pub(crate) left: u64,
    pub(crate) finished: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ReadAgain {
    InThisSync,
    InTheNext,
}

#[derive(Default)]
struct HoldTurns {
    holds: HashMap<ContentHash, PagesAndTurn>,
    waiting: BTreeSet<Rank>,
    uncounted: BTreeSet<ContentHash>,
    finished: u64,
    calls_out: usize,
    came_to_rest: bool,
    closed: bool,
}

pub(crate) struct HoldQueue {
    turns: Mutex<HoldTurns>,
    reader: Arc<ReaderMailbox>,
}

pub(crate) struct OneHold<'a> {
    queue: &'a HoldQueue,
    content: ContentHash,
}

pub(crate) struct TakenHold<'a> {
    queue: &'a HoldQueue,
    content: ContentHash,
}

impl HoldTurns {
    fn busy(&self) -> bool {
        let in_hand = |one: &PagesAndTurn| matches!(one.turn, HoldTurn::InHand { .. });
        !self.closed && (self.calls_out > 0 || !self.waiting.is_empty() || self.holds.values().any(in_hand))
    }

    fn watched<T>(&mut self, change: impl FnOnce(&mut Self) -> T) -> T {
        let before = self.busy();
        let changed = change(self);
        self.came_to_rest |= before && !self.busy();
        changed
    }

    fn turn(&self, content: &ContentHash) -> Option<HoldTurn> {
        self.holds.get(content).map(|hold| hold.turn)
    }

    fn lay(&mut self, content: ContentHash, turn: HoldTurn) {
        let Some(hold) = self.holds.get_mut(&content) else { return };
        hold.turn = turn;
        let rank = Rank { pages: hold.pages, content };
        if turn == HoldTurn::Waiting {
            self.waiting.insert(rank)
        } else {
            self.waiting.remove(&rank)
        };
    }

    fn count(&mut self, content: ContentHash, pages: u64) {
        let Some(hold) = self.holds.get_mut(&content) else { return };
        let earlier = Rank { pages: std::mem::replace(&mut hold.pages, pages), content };
        if self.waiting.remove(&earlier) {
            self.waiting.insert(Rank { pages, content });
        }
    }

    fn write_count(&mut self, content: ContentHash, pages: Option<u64>) {
        let still_uncounted = self.uncounted.remove(&content);
        if let Some(pages) = pages.filter(|_| still_uncounted) {
            self.count(content, pages);
        }
    }

    fn queue(&mut self, content: ContentHash) {
        match self.turn(&content) {
            Some(HoldTurn::AtRest) if !self.closed => {
                self.uncounted.insert(content);
                self.lay(content, HoldTurn::Waiting);
            }
            Some(HoldTurn::InHand { .. }) => self.lay(content, HoldTurn::InHand { wanted_again: true }),
            Some(HoldTurn::AtRest | HoldTurn::Waiting | HoldTurn::HandedOn) | None => {}
        }
    }
}

impl HoldQueue {
    pub(crate) fn beside(reader: &Arc<ReaderMailbox>) -> Self {
        Self { turns: Mutex::default(), reader: Arc::clone(reader) }
    }

    pub(crate) const fn of(&self, content: ContentHash) -> OneHold<'_> {
        OneHold { queue: self, content }
    }

    fn change<T>(&self, change: impl FnOnce(&mut HoldTurns) -> T) -> T {
        let changed = locked(&self.turns).watched(change);
        self.reader.ring();
        changed
    }

    pub(crate) fn take_next(&self) -> Option<TakenHold<'_>> {
        self.change(|turns| {
            let Rank { content, .. } = turns.waiting.first().copied()?;
            turns.lay(content, HoldTurn::InHand { wanted_again: false });
            turns.uncounted.remove(&content);
            Some(TakenHold { queue: self, content })
        })
    }

    pub(crate) fn count_each(
        &self,
        most: usize,
        counted: impl Fn(ContentHash) -> Result<Option<u64>, Failure>,
    ) -> Result<bool, Failure> {
        for _ in 0..most {
            let next = locked(&self.turns).uncounted.first().copied();
            let Some(content) = next else { return Ok(false) };
            let pages = counted(content)?;
            locked(&self.turns).write_count(content, pages);
        }
        Ok(!locked(&self.turns).uncounted.is_empty())
    }

    pub(crate) fn ranked<'c>(&self, contents: impl Iterator<Item = &'c ContentHash>) -> Vec<Rank> {
        let turns = locked(&self.turns);
        let pages = |content: &ContentHash| turns.holds.get(content).map_or(0, |hold| hold.pages);
        let mut ranked: Vec<Rank> = contents.map(|content| Rank { pages: pages(content), content: *content }).collect();
        drop(turns);
        ranked.sort_unstable();
        ranked
    }

    pub(crate) fn pages(&self) -> PagesToGo {
        let turns = locked(&self.turns);
        let left = turns.holds.values().map(|hold| hold.pages).fold(0, u64::saturating_add);
        PagesToGo { left, finished: turns.finished }
    }

    pub(crate) fn any_waits(&self) -> bool {
        !locked(&self.turns).waiting.is_empty()
    }

    pub(crate) fn note_calls_out(&self, out: usize) {
        locked(&self.turns).watched(|turns| turns.calls_out = out);
    }

    pub(crate) fn close(&self) {
        self.change(|turns| turns.closed = true);
    }
}

pub(crate) fn at_rest(queue: &HoldQueue) -> bool {
    !locked(&queue.turns).busy()
}

pub(crate) fn came_to_rest(queue: &HoldQueue) -> bool {
    std::mem::take(&mut locked(&queue.turns).came_to_rest)
}

impl OneHold<'_> {
    pub(crate) fn note(&self, pages: u64) {
        let mut turns = locked(&self.queue.turns);
        if !turns.holds.contains_key(&self.content) {
            turns.uncounted.insert(self.content);
            turns.holds.insert(self.content, PagesAndTurn { pages, turn: HoldTurn::AtRest });
        }
    }

    pub(crate) fn note_before<T>(&self, pages: u64, write: impl FnOnce() -> Result<T, Failure>) -> Result<T, Failure> {
        self.note(pages);
        write()
    }

    pub(crate) fn known(&self) -> bool {
        locked(&self.queue.turns).holds.contains_key(&self.content)
    }

    pub(crate) fn queue(&self) {
        self.queue.change(|turns| turns.queue(self.content));
    }

    pub(crate) fn take_back(&self, left: u64, again: ReadAgain) {
        self.queue.change(|turns| {
            if turns.turn(&self.content) == Some(HoldTurn::HandedOn) {
                turns.count(self.content, left);
                turns.lay(self.content, HoldTurn::AtRest);
            }
            if again == ReadAgain::InThisSync {
                turns.queue(self.content);
            }
        });
    }

    pub(crate) fn enter(&self) {
        self.queue.change(|turns| {
            if turns.turn(&self.content) == Some(HoldTurn::HandedOn) {
                turns.uncounted.remove(&self.content);
                turns.holds.remove(&self.content);
            }
        });
    }
}

impl TakenHold<'_> {
    pub(crate) const fn content(&self) -> ContentHash {
        self.content
    }

    pub(crate) fn open(&self, left: u64) {
        locked(&self.queue.turns).count(self.content, left);
    }

    pub(crate) fn finish_page(&self) {
        let mut turns = locked(&self.queue.turns);
        let left = turns.holds.get(&self.content).map_or(0, |hold| hold.pages.saturating_sub(1));
        turns.finished = turns.finished.saturating_add(1);
        turns.count(self.content, left);
    }

    pub(crate) fn hand_on(self, feed: impl FnOnce()) {
        self.queue.change(|turns| {
            turns.lay(self.content, HoldTurn::HandedOn);
            feed();
        });
    }

    pub(crate) fn put_aside(self) -> ReadAgain {
        self.queue.change(|turns| {
            let wanted_again = turns.turn(&self.content) == Some(HoldTurn::InHand { wanted_again: true });
            turns.lay(self.content, HoldTurn::AtRest);
            if wanted_again {
                turns.queue(self.content);
                ReadAgain::InThisSync
            } else {
                ReadAgain::InTheNext
            }
        })
    }
}
