use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use sift_core::help::Alone;
use sift_core::time::Deadline;
use sift_index::collection::Collection;
use sift_sched::pool::Pool;
use sift_search::answer::{Answer, LATE, Learned, Request, Scope};
use sift_search::{Counted, search};
use sift_testkit::clock::{Still, Ticking};
use sift_testkit::kit::{Kit, NAME};
use sift_testkit::memory::Memory;

use crate::buried::buried;
use crate::hurried::{Hurried, late};

type Tested = Result<(), Box<dyn std::error::Error>>;

fn asked(kit: &Kit, queries: Vec<String>) -> Result<Answer, Box<dyn std::error::Error>> {
    let request = Request { queries, ..Request::one("", 1_000_000) };
    let deadline = Deadline::within(kit.clock.as_ref(), Duration::from_secs(30));
    Ok(search(&kit.pool, &kit.scopes(), &request, deadline, &Learned::default())?)
}

fn texts(answer: &Answer) -> Vec<&str> {
    let mut found: Vec<&str> = answer.hits.iter().map(|hit| hit.text.as_str()).collect();
    found.sort_unstable();
    found
}

#[test]
fn a_word_written_together_finds_its_parts_where_no_text_writes_it_so() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("a.md", "an XML parser");
    kit.tree.put("b.md", "the GPT 4 model");
    kit.tree.put("c.md", "nothing of the kind");
    kit.sync()?;
    for (query, whole, text) in
        [("XMLParser", "xmlparser", "an XML parser"), ("gpt4", "gpt4", "the GPT 4 model"), ("qqzz", "qqzz", "")]
    {
        let answer = kit.search(query, 4_000)?;
        assert_eq!(texts(&answer), text.lines().collect::<Vec<_>>(), "{query}");
        assert_eq!(answer.absent.iter().map(|missing| missing.word.as_str()).collect::<Vec<_>>(), [whole]);
    }
    Ok(())
}

fn letter(number: usize) -> char {
    ('a'..='z').nth(number).unwrap_or_default()
}

fn word(beginning: usize, ending: usize) -> String {
    format!("{}q{}{}", letter(beginning), letter(ending / 26), letter(ending % 26))
}

fn worded(beginnings: usize) -> Result<Kit, Box<dyn std::error::Error>> {
    let kit = Kit::new()?;
    for beginning in 0..beginnings {
        for ending in 0..70 {
            kit.tree.put(&format!("{beginning:02}/{ending:02}.txt"), &word(beginning, ending));
        }
    }
    kit.sync()?;
    Ok(kit)
}

const BOUNDED: &str = "the words that begin as asked are too many for one question: its 1280 most common were searched";

#[test]
fn the_words_given_by_their_beginning_are_bounded_for_the_whole_question_the_most_common_first() -> Tested {
    let kit = worded(21)?;
    kit.tree.put("often.txt", &format!("{0}\n\n{0} here", word(20, 5)));
    kit.sync()?;
    let beginnings =
        |count: usize| (0..count).map(|number| format!("{}q*", letter(number))).collect::<Vec<_>>().join(" ");
    let fits = asked(&kit, vec![beginnings(20)])?;
    let told = fits.partial.ok_or("the notes of each beginning")?;
    assert!(!told.contains(BOUNDED), "{told}");
    let past = asked(&kit, vec![beginnings(21)])?;
    let bounded = past.partial.ok_or("the note of the bound")?;
    assert_eq!(bounded.matches(BOUNDED).count(), 1, "{bounded}");
    let shared = asked(
        &kit,
        (0..21)
            .step_by(3)
            .map(|from| (from..from + 3).map(|number| format!("{}q*", letter(number))).collect::<Vec<_>>().join(" "))
            .collect(),
    )?;
    assert!(shared.partial.is_some_and(|note| note.contains(BOUNDED)));
    let last = format!("{}q*", letter(20));
    let crowded = asked(&kit, vec![beginnings(20), last])?;
    let found = |answer: &Answer, text: &str| answer.hits.iter().any(|hit| hit.text == text);
    assert!(found(&crowded, &word(20, 5)), "the most common word is searched though its beginning comes last");
    Ok(())
}

#[test]
fn a_note_is_given_once_for_a_question_however_many_phrasings_it_holds() -> Tested {
    let kit = worded(1)?;
    let answer = asked(&kit, vec!["aq*".to_owned(), "aq* aqaa".to_owned(), "aqab aq*".to_owned()])?;
    let note = "`aq*` matched 70 words: the 64 most common were searched";
    assert_eq!(answer.partial.as_deref(), Some(note));
    Ok(())
}

#[test]
fn a_beginning_that_many_words_share_is_looked_up_no_longer_than_the_deadline_allows() -> Tested {
    let ticking = Arc::new(Ticking::default());
    let kit = Kit::timed(Arc::<Ticking>::clone(&ticking))?;
    let words = |file: usize| (0..500).map(|number| format!("aq{file}x{number}")).collect::<Vec<_>>().join(" ");
    for file in 0..8 {
        kit.tree.put(&format!("{file}.txt"), &words(file));
    }
    kit.sync()?;
    kit.pool.close()?;
    let idle = Pool::start(0, Arc::new(Still::default()))?;
    let collection = Arc::new(Collection::open(
        Arc::<Memory>::clone(&kit.files),
        Arc::<Ticking>::clone(&ticking),
        &PathBuf::from("store"),
        Arc::new(Alone),
    )?);
    let scopes = vec![Scope { name: NAME.to_owned(), collection }];
    let request = Request::one("aq*", 4_000);
    let ask = |budget: Duration| {
        search(&idle, &scopes, &request, Deadline::within(ticking.as_ref(), budget), &Learned::default())
    };
    let whole = "`aq*` matched 4001 words: the 64 most common were searched";
    assert_eq!(ask(Duration::from_secs(10))?.partial.as_deref(), Some(whole));
    ticking.tick(Duration::from_micros(1));
    let hurried = ask(Duration::from_micros(3))?;
    assert_eq!((hurried.hits.len(), hurried.partial.as_deref()), (0, Some(LATE)));
    idle.close()?;
    Ok(())
}

