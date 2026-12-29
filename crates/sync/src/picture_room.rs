use std::sync::Mutex;

use sift_core::held::locked;
use sift_core::num::wide;
use sift_proto::page::Picture;

const PICTURE_ROOM: u64 = 64 << 20;

#[derive(Default)]
pub(crate) struct PictureRoom {
    taken: Mutex<u64>,
}

fn weight(picture: &Picture) -> u64 {
    wide(picture.pixels().len())
}

impl PictureRoom {
    pub(crate) fn keep(&self, picture: Picture) -> Option<Picture> {
        let (mut taken, own) = (locked(&self.taken), weight(&picture));
        if *taken > 0 && taken.saturating_add(own) > PICTURE_ROOM {
            return None;
        }
        *taken = taken.saturating_add(own);
        Some(picture)
    }

    pub(crate) fn forgo(&self, picture: Option<&Picture>) {
        let mut taken = locked(&self.taken);
        *taken = taken.saturating_sub(picture.map_or(0, weight));
    }

    pub(crate) fn half_empty(&self) -> bool {
        *locked(&self.taken) <= PICTURE_ROOM / 2
    }
}
