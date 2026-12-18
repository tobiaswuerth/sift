use std::sync::Arc;
use std::time::Duration;

use sift_core::time::Deadline;
use sift_encode::Encoder;
use sift_search::answer::{Answer, Encoding, Refusal, Request};
use sift_search::search;
use sift_store::failure::Failure;
use sift_sync::meaning::{Meaning, encoded};

use crate::kit::Kit;

/// Adds vectors to the passages the kit's last sync indexed.
pub fn encode(kit: &Kit, encoder: &Arc<dyn Encoder>, every: Duration) -> Result<Meaning, Failure> {
    encoded(&kit.pool, &kit.collection, encoder, every, &|_| {})
}

/// Searches the kit's collection by words and, with an encoder, by meaning.
pub fn meant(kit: &Kit, query: &str, size: usize, encoder: Option<&Arc<dyn Encoder>>) -> Result<Answer, Refusal> {
    let deadline = Deadline::within(kit.clock.as_ref(), Duration::from_secs(30));
    search(
        &kit.pool,
        &kit.scopes(),
        &Request::one(query, size),
        deadline,
        encoder.map_or(Encoding::Off, Encoding::Ready),
    )
}
