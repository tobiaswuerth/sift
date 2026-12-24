use std::collections::BTreeSet;
use std::fmt::Write;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use sift_core::help::Alone;
use sift_core::passages::Policy;
use sift_core::time::Deadline;
use sift_index::collection::Collection;
use sift_sched::pool::Pool;
use sift_search::answer::{Answer, LACKING, Learned, Refusal, Request, Scope};
use sift_search::search;
use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_sync::{Plan, sync};
use sift_testkit::clock::Ticking;
use sift_testkit::kit::{Kit, NAME};
use sift_testkit::memory::Memory;
use sift_testkit::tree::Tree;

type Tested = Result<(), Box<dyn std::error::Error>>;

fn scopes_of(collection: Arc<Collection>) -> Vec<Scope> {
    vec![Scope { name: NAME.to_owned(), collection }]
}

fn big_segment(kit: &Kit, rows: usize) -> Result<(), Box<dyn std::error::Error>> {
    let plan = Plan {
        policy: Policy::STANDARD,
        segment_rows: rows,
        segment_bytes: u64::MAX,
        every: Duration::from_secs(600),
        rooms: [2, 1, 1, 1, 1, 1],
        source: "tree".to_owned(),
        converter: None,
        encoder: None,
        dimensions: None,
    };
    sync(&kit.pool, &kit.collection, Arc::<Tree>::clone(&kit.tree), plan)?;
    Ok(())
}

fn many(count: usize) -> Result<Kit, Box<dyn std::error::Error>> {
    let kit = Kit::new()?;
    for number in 0..count {
        kit.tree.put(&format!("f{number}.md"), &format!("alpha beta number{number}"));
    }
    big_segment(&kit, count.saturating_add(1))?;
    Ok(kit)
}

#[test]
fn a_phrase_answers_at_most_two_hundred_passages_of_a_segment_without_a_note() -> Tested {
    let kit = many(260)?;
    assert_eq!(kit.collection.snapshot().parts().len(), 1);
    let answer = kit.search("\"alpha beta\"", 1_000_000)?;
    assert_eq!((answer.hits.len(), answer.partial), (200, None));
    assert_eq!(kit.search("\"beta alpha\"", 1_000_000)?.hits.len(), 0);
    Ok(())
}

fn checking(kit: &Kit, query: &str, phrase_checks: u32) -> Result<Answer, Refusal> {
    let deadline = Deadline::within(kit.clock.as_ref(), Duration::from_secs(30));
    let request = Request { phrase_checks, ..Request::one(query, 1_000_000) };
    search(&kit.pool, &kit.scopes(), &request, deadline, &Learned::default())
}

#[test]
fn a_phrase_held_by_more_passages_than_are_checked_makes_the_answer_partial() -> Tested {
    let kit = many(1_201)?;
    let answer = checking(&kit, "\"alpha beta\"", 1_200)?;
    let said = "more than 1,200 passages of a segment hold the words of a quoted phrase: only the 1,200 best by \
                those words were checked for it";
    assert_eq!((answer.hits.len(), answer.partial.as_deref()), (200, Some(said)));
    let fewer = checking(&kit, "\"alpha beta\" -number0", 1_200)?;
    assert_eq!((fewer.hits.len(), fewer.partial), (200, None));
    Ok(())
}

#[test]
fn a_phrase_held_by_as_many_passages_as_are_checked_is_answered_without_a_note() -> Tested {
    let few = checking(&many(1_200)?, "\"alpha beta\"", 1_200)?;
    assert_eq!((few.hits.len(), few.partial), (200, None));
    Ok(())
}

#[test]
fn only_as_many_passages_are_checked_for_a_phrase_as_the_request_allows() -> Tested {
    let answer = checking(&many(260)?, "\"alpha beta\"", 100)?;
    assert_eq!(answer.hits.len(), 100);
    Ok(())
}

const WHOLE_STEP: u64 = 97;

