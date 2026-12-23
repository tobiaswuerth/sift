use sift_model::package::Device as PackageDevice;
use sift_proto::message::Message;
use sift_testkit::tiny::{Pooled, TinyModel};

use crate::Tested;
use crate::rig::{MUTED, apart, model, muted};
use crate::serve::{call, encoded, failure, hello, refusal, replies, vectors};

#[test]
fn a_call_the_model_refuses_leaves_the_loaded_model_in_place() -> Tested {
    let (_folder, package, loaded) = model(TinyModel::Qwen3, Pooled::Last)?;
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
fn a_run_that_fails_is_answered_as_failed_and_the_next_call_loads_the_model_anew() -> Tested {
    let (_folder, package, loaded) = muted()?;
    let silent = Message::Encode { call: call(5), rows: vec![vec![MUTED]] };
    let fine = Message::Encode { call: call(6), rows: vec![vec![1, 5, 2]] };
    let answered = replies(&loaded, &package, &encoded(&[hello(), silent.clone(), fine.clone()])?)?;
    assert_eq!(failure(answered.get(1)), Some((5, "the graph answered a value that is not a number")));
    assert_eq!(vectors(answered.get(2)).map(|(id, _, _)| id), Some(6));
    std::fs::remove_file(package.files(PackageDevice::Cpu).graph)?;
    let again = replies(&loaded, &package, &encoded(&[hello(), silent, fine])?)?;
    assert_eq!(failure(again.get(1)).map(|(id, _)| id), Some(5));
    let (unloaded_id, unloaded) = failure(again.get(2)).ok_or("the spent model answered once more")?;
    assert_eq!(unloaded_id, 6);
    assert!(unloaded.starts_with("no route could run the package: cpu: the runtime failed: "), "{unloaded}");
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
