use std::sync::Arc;

use sift_sched::chain::Chain;
use sift_store::holds::holders;

use super::document_in_hand::{DocumentInHand, WholeInHand};
use crate::run::{Run, ask_work, checked};
use crate::stages::CONVERT;
use crate::work::{WholeDocument, Word, Work};

pub(super) struct HandOver<'a> {
    pub(super) run: &'a Run,
    pub(super) chain: &'a Arc<Chain<Work>>,
}

impl HandOver<'_> {
    pub(super) fn hand_on(&self, document: DocumentInHand<'_>) {
        let WholeInHand { taken, listed } = document.into();
        let (content, run) = (taken.content(), self.run);
        let (snapshot, io) = (run.collection.snapshot(), run.collection.working());
        let files = checked(run, holders(io, snapshot.holds(), &content), Vec::new());
        let stands = files.iter().find(|held| run.held_paths.is_held(&held.path)).or_else(|| files.first());
        let address = stands.map_or_default(|held| held.path.clone());
        let whole = Box::new(WholeDocument { content, address, listed });
        taken.hand_on(|| {
            ask_work(run);
            self.chain.feed(CONVERT, Work::Word(Word::Whole(whole)), 1);
        });
    }
}
