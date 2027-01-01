use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use sift_core::help::Alone;
use sift_encode::{CallShape, Encoder, Ranker, Urgency};
use sift_encode::{LinkLost, WorkerFault};
use sift_index::collection::Collection;
use sift_search::answer::{Answer, LACKING, Learned, Offer, Reasons, Request, Scope};
use sift_search::search;
use sift_store::files::Files;
use sift_store::manifest::text_name;
use sift_testkit::encoder::{Fake, Manner};
use sift_testkit::kit::{Kit, NAME};
use sift_testkit::meaning::{encode, ranked};
use sift_testkit::memory::Memory;
use sift_testkit::ranker::{FakeRanker, Taste};
use sift_testkit::seeded::Seeded;

type Tested = Result<(), Box<dyn std::error::Error>>;

const UNRANKED: &str = "the hits were not ranked by the model, as it did not answer: search again, and look at `sift status` if this stays";

fn pair(fake: FakeRanker) -> (Arc<FakeRanker>, Arc<dyn Ranker>) {
    let fake = Arc::new(fake);
    let ranker: Arc<dyn Ranker> = Arc::<FakeRanker>::clone(&fake);
    (fake, ranker)
}

fn places(answer: &Answer) -> Vec<String> {
    answer.hits.iter().map(|hit| hit.at.replace("kit/", "").replace(".txt:1-1", "")).collect()
}

fn store(notes: &[(String, String)]) -> Result<Kit, Box<dyn std::error::Error>> {
    stocked(Kit::new()?, notes)
}

fn stocked(kit: Kit, notes: &[(String, String)]) -> Result<Kit, Box<dyn std::error::Error>> {
    let mut seeded = Seeded::new(21);
    for number in 0..12 {
        kit.tree.put(&format!("filler/f{number}.txt"), &format!("n{number} {}", seeded.words(8)));
    }
    for (path, text) in notes {
        kit.tree.put(path, text);
    }
    kit.sync()?;
    Ok(kit)
}

fn trio() -> Vec<(String, String)> {
    [
        ("a.txt", "ferry ferry ferry ferry alpha"),
        ("b.txt", "ferry ferry beta"),
        ("c.txt", "ferry gamma delta epsilon zeta"),
    ]
    .map(|(path, text)| (path.to_owned(), text.to_owned()))
    .to_vec()
}

fn crowd() -> Vec<(String, String)> {
    (0..25)
        .map(|number| {
            (format!("d{number:02}.txt"), format!("{} w{number:02}", "ferry ".repeat(26_usize.saturating_sub(number))))
        })
        .collect()
}

fn fused(kit: &Kit) -> Result<Vec<String>, Box<dyn std::error::Error>> {
    Ok(places(&kit.search("ferry", 100_000)?))
}

fn with(kit: &Kit, fake: FakeRanker) -> Result<(Arc<FakeRanker>, Answer), Box<dyn std::error::Error>> {
    let (fake, ranker) = pair(fake);
    let answer = ranked(kit, "ferry", 100_000, &ranker)?;
    Ok((fake, answer))
}

#[test]
fn the_ranker_and_the_fusion_both_count_and_neither_decides_alone() -> Tested {
    let kit = store(&trio())?;
    assert_eq!(fused(&kit)?, ["a", "b", "c"]);
    let (fake, liking_c) =
        with(&kit, FakeRanker::with("rank", Taste { liked: Some("gamma".to_owned()), ..Taste::default() }))?;
    assert_eq!((places(&liking_c), liking_c.partial), (["a", "c", "b"].map(String::from).to_vec(), None));
    let queries: Vec<String> = fake.asked().into_iter().map(|asked| asked.query).collect();
    assert_eq!((queries, fake.ranked()), (vec!["ferry".to_owned(); 3], 3));
    let (_, liking_b) =
        with(&kit, FakeRanker::with("rank", Taste { liked: Some("beta".to_owned()), ..Taste::default() }))?;
    assert_eq!(places(&liking_b), ["b", "a", "c"]);
    let (_, liking_a) =
        with(&kit, FakeRanker::with("rank", Taste { liked: Some("alpha".to_owned()), ..Taste::default() }))?;
    assert_eq!(places(&liking_a), ["a", "b", "c"]);
    Ok(())
}

