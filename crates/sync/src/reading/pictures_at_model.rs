use std::collections::VecDeque;

use super::picture_at_model::{LookedAtAs, ModelSide, PictureAtModel};
use super::wanted::WantedPictures;

const MOST_AT_MODEL: usize = 64;

#[derive(Default)]
pub(super) struct PicturesAtModel {
    asked: Vec<PictureAtModel>,
    again: VecDeque<PictureAtModel>,
}

pub(super) enum AskedAgain {
    NothingIs,
    Waits,
    Next(Box<PictureAtModel>),
}

impl PicturesAtModel {
    pub(super) fn add(&mut self, one: PictureAtModel) {
        self.asked.push(one);
    }

    pub(super) fn take(&mut self) -> Vec<PictureAtModel> {
        std::mem::take(&mut self.asked)
    }

    pub(super) fn ask_first(&mut self, one: PictureAtModel) {
        self.again.push_front(one);
    }

    pub(super) fn ask_later(&mut self, one: PictureAtModel) {
        self.again.push_back(one);
    }

    pub(super) fn next_again(&mut self) -> AskedAgain {
        let Some(first) = self.again.pop_front() else { return AskedAgain::NothingIs };
        if first.alone() && !self.asked.is_empty() {
            self.again.push_front(first);
            return AskedAgain::Waits;
        }
        AskedAgain::Next(Box::new(first))
    }

    pub(super) fn hand_out(&mut self, side: &ModelSide<'_>, wanted: &WantedPictures<'_>) -> bool {
        self.asked.retain(|one| one.calls_out() > 0 || is_wanted(one, wanted));
        self.again.retain(|one| is_wanted(one, wanted));
        let goes_on = |one: &&mut PictureAtModel| !one.lost() && is_wanted(one, wanted);
        self.asked.iter_mut().filter(goes_on).for_each(|one| side.hand_out(one));
        self.asked.iter().any(PictureAtModel::lost)
    }

    pub(super) fn full(&self, side: &ModelSide<'_>) -> bool {
        let crowded = self.asked.len() >= MOST_AT_MODEL || !side.models.outliner.standing().roomy;
        crowded || self.asked.iter().any(PictureAtModel::alone)
    }

    pub(super) fn none(&self) -> bool {
        self.asked.is_empty() && self.again.is_empty()
    }

    pub(super) fn calls_out(&self) -> usize {
        self.asked.iter().map(PictureAtModel::calls_out).fold(0, usize::saturating_add)
    }

    pub(super) fn most_lost(&self) -> u32 {
        self.asked.iter().chain(&self.again).map(|one| one.runs.lost()).max().unwrap_or_default()
    }
}

pub(super) fn is_wanted(one: &PictureAtModel, wanted: &WantedPictures<'_>) -> bool {
    one.looked_at_as != LookedAtAs::Page || wanted.turn(&one.hash).is_some()
}
