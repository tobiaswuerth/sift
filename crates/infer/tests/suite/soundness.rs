use sift_model::libraries::ModelRoute;

use crate::Tested;
use crate::graph;
use crate::session::{
    Fixture, Sample, embedding, embedding_reference, placed, recipe, reference, refusal, runtime, sample_rows,
};

fn scored_off(by: f32) -> Result<Fixture, Box<dyn std::error::Error>> {
    let mut samples = Vec::new();
    for row in sample_rows() {
        let output = vec![graph::expected_score(&row)? + by];
        samples.push(Sample { row, output });
    }
    placed(&graph::scored()?, &recipe("ranking", 1, "scores", 0.99), &reference(1, samples)?)
}

fn counting(columns: f32) -> Result<Fixture, Box<dyn std::error::Error>> {
    let samples = sample_rows().into_iter().map(|row| Sample { row, output: vec![columns] }).collect();
    placed(&graph::counted()?, &recipe("ranking", 1, "counted", 0.99), &reference(1, samples)?)
}

#[test]
fn an_rtx_context_that_is_refused_is_cleared_for_a_new_one() -> Tested {
    let fixture = embedding()?;
    let folder = fixture.folder.join("engines").join("rtx");
    std::fs::create_dir_all(&folder)?;
    std::fs::write(folder.join("context.onnx"), graph::pooled()?)?;
    std::fs::write(folder.join("context.bin"), b"what the context was built from")?;
    let said = refusal(runtime()?.session(&fixture.package, ModelRoute::Rtx))?;
    assert!(said.starts_with("the runtime failed: "), "{said}");
    assert!(!folder.exists());
    let again = refusal(runtime()?.session(&fixture.package, ModelRoute::Rtx))?;
    assert!(again.starts_with("the runtime failed: "), "{again}");
    Ok(())
}

#[test]
fn a_token_the_model_does_not_know_is_refused_before_the_run() -> Tested {
    let fixture = embedding()?;
    let mut session = runtime()?.session(&fixture.package, ModelRoute::Cpu)?;
    let unknown = session.embed(&[vec![1, 2], vec![3, 4096]]).err().ok_or("an unknown token was run")?;
    assert_eq!(unknown.to_string(), "a row holds the token 4096, but the model knows only 4096: use its own tokenizer");
    assert!(unknown.harmless());
    assert_eq!(session.embed(&[vec![1, 2]])?.len(), 1);
    Ok(())
}

#[test]
fn rows_shorter_than_the_smallest_shape_of_an_engine_reach_the_graph_at_that_shape() -> Tested {
    let fixture = counting(8.0)?;
    let mut session = runtime()?.session(&fixture.package, ModelRoute::Cpu)?;
    assert_eq!(session.score(&[vec![1], vec![2, 3]])?, [8.0, 8.0]);
    assert_eq!(session.score(&[vec![1, 2, 3, 4, 5, 6, 7, 0]])?, [8.0]);
    let unpadded = refusal(runtime()?.session(&counting(5.0)?.package, ModelRoute::Cpu))?;
    assert_eq!(
        unpadded,
        "the reference check found a score 3.0000 off, more than the allowed \
         0.1000"
    );
    Ok(())
}

#[test]
fn a_long_reference_row_is_run_apart_from_the_short_ones() -> Tested {
    let long = vec![1_u32; 100];
    let samples = vec![Sample { row: vec![1, 2, 3], output: vec![8.0] }, Sample { row: long, output: vec![100.0] }];
    let wide = recipe("ranking", 1, "counted", 0.99).replace("\"most_tokens\":8,", "\"most_tokens\":128,");
    let fixture = placed(&graph::counted()?, &wide, &reference(1, samples)?)?;
    let opened = runtime()?.session(&fixture.package, ModelRoute::Cpu).map(|session| session.route());
    assert_eq!(opened.map_err(|breakdown| breakdown.to_string()), Ok(ModelRoute::Cpu));
    let at_the_bound =
        vec![Sample { row: vec![1; 3], output: vec![64.0] }, Sample { row: vec![1; 64], output: vec![64.0] }];
    let together = placed(&graph::counted()?, &wide, &reference(1, at_the_bound)?)?;
    let shared = runtime()?.session(&together.package, ModelRoute::Cpu).map(|session| session.route());
    assert_eq!(shared.map_err(|breakdown| breakdown.to_string()), Ok(ModelRoute::Cpu));
    Ok(())
}