#[test]
fn only_the_best_twenty_passages_are_read_by_the_model_and_the_rest_follow_in_fused_order() -> Tested {
    let kit = store(&crowd())?;
    let before = fused(&kit)?;
    assert_eq!(before.len(), 25);
    let (fake, answer) =
        with(&kit, FakeRanker::with("rank", Taste { liked: Some("w24".to_owned()), ..Taste::default() }))?;
    assert_eq!(fake.asked().len(), 20);
    assert_eq!(fake.ranked(), 20);
    assert_eq!(places(&answer).get(20..), before.get(20..));
    assert_eq!(places(&answer).iter().position(|place| place == "d24"), before.iter().position(|place| place == "d24"));
    assert_eq!(answer.partial, None);
    Ok(())
}

#[test]
fn a_ranker_that_fails_leaves_the_fused_order_and_says_so() -> Tested {
    let kit = store(&trio())?;
    let (fake, answer) = with(
        &kit,
        FakeRanker::with(
            "rank",
            Taste {
                refused: Some("the ranking model\nwas told to fail".to_owned()),
                liked: Some("gamma".to_owned()),
                ..Taste::default()
            },
        ),
    )?;
    assert_eq!(places(&answer), ["a", "b", "c"]);
    let refused = "the hits were not ranked by the model, as it refused them (the ranking model was told to fail)";
    assert_eq!(answer.partial.as_deref(), Some(refused));
    assert_eq!((fake.asked().len(), fake.ranked()), (3, 0));
    Ok(())
}

#[test]
fn a_ranker_that_is_gone_or_has_no_room_is_told_apart() -> Tested {
    let kit = store(&trio())?;
    let crowded = "the hits were not ranked by the model, as it is full of other calls: search again";
    let gone = WorkerFault::Ended("the worker is gone".to_owned());
    let put_off = WorkerFault::NotNow("too little memory\nis free".to_owned());
    let not_now = "ranking was left out: too little memory is free";
    let lost = WorkerFault::Lost(LinkLost { agent: "far.example:7".to_owned(), link: 1 });
    for (fault, told) in [(gone, UNRANKED), (lost, UNRANKED), (WorkerFault::Crowded, crowded), (put_off, not_now)] {
        let (_, answer) = with(&kit, FakeRanker::new("rank").faulty(fault))?;
        assert_eq!(
            (places(&answer), answer.partial.as_deref()),
            (["a", "b", "c"].map(str::to_owned).to_vec(), Some(told))
        );
    }
    Ok(())
}

#[test]
fn what_meaning_and_ranking_were_both_left_out_for_is_said_once_and_two_reasons_are_both_said() -> Tested {
    let kit = store(&trio())?;
    let request = Request::one("ferry", 100_000);
    let left_out = |meaning: &str, ranking: &str| {
        let unready = Learned {
            meaning: Offer::Unready(meaning.to_owned()),
            ranking: Offer::Unready(ranking.to_owned()),
            ..Learned::default()
        };
        search(&kit.pool, &kit.scopes(), &request, &unready).map(|answer| answer.partial)
    };
    let once = "meaning and ranking were left out: the agent does not answer";
    assert_eq!(left_out("the agent does not answer", "the agent does not answer")?.as_deref(), Some(once));
    let both = "meaning was left out: no memory; ranking was left out: no files";
    assert_eq!(left_out("no memory", "no files")?.as_deref(), Some(both));
    Ok(())
}

