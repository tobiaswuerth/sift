use std::collections::{BTreeMap, BTreeSet};

use sift_core::page::DecoderTask;
use sift_plan::hosting::DevicePlace;
use sift_proto::calls::{CallWork, CropAsked};
use sift_proto::page::Picture;

pub(crate) type Stay = (DevicePlace, u32);

#[derive(Default)]
pub(crate) struct StaysTally {
    short_in_a_row: BTreeMap<Stay, u32>,
    alone_in_a_row: BTreeMap<Stay, u32>,
    room: BTreeMap<DevicePlace, u64>,
    loaded_in: BTreeMap<Stay, u64>,
    shown_short: BTreeSet<Stay>,
    shown_fitting: BTreeSet<Stay>,
}

fn more(stays: &mut BTreeMap<Stay, u32>, stay: Stay) {
    let many = stays.entry(stay).or_insert(0);
    *many = many.saturating_add(1);
}

impl StaysTally {
    pub(crate) fn alone(&self, stay: Stay) -> u32 {
        self.alone_in_a_row.get(&stay).copied().unwrap_or(0)
    }

    pub(crate) fn read(&mut self, place: DevicePlace, room: u64) {
        self.room.insert(place, room);
    }

    pub(crate) fn load(&mut self, stay: Stay) -> u32 {
        self.shown_fitting.remove(&stay);
        if self.shown_short.remove(&stay) {
            more(&mut self.short_in_a_row, stay);
        }
        let room = self.room.get(&stay.0).copied().unwrap_or(0);
        if self.loaded_in.insert(stay, room).is_some_and(|before| before < room) {
            self.short_in_a_row.remove(&stay);
        }
        self.short_in_a_row.get(&stay).copied().unwrap_or(0).saturating_add(1)
    }

    pub(crate) fn fits(&mut self, stay: Stay) {
        self.short_in_a_row.remove(&stay);
        self.alone_in_a_row.remove(&stay);
        self.shown_short.remove(&stay);
        self.shown_fitting.insert(stay);
    }

    pub(crate) fn lacks(&mut self, stay: Stay) {
        self.shown_short.insert(stay);
    }

    pub(crate) fn end_short_alone(&mut self, stay: Stay) {
        if !self.shown_fitting.contains(&stay) {
            more(&mut self.alone_in_a_row, stay);
        }
    }
}

const LOST_BEFORE_FAILED: u32 = 2;

#[derive(Default)]
pub(crate) struct CallsTally {
    asked: BTreeMap<u64, CallWork>,
    lost: BTreeMap<u64, u32>,
    answered: BTreeSet<u64>,
}

fn work_of(id: u64, model: u32) -> CallWork {
    if model == 1 {
        return CallWork::Encode { rows: vec![vec![u32::try_from(id).unwrap_or(0), 2]] };
    }
    let drawn = Picture::new(1, 1, id.to_be_bytes().into_iter().skip(5).collect());
    let crop = |picture| CropAsked { task: DecoderTask::Text, picture };
    CallWork::Read { crops: drawn.into_iter().map(crop).collect() }
}

impl CallsTally {
    pub(crate) fn ask(&mut self, model: u32) -> (u64, CallWork) {
        let id = u64::try_from(self.asked.len()).unwrap_or(0).saturating_add(1);
        let work = work_of(id, model);
        self.asked.insert(id, work.clone());
        (id, work)
    }

    pub(crate) fn asked_as(&self, work: &CallWork) -> u64 {
        self.asked.iter().find(|(_, asked)| *asked == work).map_or(0, |(id, _)| *id)
    }

    pub(crate) fn lose(&mut self, id: u64) {
        let many = self.lost.entry(id).or_insert(0);
        *many = many.saturating_add(1);
    }

    pub(crate) fn may_fail(&self, id: u64) -> bool {
        self.lost.get(&id).is_some_and(|lost| *lost >= LOST_BEFORE_FAILED)
    }

    pub(crate) fn answer(&mut self, id: u64) {
        self.answered.insert(id);
    }

    pub(crate) fn waiting(&self) -> Vec<u64> {
        self.asked.keys().filter(|id| !self.answered.contains(id)).copied().collect()
    }
}
