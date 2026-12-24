use std::sync::Arc;
use std::time::Duration;

use sift_core::time::Deadline;
use sift_encode::Encoder;
use sift_index::scan::covered;
use sift_search::answer::{Answer, LACKING, Missing, Reasons, Request};
use sift_search::search;
use sift_testkit::clock::until;
use sift_testkit::encoder::{Fake, Manner};
use sift_testkit::kit::{Kit, NO_MODEL, encoded_sync};
use sift_testkit::meaning::{encode, meant};
use sift_testkit::seeded::Seeded;

use crate::learned;

const MISSHAPEN: &str = "the model answered with vectors that are missing, of another width, not numbers or not of length one: check the \
                         model folder, then sync again";
const REFUSED: &str = "meaning was left out, as the model refused the question";
const CROWDED: &str =
    "meaning was left out, as the model is full of other calls: the words were searched; search again";
const UNMEANT: &str = "meaning was left out, as the model did not answer: the words were searched; search again, and look at `sift status` if this stays";

type Tested = Result<(), Box<dyn std::error::Error>>;

const EVERY: Duration = Duration::from_secs(60);
const LATE: &str = "the deadline passed before the answer was whole";

fn pair(fake: Fake) -> Arc<dyn Encoder> {
    Arc::new(fake)
}

fn fillers(kit: &Kit, from: usize, count: usize) {
    let mut seeded = Seeded::new(21);
    for number in from..from.saturating_add(count) {
        kit.tree.put(&format!("filler/f{number}.txt"), &format!("n{number} {}", seeded.words(8)));
    }
}

fn places(answer: &Answer) -> Vec<&str> {
    answer.hits.iter().map(|hit| hit.at.as_str()).collect()
}

fn store(notes: &[(&str, &str)]) -> Result<Kit, Box<dyn std::error::Error>> {
    let kit = Kit::new()?;
    fillers(&kit, 0, 12);
    for (path, text) in notes {
        kit.tree.put(path, text);
    }
    kit.sync()?;
    Ok(kit)
}

fn sailors() -> Manner {
    Manner::aliased(&[["boat", "ferry"], ["automobile", "car"]])
}

fn boats() -> Fake {
    Fake::with("model", sailors())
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
    let missing = search(&kit.pool, &kit.scopes(), &request, deadline, &learned::unready(NO_MODEL))?;
    let other = meant(&kit, "ferry", 100_000, Some(&pair(Fake::new("other"))))?;
    let expected = [(missing, NO_MODEL), (other, "the vectors come from another model than the one running")];
    for (answer, reason) in expected {
        assert_eq!(places(&answer), places(&words));
        assert_eq!(answer.partial, Some(format!("meaning was left out: {reason}")));
    }
    Ok(())
}

#[derive(Clone, Copy, Default)]
struct Coverage {
    rows: u32,
    encoded: u32,
}

fn coverage(kit: &Kit) -> Coverage {
    kit.collection.snapshot().parts().iter().fold(Coverage::default(), |sum, part| Coverage {
        rows: sum.rows.saturating_add(part.opened.rows.count()),
        encoded: sum.encoded.saturating_add(covered(&part.vectors)),
    })
}

fn partly_encoded(kit: &Kit) -> bool {
    let Coverage { rows, encoded } = coverage(kit);
    rows == 400 && encoded > 0 && encoded < rows
}

#[test]
fn a_search_during_a_sync_finds_by_meaning_what_is_encoded_and_says_how_much_it_covers() -> Tested {
    let kit = Kit::new()?;
    for number in 0..400 {
        kit.tree.put(&format!("docs/d{number:03}.txt"), &format!("ferry number{number}"));
    }
    let fake = Arc::new(Fake::with("model", Manner { pausing_bulk_at: Some(1), ..sailors() }));
    let held: Arc<Fake> = Arc::clone(&fake);
    let encoder: Arc<dyn Encoder> = held;
    let step = Duration::from_millis(20);
    let (percent, answer, report) = std::thread::scope(|scope| {
        let running = scope.spawn(|| encoded_sync(&kit, &encoder, step));
        until(|| partly_encoded(&kit));
        let percent = coverage(&kit).encoded * 100 / 400;
        let answer = meant(&kit, "boat", 100_000, Some(&encoder));
        fake.resume();
        (percent, answer, running.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic)))
    });
    let answer = answer?;
    assert!(answer.hits.iter().any(|hit| hit.at.starts_with("kit/docs/")), "{:?}", answer.hits);
    assert_eq!(answer.partial, Some(format!("meaning covers {percent}% of passages")));
    let report = report?;
    assert_eq!((report.passages, report.encoded), (400, 400));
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
    let refused = |reason: &str| format!("{REFUSED} ({reason})");
    let notes = [
        (Manner { ending_at: Some(0), ..Manner::default() }, UNMEANT.to_owned()),
        (
            Manner { failing_from: Some(0), ..Manner::default() },
            refused("the fake encoder was told to fail, at call 0"),
        ),
        (
            Manner { refused: Some("ferry".to_owned()), ..Manner::default() },
            refused("the fake tokenizer was told to refuse `ferry`"),
        ),
        (Manner { mute: true, ..Manner::default() }, refused(MISSHAPEN)),
        (Manner { crowded: 0..9, ..Manner::default() }, CROWDED.to_owned()),
    ];
    for (manner, told) in notes {
        let answer = meant(&kit, "ferry", 100_000, Some(&pair(Fake::with("model", manner))))?;
        assert_eq!(places(&answer), places(&words));
        assert_eq!(answer.partial, Some(told));
    }
    Ok(())
}