#[test]
fn a_ranker_that_is_put_off_is_told_to_a_token_without_the_reason() -> Tested {
    let kit = store(&trio())?;
    let (_, ranker) = pair(FakeRanker::new("rank").faulty(WorkerFault::NotNow("GPU 0 is full".to_owned())));
    let learned = Learned { meaning: Offer::Off, ranking: Offer::Ready(ranker), ..Learned::default() };
    let request = Request { reasons: Reasons::Withheld, ..Request::one("ferry", 100_000) };
    let told = search(&kit.pool, &kit.scopes(), &request, &learned)?.partial;
    let veiled = "the hits were not ranked by the model, as it cannot run just now: search again later";
    assert_eq!(told.as_deref(), Some(veiled));
    Ok(())
}

#[test]
fn a_pairing_job_that_breaks_is_told_and_the_fused_order_stays() -> Tested {
    let kit = store(&trio())?;
    let (_, answer) = with(
        &kit,
        FakeRanker::with(
            "rank",
            Taste { unwound: Some("beta".to_owned()), liked: Some("gamma".to_owned()), ..Taste::default() },
        ),
    )?;
    assert_eq!(places(&answer), ["a", "b", "c"]);
    assert_eq!(answer.partial.as_deref(), Some("ranking was left out: the pairing broke off"));
    Ok(())
}

#[test]
fn a_ranking_that_is_off_unready_or_has_nothing_to_read_changes_nothing_but_the_note() -> Tested {
    let kit = store(&trio())?;
    let request = Request::one("ferry", 100_000);
    let off = search(&kit.pool, &kit.scopes(), &request, &Learned::default())?;
    assert_eq!((places(&off), off.partial), (["a", "b", "c"].map(String::from).to_vec(), None));
    let unready = Learned {
        meaning: Offer::Off,
        ranking: Offer::Unready("the model folder is missing".to_owned()),
        ..Learned::default()
    };
    let left = search(&kit.pool, &kit.scopes(), &request, &unready)?;
    assert_eq!(places(&left), ["a", "b", "c"]);
    assert_eq!(left.partial.as_deref(), Some("ranking was left out: the model folder is missing"));
    let (fake, ranker) = pair(FakeRanker::new("rank"));
    let nothing = ranked(&kit, "absent", 100_000, &ranker)?;
    assert_eq!((nothing.hits.len(), nothing.partial, fake.asked().len()), (0, None, 0));
    let single = ranked(&kit, "alpha", 100_000, &ranker)?;
    assert_eq!((places(&single), single.partial, fake.asked().len()), (vec!["a".to_owned()], None, 1));
    Ok(())
}

#[test]
fn what_meaning_alone_finds_is_ranked_as_well() -> Tested {
    let kit = store(&trio())?;
    let encoder: Arc<dyn Encoder> = Arc::new(Fake::with("model", Manner::aliased(&[["boat", "ferry"]])));
    encode(&kit, &encoder, Duration::from_secs(60))?;
    let (fake, ranker) = pair(FakeRanker::with("rank", Taste { liked: Some("gamma".to_owned()), ..Taste::default() }));
    let learned = Learned { meaning: Offer::Ready(encoder), ranking: Offer::Ready(ranker), ..Learned::default() };
    let answer = search(&kit.pool, &kit.scopes(), &Request::one("boat", 100_000), &learned)?;
    assert_eq!((places(&answer).first().map(String::as_str), answer.partial), (Some("c"), None));
    assert_eq!(fake.asked().first().map(|asked| asked.query.clone()).as_deref(), Some("boat"));
    Ok(())
}

