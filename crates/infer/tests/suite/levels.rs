use std::error::Error;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use sift_infer::loaded::Loaded;
use sift_infer::prepared_parts::row_parts;
use sift_infer::session::shapes_met::{AsideTold, StandsAside};
use sift_infer::session::{Preparing, RowSessions, RowsPreparing, SearchSessions, Session};
use sift_model::package::Package;
use sift_testkit::latch::Latch;
use sift_testkit::seeded::Seeded;

use crate::Tested;
use crate::graph;
use crate::plain_provider::PlainRoute;
use crate::session::{Fixture, Sample, placed, recipe, reference, runtime};

const LONGEST: &str = "\"most_tokens\":500,";
const WAIT: Duration = Duration::from_secs(8);

#[derive(Default)]
struct Met {
    came: [Latch; 2],
    alone: AtomicBool,
}

struct Waiting {
    met: Arc<Met>,
    here: usize,
}

impl StandsAside for Waiting {
    fn aside(&self) {
        for (place, came) in self.met.came.iter().enumerate() {
            if place == self.here {
                came.release();
            } else if came.closed_after(WAIT) {
                self.met.alone.store(true, Ordering::SeqCst);
            }
        }
    }

    fn back(&self) {}
}

fn waiting(package: &Package, met: &Arc<Met>, here: usize) -> Result<Session, Box<dyn Error>> {
    let told = AsideTold::default();
    let session = runtime()?.telling(&told).processor(package)?;
    let waits: Arc<dyn StandsAside> = Arc::new(Waiting { met: Arc::clone(met), here });
    told.attend(&waits);
    Ok(session)
}

fn longer(written: &str) -> String {
    written.replace("\"most_tokens\":8,", LONGEST)
}

fn crowded() -> Result<Fixture, Box<dyn Error>> {
    let samples = vec![Sample { row: vec![1, 2, 3], output: vec![256.0] }];
    let wide = longer(&recipe("ranking", 1, "crowded", 0.99));
    placed(&graph::crowded()?, &wide, &reference(1, samples)?)
}

fn summed(graph: &[u8], output: &str, wanted: f32) -> Result<Fixture, Box<dyn Error>> {
    let samples = vec![Sample { row: vec![1, 2, 3], output: vec![wanted] }];
    placed(graph, &longer(&recipe("ranking", 1, output, 0.99)), &reference(1, samples)?)
}

#[test]
fn a_call_of_a_level_holds_the_rows_of_that_level_and_a_lone_row_twice() -> Tested {
    let fixture = crowded()?;
    let mut session = runtime()?.processor(&fixture.package)?;
    let cases: [(&[usize], &[f32]); 8] = [
        (&[], &[]),
        (&[3], &[256.0]),
        (&[3, 128], &[256.0, 256.0]),
        (&[3, 128, 1], &[384.0, 384.0, 384.0]),
        (&[128, 129, 500], &[256.0, 512.0, 1000.0]),
        (&[500, 129, 128], &[1000.0, 512.0, 256.0]),
        (&[200, 3, 500, 5, 256], &[512.0, 256.0, 1000.0, 256.0, 512.0]),
        (&[5, 256, 200, 500, 3], &[256.0, 512.0, 512.0, 1000.0, 256.0]),
    ];
    for (lengths, wanted) in cases {
        let rows: Vec<Vec<u32>> = lengths.iter().map(|length| vec![1; *length]).collect();
        assert_eq!(session.score(&rows)?, wanted, "{lengths:?}");
    }
    let over = session.score(&[vec![1], vec![1; 501]]).err().map(|breakdown| breakdown.to_string());
    let told = over.as_deref().map(|said| said.contains("501"));
    assert_eq!(told, Some(true), "{over:?}");
    Ok(())
}

