use sift_infer::loaded::Loaded;
use sift_model::package::Device as PackageDevice;
use sift_testkit::tiny::TinyModel;

use crate::Tested;
use crate::graph;
use crate::rig::{MUTED, apart, model, muted};
use crate::session::{Fixture, Sample, embedding_reference, placed, recipe, reference, runtime};

fn loaded(fixture: &Fixture) -> Result<Loaded, Box<dyn std::error::Error>> {
    Ok(Loaded::of(runtime()?.processor(&fixture.package)?, &fixture.package))
}

#[test]
fn a_call_the_model_refuses_leaves_the_loaded_model_in_place() -> Tested {
    let (_folder, package, mut held) = model(TinyModel::Qwen3)?;
    std::fs::remove_file(package.files(PackageDevice::Cpu).graph)?;
    let unknown = held.embed(&[vec![1, 100_000, 2]]).err().ok_or("an unknown token")?.to_string();
    assert!(unknown.starts_with("a row holds the token 100000, but the model knows only "), "{unknown}");
    let empty = held.embed(&[Vec::new()]).err().ok_or("an empty row")?.to_string();
    assert_eq!(empty, "a row holds no token: every row needs at least one");
    assert_eq!(held.embed(&[vec![1, 5, 2]])?.len(), usize::try_from(package.formula().width)?);
    Ok(())
}

#[test]
fn a_run_without_a_vector_even_for_a_row_of_the_reference_has_failed() -> Tested {
    let pair = [vec![1_u32], vec![2]];
    let fixture =
        placed(&graph::lonely()?, &recipe("embedding", graph::WIDTH, "lonely", 0.99), &embedding_reference(&pair)?)?;
    let mut held = loaded(&fixture)?;
    let said = held.embed(&[vec![1, 5, 2]]).err().map(|breakdown| breakdown.to_string());
    assert_eq!(said.as_deref(), Some("the graph answered a value that is not a number"));
    assert_eq!(held.embed(&pair)?.len(), pair.len().saturating_mul(graph::WIDTH));
    Ok(())
}

#[test]
fn a_run_of_nothing_but_rows_without_a_vector_is_answered_as_it_is_and_the_model_stays_loaded() -> Tested {
    let (_folder, package, mut held) = muted()?;
    std::fs::remove_file(package.files(PackageDevice::Cpu).graph)?;
    let values = held.embed(&[vec![MUTED], vec![MUTED, MUTED]])?;
    let width = usize::try_from(package.formula().width)?;
    assert_eq!(values.len(), width.saturating_mul(2));
    assert!(values.iter().all(|value| value.is_nan()), "{values:?}");
    assert_eq!(held.embed(&[vec![1, 5, 2]])?.len(), width);
    Ok(())
}

#[test]
fn a_row_that_is_no_number_is_sent_as_it_is_beside_the_sound_ones_and_the_model_stays_loaded() -> Tested {
    let (_folder, package, mut held) = muted()?;
    std::fs::remove_file(package.files(PackageDevice::Cpu).graph)?;
    let values = held.embed(&[vec![1, 5, 2], vec![MUTED]])?;
    let (sound, void) = values.split_at(usize::try_from(package.formula().width)?);
    assert!(void.iter().all(|value| value.is_nan()) && !void.is_empty(), "{void:?}");
    assert!(apart(sound, &held.embed(&[vec![1, 5, 2]])?) < 1e-5);
    Ok(())
}

#[test]
fn a_pair_without_a_score_is_sent_as_it_is_beside_the_sound_ones_and_the_model_stays_loaded() -> Tested {
    let samples = [vec![1], vec![2, 3]].map(|row| Sample { row, output: vec![1.0] });
    let fixture = placed(&graph::hollow()?, &recipe("ranking", 1, "hollow", 0.99), &reference(1, samples.into())?)?;
    let mut held = loaded(&fixture)?;
    std::fs::remove_file(fixture.package.files(PackageDevice::Cpu).graph)?;
    let nan = |scores: &[f32]| scores.iter().map(|score| score.is_nan()).collect::<Vec<bool>>();
    assert_eq!(nan(&held.score(&[vec![1], vec![0], vec![2]])?), [false, true, false]);
    assert_eq!(nan(&held.score(&[vec![0], vec![0, 0]])?), [true, true]);
    assert_eq!(held.score(&[vec![4]])?, [1.0]);
    Ok(())
}

#[test]
fn a_run_without_a_score_even_for_a_row_of_the_reference_has_failed() -> Tested {
    let mut samples = Vec::new();
    for row in [vec![1], vec![2], vec![3]] {
        let output = vec![graph::expected_score(&row)?];
        samples.push(Sample { row, output });
    }
    let fixture = placed(&graph::forlorn()?, &recipe("ranking", 1, "forlorn", 0.99), &reference(1, samples)?)?;
    let mut held = loaded(&fixture)?;
    assert_eq!(held.score(&[])?, Vec::<f32>::new());
    let said = held.score(&[vec![1, 5, 2]]).err().map(|breakdown| breakdown.to_string());
    assert_eq!(said.as_deref(), Some("the graph answered a value that is not a number"));
    assert_eq!(held.score(&[vec![1], vec![2], vec![3]])?.len(), 3);
    Ok(())
}