#[test]
fn a_ranker_with_no_candidates_answers_nothing_without_asking() -> Tested {
    let kit = stocked(
        Kit::new()?,
        &[(
            "note.md".to_owned(),
            "---
type: note
---
ferry ferry"
                .to_owned(),
        )],
    )?;
    let (fake, ranker) = pair(FakeRanker::new("rank"));
    let learned = Learned { meaning: Offer::Off, ranking: Offer::Ready(ranker), ..Learned::default() };
    let request = Request { filter: Some("type = nothing".to_owned()), ..Request::one("ferry", 100_000) };
    let answer = search(&kit.pool, &kit.scopes(), &request, &learned)?;
    assert_eq!((answer.hits.len(), answer.partial, fake.asked().len()), (0, None, 0));
    Ok(())
}

#[test]
fn a_passage_the_store_cannot_read_costs_its_segment_and_the_rest_is_ranked() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("a.txt", "ferry ferry ferry ferry alpha");
    kit.sync()?;
    let lost = kit.collection.snapshot().manifest().segments.first().map(|segment| segment.id).ok_or("a segment")?;
    let kit = stocked(kit, &trio())?;
    let path = Path::new("store").join(text_name(lost));
    kit.files.remove(&path)?;
    let (fake, ranker) = pair(FakeRanker::new("rank"));
    let answer = ranked(&kit, "ferry", 100_000, &ranker)?;
    let told = format!("kit {LACKING}");
    assert_eq!((places(&answer), answer.partial), (["b", "c"].map(String::from).to_vec(), Some(told)));
    let mut asked: Vec<String> = fake.asked().into_iter().map(|asked| asked.passage).collect();
    asked.sort_unstable();
    assert_eq!(asked, ["ferry ferry beta", "ferry gamma delta epsilon zeta"]);
    Ok(())
}

#[test]
fn a_text_damaged_at_any_byte_costs_its_segment_and_never_only_the_ranking() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("a.txt", "ferry ferry ferry ferry alpha");
    kit.sync()?;
    let lost = kit.collection.snapshot().manifest().segments.first().map(|segment| segment.id).ok_or("a segment")?;
    for (path, text) in trio() {
        kit.tree.put(&path, &text);
    }
    kit.sync()?;
    let path = Path::new("store").join(text_name(lost));
    let told = Some(format!("kit {LACKING}"));
    let ferry = vec!["ferry".to_owned()];
    let request = Request { queries: ferry, size: 100_000, compact: true, ..Request::one("", 0) };
    let mut healed = 0_usize;
    for place in 0..usize::try_from(kit.files.length(&path)?)? {
        let files = Arc::new(kit.files.faults.restarted());
        let store = Collection::open(
            Arc::<Memory>::clone(&files),
            Arc::clone(&kit.clock),
            &PathBuf::from("store"),
            Arc::new(Alone),
        )?;
        let scopes = [Scope { name: NAME.to_owned(), collection: Arc::new(store) }];
        files.faults.damage(&path, place);
        let (_, ranker) = pair(FakeRanker::new("rank"));
        let learned = Learned { meaning: Offer::Off, ranking: Offer::Ready(ranker), ..Learned::default() };
        let answer = search(&kit.pool, &scopes, &request, &learned)?;
        let found = places(&answer);
        let whole = answer.partial.is_none() && found == ["a", "b", "c"];
        let without = answer.partial == told && found == ["b", "c"];
        assert!(whole || without, "byte {place}: {found:?}, {:?}", answer.partial);
        healed += usize::from(without);
    }
    assert!(healed > 0, "no byte of the text was met by the search");
    Ok(())
}

#[test]
fn two_passages_of_equal_fused_score_are_ordered_by_the_ranker() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("a.txt", "ferry alpha");
    kit.sync()?;
    kit.tree.put("b.txt", "ferry omega");
    kit.sync()?;
    assert_eq!(fused(&kit)?, ["a", "b"]);
    let (fake, answer) =
        with(&kit, FakeRanker::with("rank", Taste { liked: Some("omega".to_owned()), ..Taste::default() }))?;
    assert_eq!((places(&answer), answer.partial), (["b", "a"].map(String::from).to_vec(), None));
    assert_eq!(fake.ranked(), 2);
    Ok(())
}

