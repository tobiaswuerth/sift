use std::collections::BTreeSet;
use std::fmt::Write;
use std::path::PathBuf;
use std::sync::Arc;

use sift_core::help::Alone;
use sift_core::num::far;
use sift_index::collection::Collection;
use sift_search::answer::{Answer, LACKING, Learned, Request, Scope};
use sift_search::refusal::Refusal;
use sift_search::search;
use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_testkit::kit::{Kit, NAME};
use sift_testkit::memory::Memory;
use sift_testkit::seeded::Seeded;

use crate::buried::one_segment_of;

type Tested = Result<(), Box<dyn std::error::Error>>;

const MOST_ROWS: usize = 4_300;

fn scopes_of(collection: Arc<Collection>) -> Vec<Scope> {
    vec![Scope { name: NAME.to_owned(), collection }]
}

fn recorded(texts: impl IntoIterator<Item = String>) -> Result<Kit, Box<dyn std::error::Error>> {
    let kit = Kit::new()?;
    let mut rows = String::new();
    for (number, text) in texts.into_iter().enumerate() {
        writeln!(rows, "{{\"id\": \"r{number}\", \"text\": \"{text}\"}}")?;
    }
    kit.tree.put("rows.jsonl", &rows);
    one_segment_of(&kit, MOST_ROWS)?;
    assert_eq!(kit.collection.snapshot().parts().len(), 1);
    Ok(kit)
}

fn checking(kit: &Kit, query: &str, phrase_checks: u32) -> Result<Answer, Refusal> {
    let request = Request { phrase_checks, ..Request::one(query, 1_000_000) };
    search(&kit.pool, &kit.scopes(), &request, &Learned::default())
}

fn places(answer: &Answer) -> Vec<&str> {
    answer.hits.iter().map(|hit| hit.at.trim_start_matches("kit/rows.jsonl#").trim_end_matches(":1-1")).collect()
}

#[test]
fn a_phrase_answers_the_two_hundred_best_passages_of_a_segment_however_many_are_checked_first() -> Tested {
    let kit = recorded((0..260).map(|number| format!("alpha beta number{number}{}", " rest".repeat(number % 7))))?;
    let whole = kit.search("\"alpha beta\"", 1_000_000)?;
    assert_eq!((whole.hits.len(), whole.partial.as_deref()), (200, None));
    for first in [0, 1, 199, 200, 259, 260, 261] {
        let answer = checking(&kit, "\"alpha beta\"", first)?;
        assert_eq!((places(&answer), answer.partial.as_deref()), (places(&whole), None), "{first} checked first");
    }
    assert_eq!(checking(&kit, "\"beta alpha\"", 1)?.hits.len(), 0);
    Ok(())
}

#[test]
fn a_phrase_is_found_in_the_last_of_the_passages_that_hold_its_words() -> Tested {
    let last = MOST_ROWS - 1;
    let text = |number: usize| if number == 0 || number == last { "alpha beta and a long rest" } else { "beta alpha" };
    let kit = recorded((0..MOST_ROWS).map(|number| text(number).to_owned()))?;
    let answer = checking(&kit, "\"alpha beta\"", 64)?;
    assert_eq!((places(&answer), answer.partial.as_deref()), (vec!["r0", &format!("r{last}")], None));
    assert_eq!(checking(&kit, "\"beta beta\"", 64)?.absent.len(), 1);
    Ok(())
}

#[test]
fn a_lot_of_passages_none_of_which_holds_the_words_is_passed_over() -> Tested {
    let text = |number: usize| match number {
        299 => "alpha beta",
        0..299 => "beta alpha",
        _ => "gamma delta",
    };
    let kit = recorded((0..MOST_ROWS).map(|number| text(number).to_owned()))?;
    let answer = checking(&kit, "\"alpha beta\"", 64)?;
    assert_eq!((places(&answer), answer.partial.as_deref()), (vec!["r299"], None));
    Ok(())
}

#[test]
fn a_seeded_store_answers_quoted_texts_with_the_passages_that_hold_them() -> Tested {
    let mut random = Seeded::new(41);
    let mut draw = |count: u64| -> Vec<&str> {
        (0..count).filter_map(|_| ["alpha", "beta", "gamma", "delta"].get(far(random.below(4)))).copied().collect()
    };
    let texts: Vec<Vec<&str>> = (0..150).map(|_| draw(5)).collect();
    let kit = recorded(texts.iter().map(|words| words.join(" ")))?;
    for _ in 0..12 {
        let (one, other, third) = (draw(2), draw(3), draw(2));
        let holds = |words: &Vec<&str>, phrase: &Vec<&str>| words.windows(phrase.len()).any(|some| some == phrase);
        let sound = |words: &Vec<&str>| holds(words, &third) && (holds(words, &one) || holds(words, &other));
        let numbered = texts.iter().enumerate().filter(|(_, words)| sound(words));
        let expected: BTreeSet<String> = numbered.map(|(number, _)| format!("r{number}")).collect();
        let query = format!("\"{}\" \"{}\" OR \"{}\"", third.join(" "), one.join(" "), other.join(" "));
        let whole = checking(&kit, &query, 1_000)?;
        let found: BTreeSet<String> = places(&whole).into_iter().map(str::to_owned).collect();
        assert_eq!((found, whole.partial.as_deref()), (expected, None), "{query}");
        for first in [0, 3, 20] {
            assert_eq!(places(&checking(&kit, &query, first)?), places(&whole), "{query}, {first} checked first");
        }
    }
    Ok(())
}

