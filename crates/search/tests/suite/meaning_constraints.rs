use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::Deadline;
use sift_encode::Encoder;
use sift_search::answer::{Answer, LACKING, Refusal, Request};
use sift_search::search;
use sift_testkit::encoder::{Fake, Manner};
use sift_testkit::kit::Kit;
use sift_testkit::meaning::encode;

use crate::learned;

type Tested = Result<(), Box<dyn std::error::Error>>;

const EVERY: Duration = Duration::from_secs(60);

fn encoder() -> Arc<dyn Encoder> {
    Arc::new(Fake::with("model", Manner::aliased(&[["boat", "ferry"]])))
}

fn built(notes: &[(&str, &str)]) -> Result<(Kit, Arc<dyn Encoder>), Box<dyn std::error::Error>> {
    let kit = Kit::new()?;
    for (path, text) in notes {
        kit.tree.put(path, text);
    }
    kit.sync()?;
    let encoder = encoder();
    encode(&kit, &encoder, EVERY)?;
    Ok((kit, encoder))
}

fn ask(kit: &Kit, encoder: &Arc<dyn Encoder>, query: &str, filter: Option<&str>) -> Result<Answer, Refusal> {
    let deadline = Deadline::within(kit.clock.as_ref(), Duration::from_secs(30));
    let request = Request {
        queries: vec![query.to_owned()],
        size: 100_000,
        filter: filter.map(str::to_owned),
        compact: false,
        fields: Vec::new(),
    };
    search(&kit.pool, &kit.scopes(), &request, deadline, &learned::ready(encoder))
}

fn paths(answer: &Answer) -> Vec<String> {
    let mut found: Vec<String> = answer
        .hits
        .iter()
        .map(|hit| hit.at.rsplit_once(':').map_or(hit.at.as_str(), |(path, _)| path).replace("kit/", ""))
        .collect();
    found.sort_unstable();
    found
}

const NOTES: [(&str, &str); 4] = [
    ("near.txt", "the ferry crosses at dawn"),
    ("barred.txt", "the ferry crosses the gale at dawn"),
    ("phrase.txt", "a red boat on the quay"),
    ("loose.txt", "the boat was red"),
];

#[test]
fn meaning_alone_finds_a_passage_with_none_of_the_query_words() -> Tested {
    let (kit, encoder) = built(&NOTES)?;
    let found = paths(&ask(&kit, &encoder, "boat", None)?);
    assert!(found.contains(&"near.txt".to_owned()), "{found:?}");
    Ok(())
}

#[test]
fn a_left_out_word_bars_meaning_hits_that_hold_it() -> Tested {
    let (kit, encoder) = built(&NOTES)?;
    let open = paths(&ask(&kit, &encoder, "boat", None)?);
    assert!(open.contains(&"barred.txt".to_owned()), "{open:?}");
    let shut = paths(&ask(&kit, &encoder, "boat -gale", None)?);
    assert!(!shut.contains(&"barred.txt".to_owned()), "{shut:?}");
    assert!(shut.contains(&"near.txt".to_owned()), "{shut:?}");
    Ok(())
}

#[test]
fn a_quoted_phrase_bars_meaning_hits_that_lack_it() -> Tested {
    let (kit, encoder) = built(&NOTES)?;
    let open = paths(&ask(&kit, &encoder, "red boat", None)?);
    assert!(open.contains(&"near.txt".to_owned()), "{open:?}");
    assert!(open.contains(&"loose.txt".to_owned()), "{open:?}");
    let shut = paths(&ask(&kit, &encoder, "\"red boat\"", None)?);
    assert_eq!(shut, ["phrase.txt"]);
    Ok(())
}

#[test]
fn a_filter_bars_meaning_hits_whose_field_fails() -> Tested {
    let notes = [
        ("old.md", "---\nyear: 2001\n---\nthe ferry crosses"),
        ("new.md", "---\nyear: 2024\n---\nthe ferry crosses"),
        ("none.md", "the ferry crosses"),
    ];
    let (kit, encoder) = built(&notes)?;
    let shut = paths(&ask(&kit, &encoder, "boat", Some("year > 2010"))?);
    assert_eq!(shut, ["new.md"]);
    let all = paths(&ask(&kit, &encoder, "boat", Some("not year or year > 2010"))?);
    assert_eq!(all, ["new.md", "none.md"]);
    Ok(())
}

#[test]
fn every_constraint_together_leaves_only_documents_that_meet_all() -> Tested {
    let notes = [
        ("a.md", "---\nyear: 2024\n---\nthe red boat sails"),
        ("b.md", "---\nyear: 2024\n---\nthe red boat sails in the gale"),
        ("c.md", "---\nyear: 1999\n---\nthe red boat sails"),
        ("d.md", "---\nyear: 2024\n---\nthe red ferry sails"),
    ];
    let (kit, encoder) = built(&notes)?;
    let found = paths(&ask(&kit, &encoder, "\"red boat\" -gale", Some("year >= 2000"))?);
    assert_eq!(found, ["a.md"]);
    Ok(())
}

#[test]
fn a_search_with_a_left_out_word_whose_deadline_passed_before_the_words_were_read_returns_no_meaning_hits() -> Tested {
    let (kit, encoder) = built(&NOTES)?;
    let passed = Deadline::within(kit.clock.as_ref(), Duration::ZERO);
    let request = Request {
        queries: vec!["boat -gale".to_owned()],
        size: 100_000,
        filter: None,
        compact: false,
        fields: Vec::new(),
    };
    let answer = search(&kit.pool, &kit.scopes(), &request, passed, &learned::ready(&encoder))?;
    assert!(answer.hits.is_empty(), "{:?}", answer.hits);
    assert!(answer.partial.as_deref().is_some_and(|note| note.contains("deadline")), "{:?}", answer.partial);
    Ok(())
}

#[test]
fn a_collection_whose_vectors_are_damaged_leaves_only_its_own_meaning_out() -> Tested {
    let (alpha, encoder) = built(&NOTES)?;
    let (beta, _) = built(&[("other.txt", "a ferry in the fog")])?;
    let vectors: Vec<PathBuf> =
        beta.files.faults.paths().into_iter().filter(|path| path.to_string_lossy().contains(".vec-")).collect();
    let [damaged] = vectors.as_slice() else { return Err("one vector file".into()) };
    beta.files.faults.damage(damaged, 40);
    let mut scopes = alpha.scopes();
    scopes
        .extend(beta.scopes().into_iter().map(|scope| sift_search::answer::Scope { name: "beta".to_owned(), ..scope }));
    let deadline = Deadline::within(alpha.clock.as_ref(), Duration::from_secs(30));
    let request =
        Request { queries: vec!["boat".to_owned()], size: 100_000, filter: None, compact: false, fields: Vec::new() };
    let answer = search(&alpha.pool, &scopes, &request, deadline, &learned::ready(&encoder))?;
    let told = format!("beta {LACKING}: {}; meaning covers 80% of passages", damaged.display());
    assert_eq!(answer.partial, Some(told));
    assert!(paths(&answer).contains(&"near.txt".to_owned()), "{:?}", paths(&answer));
    Ok(())
}
