use sift_core::num::at;
use sift_encode::{Encoder, WorkerFault};

use crate::pass::directed;

pub const CONTROL: &str = "Plain sentences like this one have a vector in every model.";

pub type Judged = Option<Vec<f32>>;

fn beside_a_control(encoder: &dyn Encoder) -> usize {
    at(encoder.model().most_rows).saturating_sub(1).max(1)
}

pub fn accompanied(encoder: &dyn Encoder, rows: &[Vec<u32>]) -> Result<Vec<Vec<u32>>, WorkerFault> {
    let control = encoder.tokens(CONTROL, false)?;
    let parts = rows.chunks(beside_a_control(encoder));
    Ok(parts.flat_map(|part| part.iter().chain([&control])).cloned().collect())
}

#[must_use]
pub fn vouched(encoder: &dyn Encoder, judged: &[Judged], width: usize) -> Option<Vec<Judged>> {
    let mut vouched = Vec::with_capacity(judged.len());
    for part in judged.chunks(beside_a_control(encoder).saturating_add(1)) {
        let (control, rows) = part.split_last()?;
        control.as_ref().and_then(|control| directed(control, width))?;
        vouched.extend_from_slice(rows);
    }
    Some(vouched)
}
