use sift_encode::{CallShape, Encoder, ModelSeam, TextRole, Urgency, WorkOwed, WorkerFault};
use sift_testkit::clock::until;
use sift_testkit::encoder::{Fake, Fed, Manner, at_hand};
use std::sync::Arc;
use std::time::Duration;

type Tested = Result<(), Box<dyn std::error::Error>>;

fn encoded(fake: &Fake, rows: Vec<Vec<u32>>, urgency: Urgency) -> Result<Vec<Vec<f32>>, WorkerFault> {
    fake.submit(rows, urgency)?.finish()
}

fn vector(fake: &Fake, text: &str) -> Result<Vec<f32>, Box<dyn std::error::Error>> {
    let rows = encoded(fake, vec![fake.tokens(text, TextRole::Passage)?], Urgency::Bulk)?;
    rows.into_iter().next().ok_or_else(|| "a vector".into())
}

fn cosine(one: &[f32], other: &[f32]) -> f32 {
    one.iter().zip(other).map(|(first, second)| first * second).sum()
}

#[test]
fn words_are_ids_without_case_or_punctuation_and_an_alias_shares_the_id_of_its_word() -> Tested {
    let fake = Fake::with("a", Manner::aliased(&[["boat", "ferry"]]));
    let ids = fake.tokens("The Car, the CAR!", TextRole::Query)?;
    assert_eq!(ids.len(), 4);
    assert_eq!((ids.first(), ids.get(1)), (ids.get(2), ids.get(3)));
    assert_ne!(ids.first(), ids.get(1));
    assert_eq!(fake.tokens("boat", TextRole::Passage)?, fake.tokens("Ferry", TextRole::Passage)?);
    assert_eq!(fake.tokens("  ... ", TextRole::Passage)?, Vec::<u32>::new());
    Ok(())
}

#[test]
fn a_vector_is_a_unit_vector_of_the_model_width_and_texts_sharing_words_are_near() -> Tested {
    let fake = Fake::new("a");
    let near = vector(&fake, "red car stops")?;
    assert_eq!(near.len(), usize::try_from(fake.told().width)?);
    assert!((cosine(&near, &near) - 1.0).abs() < 1e-4);
    let sharing = cosine(&near, &vector(&fake, "car red")?);
    let apart = cosine(&near, &vector(&fake, "blue sea moves")?);
    assert!(sharing > 0.5 && apart.abs() < 0.4, "{sharing} {apart}");
    let nothing = vector(&fake, "")?;
    assert!(nothing.iter().all(|value| *value == 0.0));
    Ok(())
}

#[test]
fn a_model_key_names_the_model_and_the_rows_encoded_are_counted() -> Tested {
    let (one, two) = (Fake::new("a"), Fake::new("b"));
    assert_eq!(one.told().package, Fake::key("a"));
    assert_ne!(one.told().package, two.told().package);
    assert_eq!(one.encoded(), Fed { rows: 0, tokens: 0 });
    encoded(&one, vec![vec![1], vec![2], vec![3]], Urgency::Bulk)?;
    encoded(&one, vec![vec![4]], Urgency::Search)?;
    assert_eq!(one.encoded(), Fed { rows: 4, tokens: 4 });
    Ok(())
}

#[test]
fn the_seam_of_a_fake_is_as_large_and_as_roomy_as_the_test_says_and_keeps_what_it_is_told() {
    let fake = Fake::with("a", Manner { most_rows: Some(3), ..Manner::default() });
    assert_eq!((fake.standing().shape.rows, fake.standing().roomy), (3, true));
    fake.seam().reshape(CallShape { size: 5, rows: 2 });
    fake.seam().crowd();
    assert_eq!((fake.standing().shape, fake.standing().roomy), (CallShape { size: 5, rows: 2 }, false));
    fake.seam().relieve();
    assert!(fake.standing().roomy);
    let owed = WorkOwed { units: 7, worth: 1.5, head: 2.0, waited: Duration::from_secs(1), by: 3 };
    fake.owe(owed);
    assert_eq!(fake.seam().owed(), [owed]);
}

#[test]
fn an_encoder_at_hand_is_lent_without_a_recall() {
    let lent = at_hand(Arc::new(Fake::new("a")));
    assert_eq!((lent.model.told().package, lent.recalled()), (Fake::key("a"), None));
}

#[test]
fn a_fake_fails_mute_or_is_crowded_on_demand() -> Tested {
    let refusing = Fake::with("a", Manner { refused: Some("poison".to_owned()), ..Manner::default() });
    assert_eq!(
        refusing.tokens("a Poison pill", TextRole::Passage),
        Err(WorkerFault::Refused("the fake tokenizer was told to refuse `poison`".to_owned()))
    );
    assert_eq!(refusing.tokens("a pill", TextRole::Passage)?.len(), 2);

    let failing = Fake::with("a", Manner { failing_from: Some(1), ..Manner::default() });
    let failure = Err(WorkerFault::Refused("the fake encoder was told to fail, at call 1".to_owned()));
    assert_eq!(encoded(&failing, vec![vec![1]], Urgency::Bulk)?.len(), 1);
    assert_eq!(encoded(&failing, vec![vec![1]], Urgency::Bulk), failure);
    assert_eq!(failing.encoded().rows, 1);
    assert_eq!(failing.broken(), None);

    let mute = Fake::with("a", Manner { mute: true, ..Manner::default() });
    assert_eq!(encoded(&mute, vec![vec![1]], Urgency::Bulk), Ok(Vec::new()));

    let closed = Fake::with("a", Manner { closed_from: Some(0), ..Manner::default() });
    let ended = WorkerFault::Ended("the fake encoder was closed at its call 0".to_owned());
    assert_eq!(encoded(&closed, vec![vec![1]], Urgency::Bulk), Err(ended.clone()));
    assert_eq!(closed.broken(), Some(ended));

    let crowded = Fake::with("a", Manner { crowded: 0..1, ..Manner::default() });
    assert_eq!(encoded(&crowded, vec![vec![1]], Urgency::Bulk), Err(WorkerFault::Crowded));
    assert_eq!(encoded(&crowded, vec![vec![1]], Urgency::Bulk)?.len(), 1);
    Ok(())
}

#[test]
fn a_fake_waits_until_it_is_resumed_and_pauses_only_bulk_calls_when_told() -> Tested {
    let paused = Fake::with("a", Manner { pausing_at: Some(0), ..Manner::default() });
    std::thread::scope(|scope| -> Tested {
        let waiting = scope.spawn(|| encoded(&paused, vec![vec![1]], Urgency::Bulk));
        paused.resume();
        let rows = waiting.join().map_err(|payload| format!("the thread panicked: {payload:?}"))?;
        assert_eq!(rows.map(|rows| rows.len()), Ok(1));
        Ok(())
    })?;
    until(|| paused.encoded().rows == 1);
    let held = Fake::with("a", Manner { pausing_bulk_at: Some(0), ..Manner::default() });
    std::thread::scope(|scope| -> Tested {
        let waiting = scope.spawn(|| encoded(&held, vec![vec![1]], Urgency::Bulk));
        assert_eq!(encoded(&held, vec![vec![2]], Urgency::Search)?.len(), 1);
        held.resume();
        let rows = waiting.join().map_err(|payload| format!("the thread panicked: {payload:?}"))?;
        assert_eq!(rows.map(|rows| rows.len()), Ok(1));
        Ok(())
    })
}
