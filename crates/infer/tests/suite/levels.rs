use std::error::Error;

use sift_testkit::seeded::Seeded;

use crate::Tested;
use crate::graph;
use crate::session::{Fixture, Sample, placed, recipe, reference, runtime};

const LONGEST: &str = "\"most_tokens\":500,";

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
