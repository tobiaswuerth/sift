use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sift_encode::Encoder;
use sift_search::answer::{Learned, Offer, Request, Scope};
use sift_store::manifest::{lex_name, text_name};
use sift_testkit::encoder::{Fake, Manner};
use sift_testkit::kit::Kit;
use sift_testkit::meaning::encode;
use sift_testkit::ranker::{FakeRanker, Taste};

use crate::unknown::within;
use crate::unreadable::IN_PART;

type Tested = Result<(), Box<dyn std::error::Error>>;

const EVERY: Duration = Duration::from_secs(60);

pub(crate) fn ferries() -> Result<Kit, Box<dyn std::error::Error>> {
    let kit = Kit::new()?;
    kit.tree.put("a.md", "ferry alpha");
    kit.sync()?;
    let encoder: Arc<dyn Encoder> = Arc::new(Fake::new("model"));
    encode(&kit, &encoder, EVERY)?;
    Ok(kit)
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
    let learned = Learned { meaning: Offer::Ready(once), ranking: Offer::Off, ..Learned::default() };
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
        let learned = Learned { meaning: Offer::Ready(encoder), ranking: Offer::Ready(ranker), ..Learned::default() };
        let answer = within(&open, &request, &scopes, &learned)?;
        assert_eq!(open.collection.snapshot().damaged().len(), 1);
        assert_eq!((answer.hits.len(), answer.partial.as_deref()), (21, Some(IN_PART)));
    }
    Ok(())
}

#[test]
fn passages_encoded_while_a_question_was_asked_are_not_said_to_be_unencoded() -> Tested {
    let unencoded = Learned { meaning: Offer::Unencoded, ranking: Offer::Unencoded, ..Learned::default() };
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
        let learned = Learned { meaning: Offer::Off, ranking: Offer::Ready(ranker), ..Learned::default() };
        let request = Request { compact, ..Request::one("ferry", size) };
        let answer = within(&open, &request, &open.scopes(), &learned)?;
        assert_eq!(answer.hits.first().map(|hit| hit.at.as_str()), Some("kit/liked.md:1-1"), "{size} {answer:?}");
        let told = answer.partial.unwrap_or_default();
        assert!(!told.contains("ranking was left out"), "{size} {compact} {told}");
    }
    Ok(())
}
