use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sift_core::help::Alone;
use sift_core::time::Deadline;
use sift_encode::Encoder;
use sift_index::collection::Collection;
use sift_sched::pool::Pool;
use sift_search::answer::{LATE, Learned, Offer, Request, Scope};
use sift_search::search;
use sift_store::files::Files;
use sift_store::manifest::{lex_name, text_name, vector_name};
use sift_testkit::clock::Still;
use sift_testkit::encoder::{Fake, Manner};
use sift_testkit::kit::Kit;
use sift_testkit::meaning::encode;
use sift_testkit::memory::Memory;
use sift_testkit::ranker::{Expiry, FakeRanker, Taste};

use crate::unknown::within;
use crate::unreadable::IN_PART;

type Tested = Result<(), Box<dyn std::error::Error>>;

const EVERY: Duration = Duration::from_secs(60);
const UNMEANT_IN_TIME: &str = "meaning was left out, as the time ran out before the model answered";

pub(crate) fn ferries() -> Result<Kit, Box<dyn std::error::Error>> {
    let kit = Kit::new()?;
    kit.tree.put("a.md", "ferry alpha");
    kit.sync()?;
    let encoder: Arc<dyn Encoder> = Arc::new(Fake::new("model"));
    encode(&kit, &encoder, EVERY)?;
    Ok(kit)
}

fn meaning(manner: Manner) -> Learned {
    Learned { meaning: Offer::Ready(Arc::new(Fake::with("model", manner))), ranking: Offer::Off }
}

#[test]
fn nothing_is_sent_to_a_model_once_the_deadline_has_passed_and_the_answer_says_why() -> Tested {
    let kit = ferries()?;
    let learned = meaning(Manner { unwound: Some("ferry".to_owned()), ..Manner::default() });
    let passed = Deadline::within(kit.clock.as_ref(), Duration::ZERO);
    let answer = search(&kit.pool, &kit.scopes(), &Request::one("ferry", 4_000), passed, &learned)?;
    assert_eq!(answer.partial, Some(format!("{UNMEANT_IN_TIME}; {LATE}")));
    Ok(())
}

#[test]
fn a_model_that_answers_too_late_is_told_apart_and_leaves_half_of_the_time_to_show_the_hits() -> Tested {
    let kit = ferries()?;
    let learned = meaning(Manner { pausing_at: Some(0), ..Manner::default() });
    let cold = Collection::open(
        Arc::<Memory>::clone(&kit.files),
        Arc::clone(&kit.clock),
        Path::new("store"),
        Arc::new(Alone),
    )?;
    let scopes = [Scope { name: "cold".to_owned(), collection: Arc::new(cold) }];
    let deadline = Deadline::within(kit.clock.as_ref(), Duration::from_secs(1));
    let answer = search(&kit.pool, &scopes, &Request::one("ferry", 4_000), deadline, &learned)?;
    let texts: Vec<&str> = answer.hits.iter().map(|hit| hit.text.as_str()).collect();
    assert_eq!((texts, answer.partial.as_deref()), (vec!["ferry alpha"], Some(UNMEANT_IN_TIME)));
    Ok(())
}

#[test]
fn a_second_try_that_loses_meaning_does_not_replace_the_first() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("a.md", "ferry alpha");
    kit.sync()?;
    kit.tree.put("b.md", "ferry beta");
    kit.sync()?;
    let manner = || Manner::aliased(&[["boat", "ferry"]]);
    let encoder: Arc<dyn Encoder> = Arc::new(Fake::with("model", manner()));
    encode(&kit, &encoder, EVERY)?;
    let hurt = kit.collection.snapshot().manifest().segments.last().map(|segment| segment.id).ok_or("a segment")?;
    let files = Arc::new(kit.files.faults.restarted());
    let open = kit.again(&files)?;
    files.faults.damage(&Path::new("store").join(text_name(hurt)), 30);
    let once: Arc<dyn Encoder> = Arc::new(Fake::with("model", Manner { failing_from: Some(1), ..manner() }));
    let learned = Learned { meaning: Offer::Ready(once), ranking: Offer::Off };
    let answer = within(&open, &Request::one("boat", 4_000), &open.scopes(), &learned)?;
    let places: Vec<&str> = answer.hits.iter().map(|hit| hit.at.as_str()).collect();
    assert_eq!(places, ["kit/a.md:1-1"], "{answer:?}");
    assert_eq!(open.collection.snapshot().damaged().len(), 1);
    Ok(())
}

