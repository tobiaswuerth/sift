use std::sync::Arc;
use std::time::Duration;

use sift_core::time::Deadline;
use sift_encode::Encoder;
use sift_search::answer::{Answer, Encoding, Request};
use sift_search::search;
use sift_testkit::encoder::Fake;
use sift_testkit::kit::{Kit, NO_MODEL};
use sift_testkit::meaning::{encode, meant};
use sift_testkit::seeded::Seeded;

type Tested = Result<(), Box<dyn std::error::Error>>;

const EVERY: Duration = Duration::from_secs(60);
const LATE: &str = "the deadline passed before the answer was whole";

fn pair(fake: Fake) -> Arc<dyn Encoder> {
    Arc::new(fake)
}

fn fillers(kit: &Kit, from: usize, count: usize) {
    let mut seeded = Seeded::new(21);
    for number in from..from + count {
        kit.tree.put(&format!("filler/f{number}.txt"), &format!("n{number} {}", seeded.words(8)));
    }
}

fn places(answer: &Answer) -> Vec<&str> {
    answer.hits.iter().map(|hit| hit.at.as_str()).collect()
}

/// A store of fillers and a few chosen notes, with its words indexed.
fn store(notes: &[(&str, &str)]) -> Result<Kit, Box<dyn std::error::Error>> {
    let kit = Kit::new()?;
    fillers(&kit, 0, 12);
    for (path, text) in notes {
        kit.tree.put(path, text);
    }
    kit.sync()?;
    Ok(kit)
}

fn boats() -> Fake {
    Fake::new("model").aliased("boat", "ferry").aliased("automobile", "car")
}

const NOTES: [(&str, &str); 3] = [
    ("p1.txt", "ferry ferry ferry"),
    ("p2.txt", "boat"),
    ("p3.txt", "ferry plus nine other unrelated filler words padding out this line"),
];

#[test]
fn a_passage_near_the_query_by_meaning_alone_is_found_first() -> Tested {
    let kit = store(&[("garage.md", "the car stands in the garage")])?;
    let encoder = pair(boats());
    assert_eq!(kit.found("automobile")?, Vec::<String>::new());
    encode(&kit, &encoder, EVERY)?;
    let answer = meant(&kit, "automobile", 100_000, Some(&encoder))?;
    assert_eq!(places(&answer).first().copied(), Some("kit/garage.md:1-1"));
    assert_eq!(answer.partial, None);
    Ok(())
}

#[test]
fn hits_of_both_legs_outrank_hits_of_one_and_the_fused_order_follows_the_summed_scores() -> Tested {
    let kit = store(&NOTES)?;
    assert_eq!(kit.found("ferry")?, ["kit/p1.txt:1-1", "kit/p3.txt:1-1"], "the words leg ranks the longer note lower");
    let encoder = pair(boats());
    encode(&kit, &encoder, EVERY)?;
    let answer = meant(&kit, "ferry", 100_000, Some(&encoder))?;
    assert_eq!(places(&answer).get(..3), Some(&["kit/p1.txt:1-1", "kit/p2.txt:1-1", "kit/p3.txt:1-1"][..]));
    assert_eq!(answer.partial, None);
    Ok(())
}

#[test]
fn a_deleted_document_is_not_returned_by_meaning() -> Tested {
    let kit = store(&NOTES)?;
    let encoder = pair(boats());
    encode(&kit, &encoder, EVERY)?;
    let before = meant(&kit, "boat", 100_000, Some(&encoder))?;
    assert!(places(&before).contains(&"kit/p2.txt:1-1"));
    kit.tree.remove("p2.txt");
    kit.sync()?;
    let after = meant(&kit, "boat", 100_000, Some(&encoder))?;
    assert!(!places(&after).iter().any(|at| at.starts_with("kit/p2.txt")), "{:?}", places(&after));
    assert_eq!(places(&after).first().copied(), Some("kit/p1.txt:1-1"));
    Ok(())
}

#[test]
fn without_vectors_the_answer_is_the_words_answer_saying_meaning_covers_nothing() -> Tested {
    let kit = store(&NOTES)?;
    let encoder = pair(boats());
    let asked = meant(&kit, "ferry", 100_000, Some(&encoder))?;
    let covering = Some("meaning covers 0% of passages".to_owned());
    assert_eq!((places(&asked), asked.partial.clone()), (places(&kit.search("ferry", 100_000)?), covering));
    Ok(())
}