#[test]
fn a_graph_whose_vectors_are_not_of_length_one_is_refused() -> Tested {
    let reference = embedding_reference(&sample_rows())?;
    let fixture = placed(&graph::loose()?, &recipe("embedding", graph::WIDTH, "loose", 0.99), &reference)?;
    let said = refusal(runtime()?.session(&fixture.package, ModelRoute::Cpu))?;
    assert_eq!(said, "the graph answered a vector that is not of length one");
    Ok(())
}

#[test]
fn one_vector_of_another_length_in_the_reference_refuses_a_graph_that_answers_the_others_well() -> Tested {
    for (rows, unsound) in [(vec![vec![1], vec![2]], false), (vec![vec![1], vec![1, 2]], true)] {
        let recipe = recipe("embedding", graph::WIDTH, "stretched", 0.99);
        let fixture = placed(&graph::stretched()?, &recipe, &embedding_reference(&rows)?)?;
        let opened = runtime()?.session(&fixture.package, ModelRoute::Cpu).map(|session| session.route());
        let said = "the graph answered a vector that is not of length one";
        let wanted = if unsound { Err(said.to_owned()) } else { Ok(ModelRoute::Cpu) };
        assert_eq!(opened.map_err(|breakdown| breakdown.to_string()), wanted, "{rows:?}");
    }
    Ok(())
}

#[test]
fn a_ranking_package_whose_reference_scores_differ_is_refused_with_the_gap_found() -> Tested {
    let near = scored_off(0.05)?;
    assert_eq!(
        runtime()?.session(&near.package, ModelRoute::Cpu).map(|session| session.route()).ok(),
        Some(ModelRoute::Cpu)
    );
    let said = refusal(runtime()?.session(&scored_off(0.5)?.package, ModelRoute::Cpu))?;
    assert_eq!(
        said,
        "the reference check found a score 0.5000 off, more than the allowed \
         0.1000"
    );
    Ok(())
}

#[test]
fn a_score_may_differ_from_the_reference_by_a_tenth_and_by_no_more() -> Tested {
    let off = |by: f32| -> Result<Fixture, Box<dyn std::error::Error>> {
        let samples = vec![Sample { row: vec![0], output: vec![by] }];
        placed(&graph::scored()?, &recipe("ranking", 1, "scores", 0.99), &reference(1, samples)?)
    };
    for by in [0.1_f32, -0.1] {
        let opened = runtime()?.session(&off(by)?.package, ModelRoute::Cpu).map(|session| session.route());
        assert_eq!(opened.map_err(|breakdown| breakdown.to_string()), Ok(ModelRoute::Cpu), "{by}");
        let beyond = f32::from_bits(by.to_bits().saturating_add(1));
        let said = refusal(runtime()?.session(&off(beyond)?.package, ModelRoute::Cpu))?;
        assert_eq!(said, "the reference check found a score 0.1000 off, more than the allowed 0.1000");
    }
    Ok(())
}

#[test]
fn a_vector_exactly_as_near_to_the_reference_as_the_recipe_asks_is_accepted() -> Tested {
    let reference = embedding_reference(&[vec![2]])?;
    let fixture = placed(&graph::pooled()?, &recipe("embedding", graph::WIDTH, "vectors", 1.0), &reference)?;
    let opened = runtime()?.session(&fixture.package, ModelRoute::Cpu).map(|session| session.route());
    assert_eq!(opened.map_err(|breakdown| breakdown.to_string()), Ok(ModelRoute::Cpu));
    Ok(())
}
