use std::collections::BTreeMap;
use std::sync::{Arc, Weak};

use sift_sync::PagesHeard;

use crate::local::Local;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum PagesTurn {
    Due,
    Underway(PagesHeard),
    Over(Option<String>),
}

pub(crate) struct TurnAsked {
    pub(crate) name: String,
    pub(crate) local: Weak<Local>,
}

struct CollectionTurn {
    turn: PagesTurn,
    local: Weak<Local>,
    heard: u64,
    restarts: u64,
}

impl CollectionTurn {
    const fn count(&mut self, heard: u64) {
        self.restarts = self.restarts.saturating_add(heard.saturating_sub(self.heard));
        self.heard = heard;
    }
}

#[derive(Default)]
pub(crate) struct TurnBook {
    turns: BTreeMap<String, CollectionTurn>,
    latest: String,
    attended: bool,
}

impl TurnBook {
    pub(crate) fn ask(&mut self, asked: impl Iterator<Item = TurnAsked>) {
        for TurnAsked { name, local } in asked {
            let heard = self.turns.get(&name).map_or(0, |held| held.heard);
            self.turns.insert(name, CollectionTurn { turn: PagesTurn::Due, local, heard, restarts: 0 });
        }
    }

    pub(crate) const fn attend(&mut self) -> bool {
        !std::mem::replace(&mut self.attended, true)
    }

    pub(crate) const fn attended(&self) -> bool {
        self.attended
    }

    pub(crate) fn next(&mut self) -> Option<String> {
        let due = |(name, held): (&String, &CollectionTurn)| (held.turn == PagesTurn::Due).then(|| name.clone());
        let after = (std::ops::Bound::Excluded(self.latest.clone()), std::ops::Bound::Unbounded);
        let next = self.turns.range(after).find_map(due).or_else(|| self.turns.iter().find_map(due));
        match next.as_ref().and_then(|name| self.turns.get_mut(name).zip(Some(name))) {
            Some((held, name)) => {
                self.latest.clone_from(name);
                (held.turn, held.heard) = (PagesTurn::Underway(PagesHeard::default()), 0);
            }
            None => self.leave(),
        }
        next
    }

    pub(crate) fn settle(&mut self, name: &str, turn: PagesTurn) {
        let Some(held) = self.turns.get_mut(name) else { return };
        if let PagesTurn::Underway(heard) = &turn {
            held.count(heard.restarts);
        }
        if matches!(held.turn, PagesTurn::Underway(_)) {
            held.turn = turn;
        }
    }

    pub(crate) fn abandon(&mut self, why: &str) {
        for held in self.turns.values_mut().filter(|held| held.turn == PagesTurn::Due) {
            held.turn = PagesTurn::Over(Some(why.to_owned()));
        }
    }

    pub(crate) const fn leave(&mut self) {
        self.attended = false;
    }

    pub(crate) fn one_due(&self) -> bool {
        self.turns.values().any(|held| held.turn == PagesTurn::Due)
    }

    pub(crate) fn turn(&self, name: &str) -> Option<&PagesTurn> {
        self.turns.get(name).map(|held| &held.turn)
    }

    pub(crate) fn open(&self, name: &str) -> bool {
        self.turn(name).is_some_and(|turn| matches!(turn, PagesTurn::Due | PagesTurn::Underway(_)))
    }
}

pub(crate) fn restarts(book: &TurnBook, name: &str) -> u64 {
    book.turns.get(name).map_or(0, |held| held.restarts)
}

pub(crate) fn cut_off(book: &TurnBook, why: &str) -> Vec<Arc<Local>> {
    let cut = |turn: &PagesTurn| match turn {
        PagesTurn::Due | PagesTurn::Underway(_) => true,
        PagesTurn::Over(told) => told.as_deref() == Some(why),
    };
    book.turns.values().filter(|held| cut(&held.turn)).filter_map(|held| held.local.upgrade()).collect()
}