#[test]
fn vectors_of_a_model_that_is_not_running_leave_meaning_out() -> Tested {
    let kit = store(&NOTES)?;
    encode(&kit, &pair(boats()), EVERY)?;
    let words = kit.search("ferry", 100_000)?;
    assert_eq!(words.partial, None, "with no model set, meaning is off and nothing is missing");
    let deadline = Deadline::within(kit.clock.as_ref(), Duration::from_secs(30));
    let request = Request::one("ferry", 100_000);
    let missing = search(&kit.pool, &kit.scopes(), &request, deadline, Encoding::Unready(NO_MODEL))?;
    let other = meant(&kit, "ferry", 100_000, Some(&pair(Fake::new("other"))))?;
    let expected = [(missing, NO_MODEL), (other, "the vectors come from another model than the one running")];
    for (answer, reason) in expected {
        assert_eq!(places(&answer), places(&words));
        assert_eq!(answer.partial, Some(format!("meaning was left out: {reason}")));
    }
    Ok(())
}

#[test]
fn a_store_only_partly_encoded_says_what_meaning_covers() -> Tested {
    let kit = store(&NOTES)?;
    let encoder = pair(boats());
    let held = encode(&kit, &encoder, EVERY)?.encoded;
    fillers(&kit, 12, 4);
    let added = kit.sync()?.passages;
    assert!(added > 0);
    let answer = meant(&kit, "ferry", 100_000, Some(&encoder))?;
    let percent = held * 100 / (held + added);
    assert_eq!(answer.partial, Some(format!("meaning covers {percent}% of passages")));
    assert_eq!(places(&answer).first().copied(), Some("kit/p1.txt:1-1"));
    Ok(())
}

#[test]
fn an_encoder_that_fails_at_query_time_gives_the_words_answer_with_the_reason() -> Tested {
    let kit = store(&NOTES)?;
    encode(&kit, &pair(boats()), EVERY)?;
    let words = kit.search("ferry", 100_000)?;
    let notes = [
        (Fake::new("model").failing_from(0), "told to fail"),
        (Fake::new("model").refusing("ferry"), "told to refuse"),
        (Fake::new("model").mute(), "vectors that are missing"),
    ];
    for (fake, reason) in notes {
        let answer = meant(&kit, "ferry", 100_000, Some(&pair(fake)))?;
        assert_eq!(places(&answer), places(&words));
        let note = answer.partial.unwrap_or_default();
        assert!(note.starts_with("meaning was left out: ") && note.contains(reason), "{note}");
    }
    Ok(())
}

#[test]
fn a_passed_deadline_gives_the_late_note_with_meaning_too() -> Tested {
    let kit = store(&NOTES)?;
    let encoder = pair(boats());
    encode(&kit, &encoder, EVERY)?;
    let passed = Deadline::within(kit.clock.as_ref(), Duration::ZERO);
    let request = Request::one("ferry", 4000);
    let answer = search(&kit.pool, &kit.scopes(), &request, passed, Encoding::Ready(&encoder))?;
    assert_eq!(places(&answer), Vec::<&str>::new());
    assert!(answer.partial.as_deref().is_some_and(|note| note.contains(LATE)), "{:?}", answer.partial);
    Ok(())
}

#[test]
fn a_damaged_vector_file_leaves_meaning_out_and_is_named() -> Tested {
    let kit = store(&NOTES)?;
    let encoder = pair(boats());
    encode(&kit, &encoder, EVERY)?;
    let words = kit.search("ferry", 100_000)?;
    let names = kit.collection.snapshot().manifest().names();
    let vectors = names.iter().find(|name| name.contains(".vec-")).ok_or("a vector file")?;
    kit.files.damage(&std::path::Path::new("store").join(vectors), 12);
    let answer = meant(&kit, "ferry", 100_000, Some(&encoder))?;
    // Only the damaged part's meaning is left out; the words still find what they found.
    assert!(places(&words).iter().all(|place| places(&answer).contains(place)), "{:?}", places(&answer));
    assert!(answer.partial.as_deref().is_some_and(|note| note.contains(".vec-")), "{:?}", answer.partial);
    Ok(())
}

#[test]
fn a_query_the_model_does_not_encode_in_time_is_still_answered_by_its_words() -> Tested {
    let kit = store(&NOTES)?;
    encode(&kit, &pair(boats()), EVERY)?;
    let slow = pair(boats().pausing_at(0));
    let deadline = Deadline::within(kit.clock.as_ref(), Duration::from_millis(400));
    let answer = search(&kit.pool, &kit.scopes(), &Request::one("ferry", 4_000), deadline, Encoding::Ready(&slow))?;
    assert_eq!(places(&answer).first().copied(), Some("kit/p1.txt:1-1"), "{answer:?}");
    let note = answer.partial.unwrap_or_default();
    assert!(note.contains("meaning was left out: the fake encoder did not answer within"), "{note}");
    Ok(())
}

