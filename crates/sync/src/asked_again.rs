use sift_index::collection::Turn;
use sift_index::snapshot::{Part, vectorless};
use sift_store::failure::Failure;

use crate::plan::{LeftOutPassages, Plan};

fn whole_before_the_first_left_out(part: &Part) -> usize {
    let Some(row) = vectorless(part).min() else { return part.vectors.len() };
    part.vectors.iter().take_while(|file| file.first().saturating_add(file.rows()) <= row).count()
}

pub(crate) fn give_back(turn: Turn<'_>, plan: &Plan) -> Result<(), Failure> {
    if plan.left_out == LeftOutPassages::Stay || plan.encoder.is_none() {
        return Ok(());
    }
    let before = turn.snapshot();
    let mut manifest = before.manifest().clone();
    for (part, segment) in before.parts().iter().zip(&mut manifest.segments) {
        segment.parts.truncate(whole_before_the_first_left_out(part));
    }
    if manifest.segments == before.manifest().segments {
        return Ok(());
    }
    turn.publish(manifest).map(drop)
}