#[test]
fn a_prepared_model_scores_a_level_in_calls_of_twenty_rows_and_fills_the_last_to_a_multiple_of_five() -> Tested {
    let samples = vec![Sample { row: vec![1, 2, 3], output: vec![640.0] }];
    let wide = longer(&recipe("ranking", 1, "crowded", 0.99));
    let fixture = placed(&graph::crowded()?, &wide, &reference(1, samples)?)?;
    let (route, folder) = (PlainRoute::new()?, tempfile::tempdir()?);
    let parts = row_parts(fixture.package.formula(), folder.path());
    let searched = &AsideTold::default();
    let asked = RowsPreparing { parts: &parts, preparing: Preparing::Anew, told: &|_| (), searched };
    let RowSessions::Searched(SearchSessions { first: mut session, .. }) =
        route.runtime.prepared(&fixture.package, &asked)?
    else {
        return Err("not searched".into());
    };
    let wanted: Vec<f32> = [vec![2_560.0; 40], vec![1_280.0; 8]].concat();
    assert_eq!(session.score(&vec![vec![1; 3]; 48])?, wanted);
    Ok(())
}

#[test]
fn a_fault_in_a_later_level_is_the_fault_of_the_whole_call() -> Tested {
    let fixture = summed(&graph::scored()?, "scores", graph::expected_score(&[1, 2, 3])?)?;
    let mut session = runtime()?.processor(&fixture.package)?;
    let beyond_the_table = vec![9_u32; 200];
    for rows in [[vec![1], beyond_the_table.clone()], [beyond_the_table, vec![1]]] {
        let said = session.score(&rows).map_err(|breakdown| breakdown.to_string());
        let failed = said.as_ref().err().map(|said| said.starts_with("the runtime failed: "));
        assert_eq!(failed, Some(true), "{said:?}");
    }
    assert_eq!(session.score(&[vec![1]])?, [graph::expected_score(&[1])?]);
    Ok(())
}

#[test]
fn a_ranking_model_scores_two_levels_of_a_question_in_its_two_sessions_at_once() -> Tested {
    let fixture = summed(&graph::counted()?, "counted", 128.0)?;
    let met = Arc::new(Met::default());
    let [first, beside] = [0, 1].map(|here| waiting(&fixture.package, &met, here));
    let sessions = SearchSessions { first: first?, beside: vec![beside?] };
    let pairs = [5, 200, 7, 220, 9, 240].map(|length| vec![1; length]);
    let scores = Loaded::searching(sessions, &fixture.package).score(&pairs)?;
    assert_eq!(scores, [128.0, 256.0, 128.0, 256.0, 128.0, 256.0]);
    assert!(!met.alone.load(Ordering::SeqCst), "one session waited for the other in vain");
    Ok(())
}

#[test]
fn the_levels_of_a_call_are_run_from_the_one_with_most_tokens_in_all_to_the_one_with_fewest() -> Tested {
    let fixture = summed(&graph::scored()?, "scores", graph::expected_score(&[1, 2, 3])?)?;
    let mut session = runtime()?.processor(&fixture.package)?;
    let (short, long) = (vec![9_u32; 5], vec![10_u32; 200]);
    for (shorts, first) in [(3, "idx=10"), (5, "idx=9")] {
        let rows = [vec![short.clone(); shorts], vec![long.clone()]].concat();
        let said = session.score(&rows).map_err(|breakdown| breakdown.to_string());
        let failed = said.as_ref().err().map(|said| said.contains(first));
        assert_eq!(failed, Some(true), "{shorts} short rows: {said:?}");
    }
    Ok(())
}

#[test]
fn a_rows_score_is_that_of_the_row_and_its_level_in_any_company_and_order() -> Tested {
    let padded = summed(&graph::counted()?, "counted", 128.0)?;
    let content = summed(&graph::scored()?, "scores", graph::expected_score(&[1, 2, 3])?)?;
    let mut levelled = runtime()?.processor(&padded.package)?;
    let mut summing = runtime()?.processor(&content.package)?;
    let mut seeded = Seeded::new(775);
    for _ in 0..100 {
        let mut rows = Vec::new();
        for _ in 0..seeded.below(12) {
            let length = usize::try_from(seeded.below(500))?.saturating_add(1);
            let word = u32::try_from(seeded.below(u64::try_from(graph::WORDS)?))?;
            rows.push(vec![word; length]);
        }
        let mut levels = Vec::new();
        let mut sums = Vec::new();
        for row in &rows {
            levels.push(f32::from(u16::try_from(row.len().next_multiple_of(128).min(500))?));
            sums.push(graph::expected_score(row)?);
        }
        assert_eq!(levelled.score(&rows)?, levels);
        assert_eq!(summing.score(&rows)?, sums);
    }
    Ok(())
}