fn harbour() -> Result<Kit, Box<dyn std::error::Error>> {
    let kit = Kit::new()?;
    for number in 0..19 {
        kit.tree.put(&format!("a{number}.md"), &format!("ferry ferry calm{number}"));
    }
    kit.tree.put("last.md", &format!("ferry snag {}", "gravel ".repeat(40)));
    kit.sync()?;
    let encoder: Arc<dyn Encoder> = Arc::new(Fake::new("model"));
    encode(&kit, &encoder, EVERY)?;
    Ok(kit)
}

#[test]
fn a_second_try_that_shows_as_many_hits_but_lost_a_model_does_not_replace_the_first() -> Tested {
    let harbour = harbour()?;
    let kit = ferries()?;
    let hurt = kit.collection.snapshot().manifest().segments.last().map(|segment| segment.id).ok_or("a segment")?;
    let request = Request { compact: true, ..Request::one("ferry", 8_000) };
    let snagged = || Taste { unwound: Some("snag".to_owned()), ..Taste::default() };
    for (failing_from, taste) in [(Some(1), Taste::default()), (None, snagged())] {
        let files = Arc::new(kit.files.faults.restarted());
        let open = kit.again(&files)?;
        files.faults.damage(&Path::new("store").join(lex_name(hurt)), 53);
        let mut scopes = harbour.scopes();
        scopes.extend(open.scopes().into_iter().map(|scope| Scope { name: "shut".to_owned(), ..scope }));
        let encoder: Arc<dyn Encoder> = Arc::new(Fake::with("model", Manner { failing_from, ..Manner::default() }));
        let ranker = Arc::new(FakeRanker::with("rank", taste));
        let learned = Learned { meaning: Offer::Ready(encoder), ranking: Offer::Ready(ranker) };
        let answer = within(&open, &request, &scopes, &learned)?;
        assert_eq!(open.collection.snapshot().damaged().len(), 1);
        assert_eq!((answer.hits.len(), answer.partial.as_deref()), (21, Some(IN_PART)));
    }
    Ok(())
}

#[test]
fn passages_encoded_while_a_question_was_asked_are_not_said_to_be_unencoded() -> Tested {
    let unencoded = Learned { meaning: Offer::Unencoded, ranking: Offer::Unencoded };
    let kit = Kit::new()?;
    kit.tree.put("a.md", "ferry alpha");
    kit.sync()?;
    let request = Request::one("ferry", 4_000);
    let before = within(&kit, &request, &kit.scopes(), &unencoded)?;
    let none = "meaning was left out: no passage is encoded yet: sync to encode them";
    assert_eq!((before.hits.len(), before.partial.as_deref()), (1, Some(none)));
    let encoded = ferries()?;
    let after = within(&encoded, &request, &encoded.scopes(), &unencoded)?;
    let some = "meaning was left out: the first passages were encoded while this was asked: search again";
    assert_eq!((after.hits.len(), after.partial.as_deref()), (1, Some(some)));
    Ok(())
}

fn slow(clock: &Arc<Still>, span: Duration) -> Arc<FakeRanker> {
    let expiring = Some(Expiry { clock: Arc::<Still>::clone(clock), span });
    Arc::new(FakeRanker::with("rank", Taste { expiring, ..Taste::default() }))
}

