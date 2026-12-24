use std::sync::Arc;
use std::time::Duration;

use sift_core::time::Deadline;
use sift_encode::{Encoder, Ranker};
use sift_search::answer::{Answer, Learned, Offer, Refusal, Request};
use sift_search::search;

use crate::kit::Kit;
pub use crate::kit::encoded_sync as encode;

pub fn meant(kit: &Kit, query: &str, size: usize, encoder: Option<&Arc<dyn Encoder>>) -> Result<Answer, Refusal> {
    let deadline = Deadline::within(kit.clock.as_ref(), Duration::from_secs(30));
    let meaning = encoder.map_or(Offer::Off, |encoder| Offer::Ready(Arc::clone(encoder)));
    let learned = Learned { meaning, ranking: Offer::Off };
    search(&kit.pool, &kit.scopes(), &Request::one(query, size), deadline, &learned)
}

pub fn ranked(kit: &Kit, query: &str, size: usize, ranker: &Arc<dyn Ranker>) -> Result<Answer, Refusal> {
    let deadline = Deadline::within(kit.clock.as_ref(), Duration::from_secs(30));
    let learned = Learned { meaning: Offer::Off, ranking: Offer::Ready(Arc::clone(ranker)) };
    search(&kit.pool, &kit.scopes(), &Request::one(query, size), deadline, &learned)
}
