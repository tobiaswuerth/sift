use std::collections::BTreeSet;
use std::time::Duration;

use sift_infer::loaded::Loaded;
use sift_infer::session::Breakdown;
use sift_infer::timing::{Largest, measured};
use sift_model::libraries::ModelRoute;
use sift_testkit::clock::Still;

use crate::Tested;
use crate::graph;
use crate::session::{embedding_reference, placed, recipe, runtime};

const PREPARING: Duration = Duration::from_secs(1);
const ROOMY: Largest = Largest { rows: 64, tokens: 512 };

fn cells(batch: &[Vec<u32>]) -> u64 {
    batch.iter().map(|row| u64::try_from(row.len()).unwrap_or(u64::MAX)).sum()
}

#[test]
fn a_shape_is_timed_on_its_second_run_so_that_what_a_route_prepares_at_the_first_is_not_counted() -> Tested {
    let clock = Still::default();
    let mut seen = BTreeSet::new();
    let timing = measured(ROOMY, &clock, |batch| {
        let shape = [batch.len(), batch.first().map_or(0, Vec::len)];
        clock.advance(if seen.insert(shape) { PREPARING } else { Duration::from_micros(cells(batch)) });
        Ok(())
    })?;
    let table: Vec<[u32; 3]> = timing.shapes.iter().map(|shape| [shape.rows, shape.tokens, shape.micros]).collect();
    assert_eq!(table, [[1, 8, 8], [1, 64, 64], [8, 8, 64], [8, 64, 512], [32, 8, 256], [32, 64, 2048]]);
    Ok(())
}

#[test]
fn every_row_of_a_timed_batch_holds_a_token_every_model_knows() -> Tested {
    let mut tokens = BTreeSet::new();
    measured(Largest { rows: 5, tokens: 20 }, &Still::default(), |batch| {
        tokens.extend(batch.iter().flatten().copied());
        Ok(())
    })?;
    assert_eq!(tokens.into_iter().collect::<Vec<u32>>(), [1]);
    Ok(())
}

#[test]
fn a_table_never_asks_for_more_rows_or_tokens_than_the_model_takes() -> Tested {
    let timing = measured(Largest { rows: 5, tokens: 20 }, &Still::default(), |_| Ok(()))?;
    let table: Vec<[u32; 3]> = timing.shapes.iter().map(|shape| [shape.rows, shape.tokens, shape.micros]).collect();
    assert_eq!(table, [[1, 8, 1], [1, 20, 1], [5, 8, 1], [5, 20, 1], [5, 8, 1], [5, 20, 1]]);
    Ok(())
}

#[test]
fn a_run_that_fails_leaves_no_table_whether_it_is_the_first_of_a_shape_or_the_timed_one() {
    for failing in 1_u32..=12 {
        let mut runs = 0_u32;
        let made = measured(ROOMY, &Still::default(), |_| {
            runs = runs.saturating_add(1);
            if runs == failing { Err(Breakdown::Empty) } else { Ok(()) }
        });
        assert!(matches!(made, Err(Breakdown::Empty)), "the run {failing}");
        assert_eq!(runs, failing, "nothing runs after the run that failed");
    }
}

#[test]
fn a_model_that_cannot_run_a_shape_of_the_table_has_no_table() -> Tested {
    let pair = [vec![1_u32], vec![2]];
    let recipe = recipe("embedding", graph::WIDTH, "lonely", 0.99);
    let fixture = placed(&graph::lonely()?, &recipe, &embedding_reference(&pair)?)?;
    let loaded = Loaded::load(&fixture.package, runtime()?, ModelRoute::Cpu)?;
    let refused = loaded.measure(&Still::default()).err().map(|failure| failure.to_string());
    assert_eq!(refused.as_deref(), Some("the graph answered a value that is not a number"));
    Ok(())
}
