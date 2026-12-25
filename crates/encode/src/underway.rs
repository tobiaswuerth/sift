use std::collections::BTreeMap;
use std::time::Duration;

use sift_core::time::Moment;
use sift_proto::message::CALLS_AHEAD;
use sift_proto::reading::PageAtWork;

pub const MOST_BATCHES: usize = 2;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Lane {
    Urgent,
    Bulk,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Rooms {
    #[default]
    Calls,
    Pages {
        places: usize,
        most_tokens: u32,
    },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Interest {
    Wanted,
    Unwanted,
    TakenBack,
}

struct Dispatched {
    lane: Lane,
    interest: Interest,
    tokens: Option<u32>,
}

#[derive(Default)]
pub(crate) struct Underway {
    calls: BTreeMap<u64, Dispatched>,
    heard: Option<Moment>,
}

impl Underway {
    pub(crate) fn roomy(&self, rooms: Rooms, lane: Lane) -> bool {
        let sent = self.calls.len();
        match rooms {
            Rooms::Pages { places, .. } => sent < places,
            Rooms::Calls if lane == Lane::Urgent => sent < CALLS_AHEAD,
            Rooms::Calls => {
                let batches = self.calls.values().filter(|call| call.lane == Lane::Bulk).count();
                sent < CALLS_AHEAD && batches < MOST_BATCHES
            }
        }
    }

    pub(crate) fn send(&mut self, id: u64, lane: Lane, now: Moment) {
        if self.calls.is_empty() {
            self.heard = Some(now);
        }
        self.calls.insert(id, Dispatched { lane, interest: Interest::Wanted, tokens: None });
    }

    pub(crate) fn land(&mut self, id: u64, now: Moment) {
        self.calls.remove(&id);
        self.heard = Some(now);
    }

    pub(crate) fn sign(&mut self, pages: &[PageAtWork], rooms: Rooms, now: Moment) -> bool {
        let Rooms::Pages { most_tokens, .. } = rooms else { return false };
        for page in pages {
            let Some(sent) = self.calls.get_mut(&page.id) else { return false };
            if sent.tokens < Some(page.tokens) && page.tokens <= most_tokens {
                sent.tokens = Some(page.tokens);
                self.heard = Some(now);
            }
        }
        true
    }

    pub(crate) fn at_work(&self) -> Vec<PageAtWork> {
        let signed = |(id, sent): (&u64, &Dispatched)| sent.tokens.map(|tokens| PageAtWork { id: *id, tokens });
        self.calls.iter().filter_map(signed).collect()
    }

    pub(crate) fn take_back(&mut self, id: u64) {
        if let Some(sent) = self.calls.get_mut(&id) {
            sent.interest = Interest::Unwanted;
        }
    }

    pub(crate) fn unwanted(&self) -> Option<u64> {
        self.calls.iter().find(|(_, sent)| sent.interest == Interest::Unwanted).map(|(id, _)| *id)
    }

    pub(crate) fn next_unwanted(&mut self) -> Option<u64> {
        let id = self.unwanted()?;
        self.calls.get_mut(&id)?.interest = Interest::TakenBack;
        Some(id)
    }

    pub(crate) fn holds(&self, id: u64) -> bool {
        self.calls.contains_key(&id)
    }

    pub(crate) fn silent_for(&self, now: Moment) -> Duration {
        let owing = self.heard.filter(|_| !self.calls.is_empty());
        owing.map_or(Duration::ZERO, |heard| now.since(heard))
    }
}
