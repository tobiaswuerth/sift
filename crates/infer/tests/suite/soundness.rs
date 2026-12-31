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
    let said = refusal(runtime()?.prepared(&fixture.package))?;
    assert!(said.starts_with("the runtime failed: "), "{said}");
    assert!(!folder.exists());
    let again = refusal(runtime()?.prepared(&fixture.package))?;
    assert!(again.starts_with("the runtime failed: "), "{again}");
    Ok(())
}

#[test]
fn a_token_the_model_does_not_know_is_refused_before_the_run() -> Tested {
    let fixture = embedding()?;
    let mut session = runtime()?.processor(&fixture.package)?;
    let unknown = session.embed(&[vec![1, 2], vec![3, 4096]]).err().ok_or("an unknown token was run")?;
    assert_eq!(unknown.to_string(), "a row holds the token 4096, but the model knows only 4096: use its own tokenizer");
    assert!(unknown.harmless());
    assert_eq!(session.embed(&[vec![1, 2]])?.len(), 1);
    Ok(())
}

#[test]
fn rows_shorter_than_the_smallest_shape_of_an_engine_reach_the_graph_at_that_shape() -> Tested {
    let fixture = counting(8.0)?;
    let mut session = runtime()?.processor(&fixture.package)?;
    assert_eq!(session.score(&[vec![1], vec![2, 3]])?, [8.0, 8.0]);
    assert_eq!(session.score(&[vec![1, 2, 3, 4, 5, 6, 7, 0]])?, [8.0]);
    let unpadded = refusal(runtime()?.processor(&counting(5.0)?.package))?;
    assert_eq!(
        unpadded,
        "the reference check found a score 3.0000 off, more than the allowed \
         0.1000"
    );
    Ok(())
}

#[test]
fn a_long_reference_row_is_run_apart_from_the_short_ones() -> Tested {
    let leaning = |tokens: f32| vec![tokens / tokens.hypot(1.0), 1.0 / tokens.hypot(1.0)];
    let wide = recipe("embedding", 2, "leaning", 0.999).replace("\"most_tokens\":8,", "\"most_tokens\":128,");
    let apart =
        [Sample { row: vec![1, 2, 3], output: leaning(8.0) }, Sample { row: vec![1; 100], output: leaning(100.0) }];
    let together =
        [Sample { row: vec![1; 3], output: leaning(64.0) }, Sample { row: vec![1; 64], output: leaning(64.0) }];
    for samples in [apart, together] {
        let fixture = placed(&graph::leaning()?, &wide, &reference(2, samples.into())?)?;
        let opened = runtime()?.processor(&fixture.package).map(|session| session.route());
        assert_eq!(opened.map_err(|breakdown| breakdown.to_string()), Ok(ModelRoute::Cpu));
    }
    Ok(())
}

#[test]
fn a_pair_is_padded_by_its_own_length_whatever_pairs_stand_beside_it() -> Tested {
    let wide = recipe("ranking", 1, "counted", 0.99).replace("\"most_tokens\":8,", "\"most_tokens\":500,");
    let samples = vec![Sample { row: vec![1, 2, 3], output: vec![128.0] }];
    let fixture = placed(&graph::counted()?, &wide, &reference(1, samples)?)?;
    let mut session = runtime()?.processor(&fixture.package)?;
    let pairs = [3, 500, 129, 128, 1, 256, 385].map(|length| vec![1; length]);
    let padded = [128.0, 500.0, 256.0, 128.0, 128.0, 256.0, 500.0];
    assert_eq!(session.score(&pairs)?, padded);
    for (pair, tokens) in pairs.into_iter().zip(padded) {
        assert_eq!(session.score(&[pair])?, [tokens]);
    }
    Ok(())
}

#[test]
fn a_graph_whose_vectors_are_not_of_length_one_is_refused() -> Tested {
    let reference = embedding_reference(&sample_rows())?;
    let fixture = placed(&graph::loose()?, &recipe("embedding", graph::WIDTH, "loose", 0.99), &reference)?;
    let said = refusal(runtime()?.processor(&fixture.package))?;
    assert_eq!(said, "the graph answered a vector that is not of length one");
    Ok(())
}

#[test]
fn one_vector_of_another_length_in_the_reference_refuses_a_graph_that_answers_the_others_well() -> Tested {
    for (rows, unsound) in [(vec![vec![1], vec![2]], false), (vec![vec![1], vec![1, 2]], true)] {
        let recipe = recipe("embedding", graph::WIDTH, "stretched", 0.99);
        let fixture = placed(&graph::stretched()?, &recipe, &embedding_reference(&rows)?)?;
        let opened = runtime()?.processor(&fixture.package).map(|session| session.route());
        let said = "the graph answered a vector that is not of length one";
        let wanted = if unsound { Err(said.to_owned()) } else { Ok(ModelRoute::Cpu) };
        assert_eq!(opened.map_err(|breakdown| breakdown.to_string()), wanted, "{rows:?}");
    }
    Ok(())
}

#[test]
fn a_ranking_package_whose_reference_scores_differ_is_refused_with_the_gap_found() -> Tested {
    let near = scored_off(0.05)?;
    assert_eq!(runtime()?.processor(&near.package).map(|session| session.route()).ok(), Some(ModelRoute::Cpu));
    let said = refusal(runtime()?.processor(&scored_off(0.5)?.package))?;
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
        let opened = runtime()?.processor(&off(by)?.package).map(|session| session.route());
        assert_eq!(opened.map_err(|breakdown| breakdown.to_string()), Ok(ModelRoute::Cpu), "{by}");
        let beyond = f32::from_bits(by.to_bits().saturating_add(1));
        let said = refusal(runtime()?.processor(&off(beyond)?.package))?;
        assert_eq!(said, "the reference check found a score 0.1000 off, more than the allowed 0.1000");
    }
    Ok(())
}

#[test]
fn a_vector_exactly_as_near_to_the_reference_as_the_recipe_asks_is_accepted() -> Tested {
    let reference = embedding_reference(&[vec![2]])?;
    let fixture = placed(&graph::pooled()?, &recipe("embedding", graph::WIDTH, "vectors", 1.0), &reference)?;
    let opened = runtime()?.processor(&fixture.package).map(|session| session.route());
    assert_eq!(opened.map_err(|breakdown| breakdown.to_string()), Ok(ModelRoute::Cpu));
    Ok(())
}
