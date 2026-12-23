use sift_infer::loaded::Loaded;
use sift_model::libraries::ModelRoute;
use sift_model::package::Device as PackageDevice;
use sift_proto::message::Message;
use sift_testkit::tiny::TinyModel;

use crate::Tested;
use crate::graph;
use crate::rig::{MUTED, apart, model, muted};
use crate::serve::{call, encoded, failure, hello, refusal, replies, vectors};
use crate::session::{Fixture, Sample, embedding_reference, placed, recipe, reference, runtime};

#[test]
fn a_call_the_model_refuses_leaves_the_loaded_model_in_place() -> Tested {
    let (_folder, package, loaded) = model(TinyModel::Qwen3)?;
    std::fs::remove_file(package.files(PackageDevice::Cpu).graph)?;
    let outside = Message::Encode { call: call(5), rows: vec![vec![1, 100_000, 2]] };
    let empty = Message::Encode { call: call(6), rows: vec![Vec::new()] };
    let fine = Message::Encode { call: call(7), rows: vec![vec![1, 5, 2]] };
    let answered = replies(&loaded, &package, &encoded(&[hello(), outside, empty, fine])?)?;
    assert_eq!(answered.len(), 4);
    let (outside_id, unknown) = refusal(answered.get(1)).ok_or("a refusal")?;
    assert_eq!(outside_id, 5);
    assert!(unknown.starts_with("a row holds the token 100000, but the model knows only "), "{unknown}");
    assert_eq!(refusal(answered.get(2)), Some((6, "a row holds no token: every row needs at least one")));
    assert_eq!(vectors(answered.get(3)).map(|(id, _, _)| id), Some(7));
    Ok(())
}

#[test]
fn a_run_without_a_vector_even_for_a_row_of_the_reference_has_failed_and_the_next_call_loads_the_model_anew() -> Tested
{
    let pair = [vec![1_u32], vec![2]];
    let recipe = recipe("embedding", graph::WIDTH, "lonely", 0.99);
    let fixture = placed(&graph::lonely()?, &recipe, &embedding_reference(&pair)?)?;
    let loaded = Loaded::load(&fixture.package, runtime()?, ModelRoute::Cpu)?;
    let alone = Message::Encode { call: call(5), rows: vec![vec![1, 5, 2]] };
    let fine = Message::Encode { call: call(6), rows: pair.to_vec() };
    let answered = replies(&loaded, &fixture.package, &encoded(&[hello(), alone.clone(), fine.clone()])?)?;
    assert_eq!(failure(answered.get(1)), Some((5, "the graph answered a value that is not a number")));
    assert_eq!(vectors(answered.get(2)).map(|(id, _, _)| id), Some(6));
    std::fs::remove_file(fixture.package.files(PackageDevice::Cpu).graph)?;
    let again = replies(&loaded, &fixture.package, &encoded(&[hello(), alone, fine])?)?;
    assert_eq!(failure(again.get(1)).map(|(id, _)| id), Some(5));
    let (unloaded_id, unloaded) = failure(again.get(2)).ok_or("the spent model answered once more")?;
    assert_eq!(unloaded_id, 6);
    assert!(unloaded.starts_with("the runtime failed: "), "{unloaded}");
    Ok(())
}

#[test]
fn a_run_of_nothing_but_rows_without_a_vector_is_answered_as_it_is_and_the_model_stays_loaded() -> Tested {
    let (_folder, package, loaded) = muted()?;
    std::fs::remove_file(package.files(PackageDevice::Cpu).graph)?;
    let silent = Message::Encode { call: call(5), rows: vec![vec![MUTED], vec![MUTED, MUTED]] };
    let fine = Message::Encode { call: call(6), rows: vec![vec![1, 5, 2]] };
    let answered = replies(&loaded, &package, &encoded(&[hello(), silent, fine])?)?;
    let (id, width, values) = vectors(answered.get(1)).ok_or("vectors")?;
    assert_eq!((id, values.len()), (5, usize::try_from(width)?.saturating_mul(2)));
    assert!(values.iter().all(|value| value.is_nan()), "{values:?}");
    assert_eq!(vectors(answered.get(2)).map(|after| after.0), Some(6));
    Ok(())
}

