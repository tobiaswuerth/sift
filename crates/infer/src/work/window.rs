use sift_core::num::thin;
use sift_proto::worker::{ModelForm, PictureWindow};

pub const MOST_PICTURES_HELD: usize = 1 << 8;
const MOST_BYTES_AHEAD: u64 = 192 << 20;
const PAGES_AHEAD_OF_A_CARD: u32 = 16;
const PAGES_AHEAD_OF_THE_PROCESSOR: u32 = 2;
const CROPS_AHEAD_OF_A_SEAT: u32 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PicturesTaken {
    Pages,
    Crops { seats: u32 },
}

#[must_use]
pub fn window_of(form: &ModelForm, taken: PicturesTaken) -> PictureWindow {
    let calls = match (taken, form) {
        (PicturesTaken::Crops { seats }, _) => seats.saturating_mul(CROPS_AHEAD_OF_A_SEAT),
        (PicturesTaken::Pages, ModelForm::Engine { .. } | ModelForm::Prepared { .. }) => PAGES_AHEAD_OF_A_CARD,
        (PicturesTaken::Pages, ModelForm::Graph { .. }) => PAGES_AHEAD_OF_THE_PROCESSOR,
    };
    PictureWindow { calls: calls.min(thin(MOST_PICTURES_HELD)), bytes: MOST_BYTES_AHEAD }
}
