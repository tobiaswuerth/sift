use std::collections::BTreeMap;

use sift_encode::LinkLost;
use sift_store::records::PageKey;

use crate::report::{AgentLosses, Heard};

const SEVERAL: u32 = 2;

pub(crate) fn several(agent: &str, times: u32) -> Option<AgentLosses> {
    (times >= SEVERAL).then(|| AgentLosses { agent: agent.to_owned(), times })
}

#[derive(Default)]
pub(crate) struct LossesTold {
    now: Option<AgentLosses>,
    told: Option<AgentLosses>,
}

impl LossesTold {
    pub(crate) fn note(&mut self, now: Option<AgentLosses>) {
        self.now = now;
    }

    pub(crate) fn fresh(&mut self) -> Option<Heard> {
        if self.now == self.told {
            return None;
        }
        self.told.clone_from(&self.now);
        Some(Heard::Losses(self.now.clone()))
    }
}

#[derive(Default)]
pub(crate) struct PageLosses {
    last: Option<LinkLost>,
    pages: BTreeMap<PageKey, u32>,
    witness: u32,
    eased: bool,
}

impl PageLosses {
    pub(crate) fn part(&mut self, lost: &LinkLost) -> bool {
        let fresh = self.last.as_ref() != Some(lost);
        self.last = Some(lost.clone());
        fresh
    }

    pub(crate) fn hold(&mut self, page: PageKey, times: u32) {
        self.pages.insert(page, times);
    }

    pub(crate) fn answer(&mut self, pages: impl Iterator<Item = PageKey>) {
        for page in pages {
            self.eased |= self.pages.remove(&page).is_some();
        }
    }

    pub(crate) const fn lose_witness(&mut self) -> u32 {
        self.witness = self.witness.saturating_add(1);
        self.witness
    }

    pub(crate) const fn answer_witness(&mut self) {
        self.eased |= std::mem::replace(&mut self.witness, 0) > 0;
    }

    pub(crate) const fn eased(&mut self) -> bool {
        std::mem::replace(&mut self.eased, false)
    }

    pub(crate) fn held(&self) -> Option<AgentLosses> {
        several(&self.last.as_ref()?.agent, self.pages.values().copied().fold(self.witness, u32::max))
    }
}
