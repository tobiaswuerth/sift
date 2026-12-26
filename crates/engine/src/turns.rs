use std::collections::BTreeMap;

use sift_sync::PagesHeard;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum PagesTurn {
    Due,
    Underway(PagesHeard),
    Over(Option<String>),
    Stepped { why: Option<String>, note: String },
}

impl PagesTurn {
    pub(crate) fn over(why: Option<String>, stepped: Option<String>) -> Self {
        match stepped {
            Some(note) => Self::Stepped { why, note },
            None => Self::Over(why),
        }
    }
}

#[derive(Default)]
pub(crate) struct TurnBook {
    turns: BTreeMap<String, PagesTurn>,
    latest: String,
    attended: bool,
}

impl TurnBook {
    pub(crate) fn ask(&mut self, names: impl Iterator<Item = String>) {
        self.turns.extend(names.map(|name| (name, PagesTurn::Due)));
    }

    pub(crate) const fn attend(&mut self) -> bool {
        !std::mem::replace(&mut self.attended, true)
    }

    pub(crate) const fn attended(&self) -> bool {
        self.attended
    }

    pub(crate) fn next(&mut self) -> Option<String> {
        let due = |(name, turn): (&String, &PagesTurn)| (*turn == PagesTurn::Due).then(|| name.clone());
        let after = (std::ops::Bound::Excluded(self.latest.clone()), std::ops::Bound::Unbounded);
        let next = self.turns.range(after).find_map(due).or_else(|| self.turns.iter().find_map(due));
        match &next {
            Some(name) => {
                self.latest.clone_from(name);
                self.turns.insert(name.clone(), PagesTurn::Underway(PagesHeard::default()));
            }
            None => self.leave(),
        }
        next
    }

    pub(crate) fn settle(&mut self, name: &str, turn: PagesTurn) {
        if let Some(held) = self.turns.get_mut(name).filter(|held| matches!(held, PagesTurn::Underway(_))) {
            *held = turn;
        }
    }

    pub(crate) fn abandon(&mut self, why: &str) {
        for turn in self.turns.values_mut().filter(|turn| **turn == PagesTurn::Due) {
            *turn = PagesTurn::Over(Some(why.to_owned()));
        }
    }

    pub(crate) const fn leave(&mut self) {
        self.attended = false;
    }

    pub(crate) fn one_due(&self) -> bool {
        self.turns.values().any(|turn| *turn == PagesTurn::Due)
    }

    pub(crate) fn turn(&self, name: &str) -> Option<&PagesTurn> {
        self.turns.get(name)
    }

    pub(crate) fn open(&self, name: &str) -> bool {
        self.turn(name).is_some_and(|turn| matches!(turn, PagesTurn::Due | PagesTurn::Underway(_)))
    }
}

pub(crate) fn ended_by(book: &TurnBook, why: &str) -> Vec<String> {
    let ended = |turn: &PagesTurn| matches!(turn, PagesTurn::Over(Some(told)) if told == why);
    book.turns.iter().filter(|(_, turn)| ended(turn)).map(|(name, _)| name.clone()).collect()
}
