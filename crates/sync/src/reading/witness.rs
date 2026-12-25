use sift_core::hash::ContentHash;
use sift_core::page::PageTask;
use sift_proto::page::Picture;
use sift_proto::reading::PageText;

use super::bench::PAGE_TRIES;

#[derive(Clone)]
pub(super) struct WrittenPage {
    pub(super) task: PageTask,
    pub(super) picture: Picture,
    pub(super) hash: ContentHash,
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

    pub(super) fn hear(&mut self, picture: &ContentHash, seen: Option<&PageText>) {
        let wrote = seen.is_some_and(PageText::lettered);
        self.wrote = if wrote { Some(self.ends) } else { self.wrote };
        if !matches!(&self.state, WitnessState::Asked(page) if page.hash == *picture) {
            return;
        }
        if let (WitnessState::Asked(page), true) = (std::mem::take(&mut self.state), wrote) {
            self.state = WitnessState::Written(page);
        }
    }

    pub(super) fn wrote_since_a_page_began_to_fail(&self) -> bool {
        let first = self.ends.saturating_sub(PAGE_TRIES.saturating_sub(1));
        self.wrote.is_some_and(|wrote| wrote >= first)
    }

    pub(super) fn page(&self) -> Option<WrittenPage> {
        if let WitnessState::Written(page) = &self.state { Some(page.clone()) } else { None }
    }
}