#[test]
fn a_quoted_text_is_found_in_the_headings_over_a_passage_of_any_document() -> Tested {
    let kit = Kit::new()?;
    kit.tree
        .put("a.md", "# Quiet harbour\n\nboats\n\n## Night ferry\n\nlamps\n\n# Harbour quiet\n\nnight boats ferry\n");
    kit.tree.put("b.md", "# Ferry night\n\nharbour, quiet\n");
    kit.tree.put("c.md", "# Night ferry\n\nthe quiet harbour sleeps\n");
    one_segment_of(&kit, MOST_ROWS)?;
    for first in [0, 1, 100] {
        let answer = checking(&kit, "\"quiet harbour\" \"night ferry\"", first)?;
        let mut found: Vec<&str> = answer.hits.iter().map(|hit| hit.at.as_str()).collect();
        found.sort_unstable();
        assert_eq!((found, answer.partial.as_deref()), (vec!["kit/a.md:5-8", "kit/c.md:1-3"], None), "{first}");
    }
    Ok(())
}

#[test]
fn a_text_damaged_where_every_passage_is_checked_costs_its_segment_and_is_told() -> Tested {
    let kit = recorded(["beta alpha", "alpha beta"].map(str::to_owned))?;
    let mut texts = kit.files.faults.paths();
    texts.retain(|path| path.to_string_lossy().ends_with(".text"));
    let [text] = texts.as_slice() else { return Err("one file of texts".into()) };
    let mut lost = 0;
    for place in 0..usize::try_from(kit.files.length(text)?)? {
        let files = Arc::new(kit.files.faults.restarted());
        let store = Collection::open(
            Arc::<Memory>::clone(&files),
            Arc::clone(&kit.clock),
            &PathBuf::from("store"),
            Arc::new(Alone),
        )?;
        files.faults.damage(text, place);
        let request = Request { phrase_checks: 0, ..Request::one("\"alpha beta\"", 4_000) };
        let answer = search(&kit.pool, &scopes_of(Arc::new(store)), &request, &Learned::default())?;
        let whole = (answer.hits.len(), answer.partial.as_deref()) == (1, None);
        let told = (answer.hits.len(), answer.partial) == (0, Some(format!("kit {LACKING}")));
        assert!(whole || told, "byte {place}");
        lost += usize::from(told);
    }
    assert!(lost > 0, "no damage was met");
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
            let answered = opened
                .map_err(Refusal::Store)
                .and_then(|store| search(&kit.pool, &scopes_of(store), &request, &Learned::default()));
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
    one_segment_of(&kit, 250)?;
    kit.tree.put("z-high.md", "zebra zebra zebra zebra");
    one_segment_of(&kit, 250)?;
    assert_eq!(kit.collection.snapshot().parts().len(), 2);
    let answer = kit.search("zebra", 1_000_000)?;
    assert_eq!(answer.hits.len(), 200);
    assert_eq!(answer.hits.first().map(|hit| hit.at.as_str()), Some("kit/z-high.md:1-1"));
    Ok(())
}

#[test]
fn a_quoted_phrase_is_not_named_absent_when_the_query_has_a_hit() -> Tested {
    let rest = std::iter::once("alpha beta zzz".to_owned());
    let kit = recorded((0..40).map(|number| format!("n{number} beta alpha")).chain(rest))?;
    let answer = checking(&kit, "\"alpha beta\" zzz", 20)?;
    assert_eq!((places(&answer), &answer.absent, answer.partial.as_deref()), (vec!["r40"], &Vec::new(), None));
    assert_eq!(Request::one("", 0).phrase_checks, 4_096);
    Ok(())
}

fn noted_twice(kit: &Kit) -> Result<bool, Box<dyn std::error::Error>> {
    let request = Request {
        queries: vec!["zebra stripes".to_owned(), "stripes zebra".to_owned()],
        size: 4000,
        ..Request::one("", 0)
    };
    for path in kit.files.faults.paths() {
        for place in 0..usize::try_from(kit.files.length(&path)?)? {
            let files = Arc::new(kit.files.faults.restarted());
            files.faults.damage(&path, place);
            let Ok(store) = Collection::open(files, Arc::clone(&kit.clock), &PathBuf::from("store"), Arc::new(Alone))
            else {
                continue;
            };
            let Ok(answer) = search(&kit.pool, &scopes_of(Arc::new(store)), &request, &Learned::default()) else {
                continue;
            };
            let note = answer.partial.unwrap_or_default();
            if note.contains(LACKING) {
                return Ok(note.matches(LACKING).count() == 1);
            }
        }
    }
    Ok(false)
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