#[test]
fn two_passages_that_the_fusion_and_the_ranker_order_apart_stand_in_the_fused_order_whatever_their_scores() -> Tested {
    let seconds = ["ferry omega", "ferry omega beside the pier", "ferry omega beside the pier at dusk in rain"];
    for second in seconds {
        let kit = Kit::new()?;
        kit.tree.put("a.txt", "ferry ferry alpha");
        kit.sync()?;
        kit.tree.put("b.txt", second);
        kit.sync()?;
        assert_eq!(fused(&kit)?, ["a", "b"], "{second}");
        let (fake, answer) =
            with(&kit, FakeRanker::with("rank", Taste { liked: Some("omega".to_owned()), ..Taste::default() }))?;
        assert_eq!((places(&answer), answer.partial), (["a", "b"].map(String::from).to_vec(), None), "{second}");
        assert_eq!(fake.ranked(), 2);
    }
    Ok(())
}

#[test]
fn a_ranking_is_asked_for_with_the_urgency_of_a_search() -> Tested {
    let kit = store(&trio())?;
    let (fake, ranker) = pair(FakeRanker::new("rank"));
    let learned = Learned { meaning: Offer::Off, ranking: Offer::Ready(ranker), ..Learned::default() };
    search(&kit.pool, &kit.scopes(), &Request::one("ferry", 100_000), &learned)?;
    assert_eq!(fake.urged(), [Urgency::Search]);
    Ok(())
}

#[test]
fn a_question_gets_the_same_answers_in_the_same_order_whatever_size_of_call_the_ranking_model_stands_at() -> Tested {
    let mut seeded = Seeded::new(775);
    let notes: Vec<(String, String)> = (0..25)
        .map(|number: u64| {
            let words = seeded.words(number.saturating_mul(7).rem_euclid(40).saturating_add(1));
            (format!("d{number:02}.txt"), format!("ferry {words}"))
        })
        .collect();
    let kit = store(&notes)?;
    let mut answers = Vec::new();
    for shape in [(1, 1), (1 << 6, 20), (1 << 7, 100), (1 << 9, 20), (1 << 32, 100)] {
        let fake = FakeRanker::with("rank", Taste { swayed: true, ..Taste::default() });
        fake.seam().reshape(CallShape { size: shape.0, rows: shape.1 });
        let (fake, answer) = with(&kit, fake)?;
        assert_eq!((fake.ranked(), &answer.partial), (20, &None));
        answers.push(places(&answer));
    }
    let first = answers.first().cloned().ok_or("an answer")?;
    assert_ne!(first, fused(&kit)?);
    assert_eq!(answers, vec![first; 5]);
    Ok(())
}

#[test]
fn model_scores_that_differ_in_their_last_bit_alone_leave_the_fused_order() -> Tested {
    let kit = Kit::new()?;
    let notes = [
        ("a.txt", "ferry alpha"),
        ("b.txt", "ferry omega beside the pier"),
        ("c.txt", "ferry omega beside the pier at dusk in rain"),
    ];
    for (path, text) in notes {
        kit.tree.put(path, text);
        kit.sync()?;
    }
    assert_eq!(fused(&kit)?, ["a", "b", "c"]);
    for word in ["rain", "omega"] {
        let taste = Taste { nudged: Some(word.to_owned()), ..Taste::default() };
        let (fake, answer) = with(&kit, FakeRanker::with("rank", taste))?;
        assert_eq!((places(&answer), fake.ranked()), (["a", "b", "c"].map(String::from).to_vec(), 3), "{word}");
    }
    let taste = Taste { liked: Some("rain".to_owned()), nudged: Some("omega".to_owned()), ..Taste::default() };
    let (_, answer) = with(&kit, FakeRanker::with("rank", taste))?;
    assert_eq!(places(&answer), ["a", "c", "b"]);
    Ok(())
}