#[test]
fn a_tighter_deadline_gives_fewer_phrase_hits_but_never_a_wrong_one() -> Tested {
    let ticking = Arc::new(Ticking::default());
    let kit = Kit::timed(Arc::<Ticking>::clone(&ticking))?;
    for number in 0..6 {
        kit.tree.put(&format!("{number}.md"), &format!("# Zebra {number}\n\nstripes of herd {number}"));
    }
    kit.sync()?;
    let request = Request::one("\"zebra stripes\" herd", 4000);
    let whole = kit.search("\"zebra\" \"stripes\" herd", request.size)?;
    assert_eq!((whole.hits.len(), whole.partial.clone()), (6, None));
    kit.pool.close()?;
    let alone = Pool::start(0, Arc::clone(&kit.clock))?;
    ticking.tick(Duration::from_micros(1));
    let (mut seen, mut budget) = (BTreeSet::new(), 0_u64);
    while budget < 2500 {
        let cold = Arc::new(Collection::open(
            Arc::<Memory>::clone(&kit.files),
            Arc::clone(&kit.clock),
            &PathBuf::from("store"),
            Arc::new(Alone),
        )?);
        let deadline = Deadline::within(kit.clock.as_ref(), Duration::from_micros(budget));
        let answer = search(
            &alone,
            &scopes_of(cold),
            &Request::one("\"zebra\" \"stripes\" herd", 4000),
            deadline,
            &Learned::default(),
        )?;
        assert!(answer.hits.iter().all(|hit| whole.hits.contains(hit)), "budget {budget}");
        assert!(answer.partial.is_some() || answer.hits == whole.hits, "budget {budget}");
        seen.insert((answer.hits.len(), answer.partial.is_some()));
        budget = budget.saturating_add(if answer.partial.is_some() { 1 } else { WHOLE_STEP });
    }
    assert!(seen.contains(&(0, true)) && seen.contains(&(6, false)));
    assert!(seen.iter().any(|(hits, partial)| *partial && (1..6).contains(hits)), "{seen:?}");
    alone.close()?;
    Ok(())
}

#[test]
fn a_store_file_damaged_anywhere_never_gives_a_phrase_answer_that_differs() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("a.md", "# Zebra\n\nstripes in the grass");
    kit.tree.put("b.jsonl", "{\"id\": 1, \"text\": \"a zebra stripes record\"}");
    kit.sync()?;
    let request = Request::one("\"zebra stripes\"", 4000);
    let expected = kit.search("\"zebra stripes\"", request.size)?.hits;
    assert_eq!(expected.len(), 2);
    let mut named = 0;
    for path in kit.files.faults.paths() {
        for place in 0..usize::try_from(kit.files.length(&path)?)? {
            let files = Arc::new(kit.files.faults.restarted());
            files.faults.damage(&path, place);
            let opened =
                Collection::open(files, Arc::clone(&kit.clock), &PathBuf::from("store"), Arc::new(Alone)).map(Arc::new);
            let deadline = Deadline::within(kit.clock.as_ref(), Duration::from_secs(30));
            let answered = opened
                .map_err(Refusal::Store)
                .and_then(|store| search(&kit.pool, &scopes_of(store), &request, deadline, &Learned::default()));
            let lacking = |note: &Option<String>| *note == Some(format!("kit {LACKING}"));
            let whole = path.file_name().is_some_and(|name| name.to_string_lossy().starts_with("MANIFEST-"));
            let sound = match answered {
                Ok(answer) if answer.hits == expected && answer.partial.is_none() => true,
                Ok(answer) => {
                    named += usize::from(lacking(&answer.partial));
                    answer.hits.is_empty() && lacking(&answer.partial)
                }
                Err(refusal) => refusal == Refusal::Store(Failure::Damaged(path.clone())) && whole,
            };
            assert!(sound, "{} byte {place}", path.display());
        }
    }
    assert!(named > 0, "a damaged file is told in the answer");
    assert!(noted_twice(&kit)?, "the same lack of two phrasings is named once");
    Ok(())
}

#[test]
fn a_prefix_that_is_also_a_word_of_the_query_is_searched_once() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("net.md", "# A\n\nnetwork traffic\n\n# B\n\nnetware legacy\n");
    kit.sync()?;
    let both = kit.search("network net*", 1_000_000)?;
    assert_eq!(both.hits.len(), 1);
    assert!(both.hits.iter().all(|hit| hit.text.contains("network") && hit.text.contains("netware")));
    Ok(())
}

