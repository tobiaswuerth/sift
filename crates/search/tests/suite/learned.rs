use std::sync::Arc;

use sift_encode::Encoder;
use sift_search::answer::{Learned, Offer};

pub(crate) fn ready(encoder: &Arc<dyn Encoder>) -> Learned {
    Learned { meaning: Offer::Ready(Arc::clone(encoder)), ranking: Offer::Off, ..Learned::default() }
}

pub(crate) fn unready(why: &str) -> Learned {
    Learned { meaning: Offer::Unready(why.to_owned()), ranking: Offer::Off, ..Learned::default() }
}

pub(crate) fn from(encoder: Option<&Arc<dyn Encoder>>) -> Learned {
    encoder.map_or_else(Learned::default, ready)
}