#[test]
fn a_row_that_is_no_number_is_sent_as_it_is_beside_the_sound_ones_and_the_model_stays_loaded() -> Tested {
    let (_folder, package, loaded) = muted()?;
    std::fs::remove_file(package.files(PackageDevice::Cpu).graph)?;
    let mixed = Message::Encode { call: call(5), rows: vec![vec![1, 5, 2], vec![MUTED]] };
    let fine = Message::Encode { call: call(6), rows: vec![vec![1, 5, 2]] };
    let answered = replies(&loaded, &package, &encoded(&[hello(), mixed, fine])?)?;
    let (_, width, values) = vectors(answered.get(1)).ok_or("vectors")?;
    let (sound, void) = values.split_at(usize::try_from(width)?);
    assert!(void.iter().all(|value| value.is_nan()) && !void.is_empty(), "{void:?}");
    let alone = vectors(answered.get(2)).ok_or("vectors")?;
    assert!(apart(sound, alone.2) < 1e-5);
    Ok(())
}

fn hollow() -> Result<Fixture, Box<dyn std::error::Error>> {
    let samples = [vec![1], vec![2, 3]].map(|row| Sample { row, output: vec![1.0] });
    placed(&graph::hollow()?, &recipe("ranking", 1, "hollow", 0.99), &reference(1, samples.into())?)
}

const fn scores(message: Option<&Message>) -> Option<&Vec<f32>> {
    if let Some(Message::Scores { values, .. }) = message { Some(values) } else { None }
}

#[test]
fn a_pair_without_a_score_is_sent_as_it_is_beside_the_sound_ones_and_the_model_stays_loaded() -> Tested {
    let fixture = hollow()?;
    let loaded = Loaded::load(&fixture.package, runtime()?, ModelRoute::Cpu)?;
    std::fs::remove_file(fixture.package.files(PackageDevice::Cpu).graph)?;
    let mixed = Message::Rank { call: call(5), pairs: vec![vec![1], vec![0], vec![2]] };
    let silent = Message::Rank { call: call(6), pairs: vec![vec![0], vec![0, 0]] };
    let fine = Message::Rank { call: call(7), pairs: vec![vec![4]] };
    let answered = replies(&loaded, &fixture.package, &encoded(&[hello(), mixed, silent, fine])?)?;
    let beside = scores(answered.get(1)).ok_or("scores")?;
    assert_eq!(beside.iter().map(|score| score.is_nan()).collect::<Vec<bool>>(), [false, true, false]);
    let alone = scores(answered.get(2)).ok_or("scores")?;
    assert_eq!(alone.iter().map(|score| score.is_nan()).collect::<Vec<bool>>(), [true, true]);
    assert_eq!(scores(answered.get(3)), Some(&vec![1.0]));
    Ok(())
}

#[test]
fn a_run_without_a_score_even_for_a_row_of_the_reference_has_failed_and_the_next_call_loads_the_model_anew() -> Tested {
    let mut samples = Vec::new();
    for row in [vec![1], vec![2]] {
        let output = vec![graph::expected_score(&row)?];
        samples.push(Sample { row, output });
    }
    let recipe = recipe("ranking", 1, "forlorn", 0.99);
    let fixture = placed(&graph::forlorn()?, &recipe, &reference(1, samples)?)?;
    let loaded = Loaded::load(&fixture.package, runtime()?, ModelRoute::Cpu)?;
    assert_eq!(loaded.score(&[])?, Vec::<f32>::new());
    let alone = Message::Rank { call: call(5), pairs: vec![vec![1, 5, 2]] };
    let fine = Message::Rank { call: call(6), pairs: vec![vec![1], vec![2]] };
    let answered = replies(&loaded, &fixture.package, &encoded(&[hello(), alone.clone(), fine.clone()])?)?;
    assert_eq!(failure(answered.get(1)), Some((5, "the graph answered a value that is not a number")));
    assert_eq!(scores(answered.get(2)).map(Vec::len), Some(2));
    std::fs::remove_file(fixture.package.files(PackageDevice::Cpu).graph)?;
    let again = replies(&loaded, &fixture.package, &encoded(&[hello(), alone, fine])?)?;
    assert_eq!(failure(again.get(1)).map(|(id, _)| id), Some(5));
    let (unloaded_id, unloaded) = failure(again.get(2)).ok_or("the spent model answered once more")?;
    assert_eq!(unloaded_id, 6);
    assert!(unloaded.starts_with("the runtime failed: "), "{unloaded}");
    Ok(())
}