fn parted() -> Result<Hurried, Box<dyn std::error::Error>> {
    Hurried::over(Arc::default(), |kit| {
        for (part, endings) in [0..25, 25..50, 50..75].into_iter().enumerate() {
            for beginning in 0..12 {
                let words: Vec<String> = endings.clone().map(|ending| word(beginning, ending)).collect();
                kit.tree.put(&format!("{part}/{beginning}.txt"), &words.join(" "));
            }
            kit.sync()?;
        }
        assert_eq!(kit.collection.snapshot().parts().len(), 5);
        Ok(())
    })
}

#[test]
fn many_beginnings_over_several_segments_are_looked_up_only_until_the_deadline() -> Tested {
    let hurried = parted()?;
    let begun = |numbers: Range<usize>| numbers.map(|number| format!("{}q*", letter(number))).collect::<Vec<_>>();
    let noted =
        |counted: &Counted| counted.answer.partial.as_deref().unwrap_or_default().matches("matched 75 words").count();
    let mut before = 0;
    for count in 1..=4 {
        let asked = [begun(0..count).join(" ")];
        let least = hurried.least(&asked, |counted| noted(counted) == count)?;
        assert!(before + 5 <= least, "{count}: {before} {least}");
        let hurriedly = hurried.within(&asked, least - 1)?.answer;
        assert_eq!((hurriedly.hits.len(), hurriedly.partial.as_deref()), (0, Some(LATE)), "{count}");
        before = least;
    }
    Ok(())
}

#[test]
fn many_words_held_nowhere_are_looked_up_only_until_the_deadline() -> Tested {
    let hurried = parted()?;
    let unknown: Vec<String> = (0..20).map(|number| format!("zz{}{}", letter(number), letter(number))).collect();
    let queries = [unknown.join(" ")];
    let least = |count: usize| hurried.least(&queries, |counted| counted.answer.absent.len() >= count);
    for count in [1, 10, 19] {
        let (before, after) = (least(count)?, least(count + 1)?);
        assert!(before.saturating_add(10) <= after, "{count}: {before} {after}");
        assert_eq!(hurried.within(&queries, before)?.answer.absent.len(), count);
    }
    Ok(())
}

#[test]
fn words_like_one_held_nowhere_are_looked_up_only_until_the_deadline() -> Tested {
    let hurried = Hurried::over(Arc::default(), |kit| {
        kit.tree.put("a.txt", "abcdefgh abcdxxgh");
        kit.sync()?;
        Ok(())
    })?;
    let taken = |query: &str| hurried.least(&[query.to_owned()], |counted| !late(counted));
    assert_eq!(taken("abcdefgq")?.checked_sub(taken("zzzzzzzz")?), Some(1));
    Ok(())
}

#[test]
fn the_words_of_a_beginning_that_removed_passages_may_hold_alone_are_looked_up_only_until_the_deadline() -> Tested {
    let hurried = Hurried::over(Arc::default(), |kit| {
        kit.tree.put("held.txt", &(0..60).map(|ending| word(0, ending)).collect::<Vec<_>>().join(" "));
        kit.tree.put("gone.txt", "gull");
        kit.tree.put("other.txt", "tern");
        buried(kit, &["gone.txt"])?;
        assert_eq!(kit.collection.snapshot().parts().iter().map(|part| part.dead.count()).sum::<u32>(), 1);
        Ok(())
    })?;
    let taken = |query: &str| hurried.least(&[query.to_owned()], |counted| !late(counted));
    assert!(taken("aq*")? >= taken("aqaa")?.saturating_add(58));
    Ok(())
}

#[test]
fn a_word_that_several_phrasings_begin_counts_once_for_the_question() -> Tested {
    let kit = worded(2)?;
    let answer = asked(&kit, vec!["aq* bq*".to_owned(); 20])?;
    let told = answer.partial.unwrap_or_default();
    assert!(told.contains("`aq*` matched 70 words") && !told.contains("too many"), "{told}");
    assert_eq!(answer.hits.len(), 128);
    Ok(())
}

#[test]
fn a_word_that_is_asked_for_and_also_begins_as_asked_weighs_once() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("one.txt", "aqaa");
    kit.tree.put("two.txt", "aqab aqab");
    kit.sync()?;
    assert_eq!(kit.found("aqaa aq*")?, ["kit/two.txt:1-1", "kit/one.txt:1-1"]);
    Ok(())
}

#[test]
fn twenty_phrasings_of_different_beginnings_are_searched_for_1280_words_together() -> Tested {
    let kit = worded(26)?;
    let begun = |number: usize| format!("{}q*", letter(number));
    let queries = (0..20).map(|number| match number {
        0..6 => format!("{} {}", begun(number), begun(number + 20)),
        _ => begun(number),
    });
    let answer = asked(&kit, queries.collect())?;
    assert_eq!(answer.hits.len(), 1_280);
    assert_eq!(answer.partial.map(|told| told.matches(BOUNDED).count()), Some(1));
    Ok(())
}
