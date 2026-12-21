use std::time::Duration;

use sift_encode::{Encoder, Running, Urgency, WorkerFault};
use sift_testkit::clock::until;
use sift_testkit::encoder::{Fake, Fed, Manner};

type Tested = Result<(), Box<dyn std::error::Error>>;

fn vector(fake: &Fake, text: &str) -> Result<Vec<f32>, Box<dyn std::error::Error>> {
    let rows = fake.encode(vec![fake.tokens(text, false)?], Urgency::Bulk)?;
    rows.into_iter().next().ok_or_else(|| "a vector".into())
}

fn cosine(one: &[f32], other: &[f32]) -> f32 {
    one.iter().zip(other).map(|(first, second)| first * second).sum()
}

#[test]
fn words_are_ids_without_case_or_punctuation_and_an_alias_shares_the_id_of_its_word() -> Tested {
    let fake = Fake::with("a", Manner::aliased(&[["boat", "ferry"]]));
    let ids = fake.tokens("The Car, the CAR!", true)?;
    assert_eq!(ids.len(), 4);
    assert_eq!((ids.first(), ids.get(1)), (ids.get(2), ids.get(3)));
    assert_ne!(ids.first(), ids.get(1));
    assert_eq!(fake.tokens("boat", false)?, fake.tokens("Ferry", false)?);
    assert_eq!(fake.tokens("  ... ", false)?, Vec::<u32>::new());
    Ok(())
}

#[test]
fn a_vector_is_a_unit_vector_of_the_model_width_and_texts_sharing_words_are_near() -> Tested {
    let fake = Fake::new("a");
    let near = vector(&fake, "red car stops")?;
    assert_eq!(near.len(), usize::try_from(fake.model().width)?);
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
    assert_eq!(one.model().weights, Fake::key("a"));
    assert_ne!(one.model().weights, two.model().weights);
    assert_eq!(one.encoded(), Fed { rows: 0, tokens: 0 });
    one.encode(vec![vec![1], vec![2], vec![3]], Urgency::Bulk)?;
    one.encode(vec![vec![4]], Urgency::Within(Duration::from_secs(20)))?;
    assert_eq!(one.encoded(), Fed { rows: 4, tokens: 4 });
    Ok(())
}

#[test]
fn a_fake_fails_mute_or_waits_on_demand() -> Tested {
    let refusing = Fake::with("a", Manner { refused: Some("poison".to_owned()), ..Manner::default() });
    assert_eq!(
        refusing.tokens("a Poison pill", false),
        Err(WorkerFault::Refused("the fake tokenizer was told to refuse `poison`".to_owned()))
    );
    assert_eq!(refusing.tokens("a pill", false)?.len(), 2);

    let failing = Fake::with("a", Manner { failing_from: Some(1), ..Manner::default() });
    let failure = Err(WorkerFault::Refused("the fake encoder was told to fail, at call 1".to_owned()));
    assert_eq!(failing.encode(vec![vec![1]], Urgency::Bulk)?.len(), 1);
    assert_eq!(failing.encode(vec![vec![1]], Urgency::Bulk), failure);
    assert_eq!(
        failing.encode(vec![vec![1]], Urgency::Bulk),
        Err(WorkerFault::Refused("the fake encoder was told to fail, at call 2".to_owned()))
    );
    assert_eq!(failing.encoded().rows, 1);

    assert_eq!(
        Fake::with("a", Manner { mute: true, ..Manner::default() }).encode(vec![vec![1]], Urgency::Bulk),
        Ok(Vec::new())
    );

    let paused = Fake::with("a", Manner { pausing_at: Some(0), ..Manner::default() });
    std::thread::scope(|scope| -> Tested {
        let waiting = scope.spawn(|| paused.encode(vec![vec![1]], Urgency::Bulk));
        paused.resume();
        assert_eq!(
            waiting.join().map_err(|payload| format!("the thread panicked: {payload:?}"))?.map(|rows| rows.len()),
            Ok(1)
        );
        Ok(())
    })?;
    until(|| paused.encoded().rows == 1);
    let held = Fake::with("a", Manner { pausing_bulk_at: Some(0), ..Manner::default() });
    std::thread::scope(|scope| -> Tested {
        let waiting = scope.spawn(|| held.encode(vec![vec![1]], Urgency::Bulk));
        assert_eq!(held.encode(vec![vec![2]], Urgency::Within(Duration::from_secs(1)))?.len(), 1);
        held.resume();
        assert_eq!(
            waiting.join().map_err(|payload| format!("the thread panicked: {payload:?}"))?.map(|rows| rows.len()),
            Ok(1)
        );
        Ok(())
    })?;
    Ok(())
}