#[test]
fn nothing_is_sent_to_the_ranking_model_once_the_deadline_has_passed() -> Tested {
    let still = Arc::new(Still::default());
    let kit = Kit::timed(Arc::<Still>::clone(&still))?;
    kit.tree.put("a.md", "ferry alpha");
    kit.tree.put("b.md", "ferry beta");
    kit.sync()?;
    let ranker = slow(&still, Duration::from_secs(20));
    let learned = Learned { meaning: Offer::Off, ranking: Offer::Ready(Arc::<FakeRanker>::clone(&ranker)) };
    let idle = Pool::start(0, Arc::<Still>::clone(&still))?;
    let deadline = Deadline::within(still.as_ref(), Duration::from_secs(30));
    let answer = search(&idle, &kit.scopes(), &Request::one("ferry", 4_000), deadline, &learned)?;
    idle.close()?;
    assert_eq!((ranker.asked().len(), ranker.ranked()), (2, 0));
    assert!(answer.partial.is_some_and(|told| told.ends_with(LATE)));
    Ok(())
}

#[test]
fn a_second_try_that_is_not_ranked_in_time_does_not_replace_the_first() -> Tested {
    let still = Arc::new(Still::default());
    let kit = Kit::timed(Arc::<Still>::clone(&still))?;
    kit.tree.put("a.md", "ferry alpha");
    kit.tree.put("b.md", "ferry beta");
    kit.sync()?;
    let encoder: Arc<dyn Encoder> = Arc::new(Fake::new("model"));
    encode(&kit, &encoder, EVERY)?;
    let snapshot = kit.collection.snapshot();
    let segment = snapshot.manifest().segments.first().ok_or("a segment")?;
    let vectors = vector_name(segment.id, segment.parts.first().ok_or("its vectors")?.id);
    let files = Arc::new(kit.files.faults.restarted());
    let open = kit.again(&files)?;
    let long = usize::try_from(files.length(&Path::new("store").join(&vectors))?)?;
    files.faults.damage(&Path::new("store").join(&vectors), long / 2);
    let ranker = slow(&still, Duration::from_secs(8));
    let learned = Learned { meaning: Offer::Ready(encoder), ranking: Offer::Ready(ranker) };
    let answer = within(&open, &Request::one("ferry", 4_000), &open.scopes(), &learned)?;
    let told =
        "kit was searched in part, as some of its store could not be read: search again, and sync it if this stays";
    assert_eq!((answer.hits.len(), answer.partial.as_deref()), (2, Some(told)));
    assert_eq!(open.collection.snapshot().damaged().len(), 1);
    Ok(())
}

#[test]
fn a_second_try_that_is_whole_and_ranked_replaces_one_the_ranking_model_could_not_rank() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("plain.md", &format!("ferry ferry ferry {}", "tide ".repeat(56).trim_end()));
    kit.tree.put("liked.md", &format!("ferry beta {}", "reed ".repeat(72).trim_end()));
    kit.tree.put("poor.md", &format!("ferry {}", "sand ".repeat(400).trim_end()));
    kit.tree.put("poorer.md", &format!("ferry {}", "silt ".repeat(500).trim_end()));
    kit.sync()?;
    kit.tree.put("hurt.md", "ferry gamma");
    kit.sync()?;
    let hurt = kit.collection.snapshot().manifest().segments.last().map(|segment| segment.id).ok_or("a segment")?;
    for (size, compact) in [(4_000, false), (4_000, true), (480, false), (500, false)] {
        let files = Arc::new(kit.files.faults.restarted());
        let open = kit.again(&files)?;
        files.faults.damage(&Path::new("store").join(text_name(hurt)), 30);
        let ranker = Arc::new(FakeRanker::with("rank", Taste { liked: Some("beta".to_owned()), ..Taste::default() }));
        let learned = Learned { meaning: Offer::Off, ranking: Offer::Ready(ranker) };
        let request = Request { compact, ..Request::one("ferry", size) };
        let answer = within(&open, &request, &open.scopes(), &learned)?;
        assert_eq!(answer.hits.first().map(|hit| hit.at.as_str()), Some("kit/liked.md:1-1"), "{size} {answer:?}");
        let told = answer.partial.unwrap_or_default();
        assert!(!told.contains("ranking was left out"), "{size} {compact} {told}");
    }
    Ok(())
}