// Words: both notes match, the fillers count as zeros, so the longer note's lead over the other is a fixed few spreads.
// Meaning: the match is far above the pack. Counted twice, its lead over the longer note outweighs the words' lead
// (measured: the order flips at a meaning weight near 1.3); counted once it does not.
#[test]
fn where_the_legs_disagree_the_passage_nearer_by_meaning_comes_before_the_one_nearer_by_words() -> Tested {
    let kit = store(&[("by_words.txt", "boat quay plus two more words here"), ("by_meaning.txt", "ferry quay")])?;
    let encoder = pair(boats());
    encode(&kit, &encoder, EVERY)?;
    assert_eq!(kit.found("boat quay")?, ["kit/by_words.txt:1-1", "kit/by_meaning.txt:1-1"]);
    let answer = meant(&kit, "boat quay", 100_000, Some(&encoder))?;
    assert_eq!(places(&answer).get(..2), Some(&["kit/by_meaning.txt:1-1", "kit/by_words.txt:1-1"][..]));
    Ok(())
}

// Words: +1 for the long note, -1 for the short one and for every passage the words leg lacks. The long note is near
// the query by meaning only as far as fillers are, so only its words lift it above them.
#[test]
fn a_passage_found_by_words_alone_still_outranks_passages_unrelated_by_meaning() -> Tested {
    let long = "boat quay plus nine other unrelated filler words padding out this line";
    let kit = store(&[("by_words.txt", long), ("weak.txt", "quay")])?;
    let encoder = pair(boats());
    encode(&kit, &encoder, EVERY)?;
    let answer = meant(&kit, "boat quay", 100_000, Some(&encoder))?;
    assert_eq!(places(&answer).get(..2), Some(&["kit/by_words.txt:1-1", "kit/weak.txt:1-1"][..]));
    Ok(())
}

// Words: one candidate among about fifteen open passages, so its scaled score is near sqrt(14) = 3.7 while the rest
// sit near -0.27. Meaning: the three notes lead the lone one by about one spread, which counts 2. Without the zeros
// the lone word would scale to 0 and the notes would win.
#[test]
fn a_passage_that_alone_holds_a_queried_word_comes_first_though_others_are_nearer_by_meaning() -> Tested {
    let kit = store(&[
        ("lone.txt", "zebra plus four more words"),
        ("near1.txt", "ferry plus two"),
        ("near2.txt", "ferry plus three"),
        ("near3.txt", "ferry plus four"),
    ])?;
    let encoder = pair(boats());
    encode(&kit, &encoder, EVERY)?;
    assert_eq!(kit.found("boat zebra")?, ["kit/lone.txt:1-1"]);
    let answer = meant(&kit, "boat zebra", 100_000, Some(&encoder))?;
    assert_eq!(places(&answer).first().copied(), Some("kit/lone.txt:1-1"));
    Ok(())
}

fn dated(body: &str) -> String {
    format!("---\nyear: 2024\n---\n{body}\n")
}

// The filter leaves four of forty-four passages open: the lone word scales to about sqrt(3) = 1.7, less than the
// meaning's lead of the notes. Counting all live passages as open (44) would scale it to about 6.6 and put it first.
#[test]
fn a_filter_that_leaves_few_passages_open_makes_a_lone_word_count_for_less() -> Tested {
    let kit = Kit::new()?;
    fillers(&kit, 0, 40);
    for (path, body) in [
        ("lone.md", "zebra plus four more words"),
        ("near1.md", "ferry plus two"),
        ("near2.md", "ferry plus three"),
        ("near3.md", "ferry plus four"),
    ] {
        kit.tree.put(path, &dated(body));
    }
    kit.sync()?;
    let encoder = pair(boats());
    encode(&kit, &encoder, EVERY)?;
    let deadline = Deadline::within(kit.clock.as_ref(), Duration::from_secs(30));
    let request =
        Request { queries: vec!["boat zebra".to_owned()], size: 100_000, filter: Some("year = 2024".to_owned()) };
    let answer = search(&kit.pool, &kit.scopes(), &request, deadline, Encoding::Ready(&encoder))?;
    assert!(places(&answer).first().is_some_and(|at| at.starts_with("kit/near")), "{:?}", places(&answer));
    Ok(())
}
