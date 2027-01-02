use sift_core::num::at;
use sift_encode::CallShape;
use sift_infer::session::padding::{Bounds, CallFilling, RowsShape};
use sift_model::formula::Purpose;
use sift_model::prepared_rows::{FullCalls, PreparedRows};
use sift_model::rung::Rung;

#[test]
fn a_call_the_engine_cuts_full_has_as_many_rows_as_the_model_was_prepared_for_at_that_length()
-> Result<(), &'static str> {
    let PreparedRows { bulk, .. } = PreparedRows::of(Purpose::Embedding, Rung { rows: 64, tokens: 8_192 });
    let FullCalls { lengths, steps, area, .. } = bulk.ok_or("an embedding model has bulk calls")?;
    let filled = Some(CallFilling { area: at(area), steps: steps.map(at) });
    let shapes = Bounds { lengths, fewest: 1, known: 9, rows: 64, filled }.shapes();
    let cut = CallShape { size: u64::from(area), rows: 64, lengths };
    let fitting = |tokens: usize| (1..=1_000).take_while(|count| cut.admits(*count, tokens)).count();
    let engine: Vec<RowsShape> =
        shapes.iter().map(|shape| RowsShape { rows: fitting(shape.tokens), ..*shape }).collect();
    assert_eq!(engine, shapes);
    Ok(())
}
