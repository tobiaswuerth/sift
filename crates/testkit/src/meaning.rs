use std::sync::Arc;

use sift_core::held::Asker;
use sift_encode::{Encoder, Ranker};
use sift_search::answer::{Answer, Learned, Offer, Request};
use sift_search::refusal::Refusal;
use sift_search::search;

use crate::kit::Kit;
pub use crate::kit::encoded_sync as encode;

pub fn meant(kit: &Kit, query: &str, size: usize, encoder: Option<&Arc<dyn Encoder>>) -> Result<Answer, Refusal> {
    let meaning = encoder.map_or(Offer::Off, |encoder| Offer::Ready(Arc::clone(encoder)));
    let learned = Learned { meaning, ranking: Offer::Off, asker: Asker::default() };
    search(&kit.pool, &kit.scopes(), &Request::one(query, size), &learned)
}

pub fn ranked(kit: &Kit, query: &str, size: usize, ranker: &Arc<dyn Ranker>) -> Result<Answer, Refusal> {
    let learned = Learned { meaning: Offer::Off, ranking: Offer::Ready(Arc::clone(ranker)), asker: Asker::default() };
    search(&kit.pool, &kit.scopes(), &Request::one(query, size), &learned)
}