#[test]
fn the_reason_of_a_model_that_refuses_is_cut_when_it_is_long_and_kept_back_when_that_is_asked() -> Tested {
    let kit = store(&NOTES)?;
    encode(&kit, &pair(boats()), EVERY)?;
    let word = "ferry".repeat(100);
    let long = pair(Fake::with("model", Manner { refused: Some(word.clone()), ..Manner::default() }));
    let told = meant(&kit, &word, 100_000, Some(&long))?.partial.ok_or("a note")?;
    assert!(told.starts_with(REFUSED) && told.len() < REFUSED.len() + 220, "{told}");
    let request = Request { reasons: Reasons::Withheld, ..Request::one(&word, 100_000) };
    let deadline = Deadline::within(kit.clock.as_ref(), Duration::from_secs(30));
    let answer = search(&kit.pool, &kit.scopes(), &request, deadline, &learned::ready(&long))?;
    assert_eq!(answer.partial.as_deref(), Some(REFUSED));
    Ok(())
}

#[test]
fn a_passed_deadline_gives_the_late_note_with_meaning_too() -> Tested {
    let kit = store(&NOTES)?;
    let encoder = pair(boats());
    encode(&kit, &encoder, EVERY)?;
    let passed = Deadline::within(kit.clock.as_ref(), Duration::ZERO);
    let request = Request::one("ferry", 4000);
    let answer = search(&kit.pool, &kit.scopes(), &request, passed, &learned::ready(&encoder))?;
    assert_eq!(places(&answer), Vec::<&str>::new());
    assert!(answer.partial.as_deref().is_some_and(|note| note.contains(LATE)), "{:?}", answer.partial);
    Ok(())
}

#[test]
fn a_damaged_vector_file_leaves_meaning_out_and_the_answer_says_it_is_in_part() -> Tested {
    let kit = store(&NOTES)?;
    let encoder = pair(boats());
    encode(&kit, &encoder, EVERY)?;
    let words = kit.search("ferry", 100_000)?;
    let names = kit.collection.snapshot().manifest().names();
    let vectors = names.iter().find(|name| name.contains(".vec-")).ok_or("a vector file")?;
    kit.files.faults.damage(&std::path::Path::new("store").join(vectors), 16);
    let answer = meant(&kit, "ferry", 100_000, Some(&encoder))?;
    assert!(places(&words).iter().all(|place| places(&answer).contains(place)), "{:?}", places(&answer));
    assert_eq!(answer.partial, Some(format!("kit {LACKING}; meaning covers 80% of passages")));
    Ok(())
}

#[test]
fn a_query_whose_words_are_all_absent_returns_only_what_meaning_finds() -> Tested {
    let kit = store(&[("ferry.txt", "ferry note")])?;
    let encoder = pair(Fake::with("model", Manner::aliased(&[["openvp", "ferry"]])));
    encode(&kit, &encoder, EVERY)?;
    kit.tree.put("vpn.txt", "opener vpn client");
    kit.sync()?;
    let answer = meant(&kit, "openVp", 100_000, Some(&encoder))?;
    let found = places(&answer);
    assert!(found.contains(&"kit/ferry.txt:1-1"), "{found:?}");
    assert!(!found.contains(&"kit/vpn.txt:1-1"), "{found:?}");
    assert_eq!(answer.absent, [Missing { word: "openvp".to_owned(), nearest: Some("opener".to_owned()) }]);
    Ok(())
}

#[test]
fn a_query_the_model_does_not_encode_in_time_is_still_answered_by_its_words() -> Tested {
    let kit = store(&NOTES)?;
    encode(&kit, &pair(boats()), EVERY)?;
    let slow = pair(Fake::with("model", Manner { pausing_at: Some(0), ..sailors() }));
    let deadline = Deadline::within(kit.clock.as_ref(), Duration::from_millis(400));
    let answer = search(&kit.pool, &kit.scopes(), &Request::one("ferry", 4_000), deadline, &learned::ready(&slow))?;
    assert_eq!(places(&answer).first().copied(), Some("kit/p1.txt:1-1"), "{answer:?}");
    let told = "meaning was left out, as the time ran out before the model answered";
    assert_eq!(answer.partial.as_deref(), Some(told));
    Ok(())
}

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
    let request = Request {
        queries: vec!["boat zebra".to_owned()],
        size: 100_000,
        filter: Some("year = 2024".to_owned()),
        ..Request::one("", 0)
    };
    let answer = search(&kit.pool, &kit.scopes(), &request, deadline, &learned::ready(&encoder))?;
    assert!(places(&answer).first().is_some_and(|at| at.starts_with("kit/near")), "{:?}", places(&answer));
    Ok(())
}