#[test]
fn more_than_two_hundred_hits_keep_the_best_from_every_segment() -> Tested {
    let kit = Kit::new()?;
    for number in 0..220 {
        kit.tree.put(&format!("low-{number:03}.md"), &format!("zebra doc{number}"));
    }
    big_segment(&kit, 250)?;
    kit.tree.put("z-high.md", "zebra zebra zebra zebra");
    big_segment(&kit, 250)?;
    assert_eq!(kit.collection.snapshot().parts().len(), 2);
    let answer = kit.search("zebra", 1_000_000)?;
    assert_eq!(answer.hits.len(), 200);
    assert_eq!(answer.hits.first().map(|hit| hit.at.as_str()), Some("kit/z-high.md:1-1"));
    Ok(())
}

fn spelled(mut number: usize) -> String {
    let mut made = String::new();
    for _ in 0..4 {
        let digit = u8::try_from(number % 26).unwrap_or(0);
        made.push(char::from(b'a'.saturating_add(digit)));
        number /= 26;
    }
    made
}

#[test]
fn a_quoted_phrase_is_not_named_absent_when_the_query_has_a_hit() -> Tested {
    let kit = Kit::new()?;
    let mut rows = String::new();
    for number in 0..1_200 {
        writeln!(rows, "{{\"id\": \"r{number:05}\", \"text\": \"{} beta alpha\"}}", spelled(number))?;
    }
    writeln!(rows, "{{\"id\": \"z\", \"text\": \"alpha beta zzz\"}}")?;
    kit.tree.put("rows.jsonl", &rows);
    big_segment(&kit, 1_202)?;
    let answer = checking(&kit, "\"alpha beta\" zzz", 1_200)?;
    assert_eq!(answer.hits.iter().map(|hit| hit.at.as_str()).collect::<Vec<_>>(), ["kit/rows.jsonl#z:1-1"]);
    assert_eq!(answer.absent, []);
    let said = answer.partial.unwrap_or_default();
    assert!(said.starts_with("more than 1,200 passages of a segment") && !said.contains("deadline"), "{said}");
    assert_eq!(Request::one("", 0).phrase_checks, 20_000);
    Ok(())
}

fn noted_twice(kit: &Kit) -> Result<bool, Box<dyn std::error::Error>> {
    let request = Request {
        queries: vec!["zebra stripes".to_owned(), "stripes zebra".to_owned()],
        size: 4000,
        ..Request::one("", 0)
    };
    let mut once = false;
    for path in kit.files.faults.paths() {
        for place in 0..usize::try_from(kit.files.length(&path)?)? {
            let files = Arc::new(kit.files.faults.restarted());
            files.faults.damage(&path, place);
            let Ok(store) = Collection::open(files, Arc::clone(&kit.clock), &PathBuf::from("store"), Arc::new(Alone))
            else {
                continue;
            };
            let deadline = Deadline::within(kit.clock.as_ref(), Duration::from_secs(30));
            let Ok(answer) = search(&kit.pool, &scopes_of(Arc::new(store)), &request, deadline, &Learned::default())
            else {
                continue;
            };
            let note = answer.partial.unwrap_or_default();
            once |= note.matches(LACKING).count() == 1;
        }
    }
    Ok(once)
}

#[test]
fn a_phrase_behind_the_first_64_words_is_not_applied_and_the_answer_says_so() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("a.md", "zebra herd");
    kit.sync()?;
    let filler: Vec<String> =
        ('a'..='z').flat_map(|one| ('a'..='c').map(move |other| format!("q{one}{other}"))).take(64).collect();
    let behind = kit.search(&format!("zebra {} \"savanna grass\"", filler.join(" ")), 4_000)?;
    let told = "a phrasing of more than 64 words was searched by words for its first 64, and the phrases quoted \
                behind them were not applied; a model, where set, read it whole";
    assert_eq!((behind.hits.len(), behind.partial.as_deref()), (1, Some(told)));
    let cut = kit.search(&format!("zebra {}", filler.join(" ")), 4_000)?.partial.unwrap_or_default();
    assert!(
        cut.starts_with("a phrasing of more than 64 words was searched by words for its first 64; a model"),
        "{cut}"
    );
    Ok(())
}
