use sift_core::hash::ContentHash;
use sift_proto::page::Picture;
use sift_proto::reading::PageText;

use crate::losses::MOST_RUNS;

#[derive(Clone)]
pub(super) struct WrittenPage {
    pub(super) picture: Picture,
    pub(super) hash: ContentHash,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum WordsSeen {
    Words,
    Nothing,
}

impl WordsSeen {
    pub(super) fn of(text: &PageText) -> Self {
        if text.lettered() { Self::Words } else { Self::Nothing }
    }
}

#[derive(Default)]
enum WitnessState {
    #[default]
    Nothing,
    Asked(WrittenPage),
    Written(WrittenPage),
}

#[derive(Default)]
pub(super) struct Witness {
    state: WitnessState,
    ends: u32,
    wrote: Option<u32>,
}

impl Witness {
    pub(super) const fn end(&mut self) {
        self.ends = self.ends.saturating_add(1);
    }

    pub(super) fn offer(&mut self, page: impl FnOnce() -> WrittenPage) {
        if matches!(self.state, WitnessState::Nothing) {
            self.state = WitnessState::Asked(page());
        }
    }

    pub(super) fn hear(&mut self, picture: &ContentHash, written: WordsSeen) {
        let wrote = written == WordsSeen::Words;
        self.wrote = if wrote { Some(self.ends) } else { self.wrote };
        if !matches!(&self.state, WitnessState::Asked(page) if page.hash == *picture) {
            return;
        }
        if let (WitnessState::Asked(page), true) = (std::mem::take(&mut self.state), wrote) {
            self.state = WitnessState::Written(page);
        }
    }

    pub(super) fn wrote_since_a_page_began_to_fail(&self) -> bool {
        let first = self.ends.saturating_sub(MOST_RUNS.saturating_sub(1));
        self.wrote.is_some_and(|wrote| wrote >= first)
    }

    pub(super) const fn page(&self) -> Option<&WrittenPage> {
        if let WitnessState::Written(page) = &self.state { Some(page) } else { None }
    }
}
