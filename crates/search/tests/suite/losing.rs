use std::collections::BTreeSet;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use sift_core::help::Alone;
use sift_core::time::Deadline;
use sift_encode::Ranker;
use sift_index::collection::Collection;
use sift_sched::pool::Pool;
use sift_search::answer::{Answer, LATE, Learned, Offer, Refusal, Request, Scope};
use sift_search::search;
use sift_store::manifest::text_name;
use sift_testkit::clock::{Still, Ticking};
use sift_testkit::kit::{Kit, NAME};
use sift_testkit::memory::Memory;
use sift_testkit::ranker::FakeRanker;

use crate::hurried::{Hurried, late};

type Tested = Result<(), Box<dyn std::error::Error>>;

const fn named(answer: &Answer) -> usize {
    answer.hits.len().saturating_add(answer.left_out.len())
}

fn cold(files: &Arc<Memory>, ticking: &Arc<Ticking>) -> Result<Vec<Scope>, Box<dyn std::error::Error>> {
    let collection = Collection::open(
        Arc::<Memory>::clone(files),
        Arc::<Ticking>::clone(ticking),
        &PathBuf::from("store"),
        Arc::new(Alone),
    )?;
    Ok(vec![Scope { name: NAME.to_owned(), collection: Arc::new(collection) }])
}

fn emptied(found: &[usize]) -> Vec<usize> {
    let first = found.iter().position(|count| *count > 0).unwrap_or(0);
    (first..found.len()).filter(|budget| found.get(*budget) == Some(&0)).collect()
}

#[test]
fn an_answer_is_not_lost_to_a_second_attempt_that_runs_out_of_time() -> Tested {
    let ticking = Arc::new(Ticking::default());
    let kit = Kit::timed(Arc::<Ticking>::clone(&ticking))?;
    kit.tree.put("whole.md", "zebra stripes");
    kit.sync()?;
    kit.tree.put("hurt.md", "zebra herds");
    kit.sync()?;
    let hurt = kit.collection.snapshot().manifest().segments.last().map(|segment| segment.id).ok_or("a segment")?;
    kit.pool.close()?;
    let idle = Pool::start(0, Arc::<Ticking>::clone(&ticking))?;
    ticking.tick(Duration::from_micros(1));
    let mut found = Vec::new();
    for budget in 0..400 {
        let files = Arc::new(kit.files.faults.restarted());
        let scopes = cold(&files, &ticking)?;
        files.faults.damage(&Path::new("store").join(text_name(hurt)), 30);
        let deadline = Deadline::within(ticking.as_ref(), Duration::from_micros(budget));
        let answer = search(&idle, &scopes, &Request::one("zebra", 4_000), deadline, &Learned::default())?;
        found.push(named(&answer));
    }
    idle.close()?;
    assert_eq!(emptied(&found), Vec::<usize>::new());
    Ok(())
}

#[test]
fn a_phrasing_whose_hits_are_read_in_time_keeps_them_though_others_are_late() -> Tested {
    let ticking = Arc::new(Ticking::default());
    let kit = Kit::timed(Arc::<Ticking>::clone(&ticking))?;
    let boats = |number: usize| format!("ferry{number}");
    kit.tree.put("a.md", "zebra stripes");
    kit.sync()?;
    for number in 0..8 {
        kit.tree.put(&format!("b{number}.md"), &boats(number));
        kit.sync()?;
    }
    let files = Arc::clone(&kit.files);
    kit.pool.close()?;
    let idle = Pool::start(0, Arc::new(Still::default()))?;
    let queries: Vec<String> = std::iter::once("zebra".to_owned()).chain((0..8).map(boats)).collect();
    let request = Request { queries, ..Request::one("zebra", 4_000) };
    ticking.tick(Duration::from_micros(1));
    let mut found = Vec::new();
    for budget in 0..400 {
        let scopes = cold(&files, &ticking)?;
        let ample = Deadline::within(ticking.as_ref(), Duration::from_secs(5));
        assert_eq!(named(&search(&idle, &scopes, &Request::one("zebra", 4_000), ample, &Learned::default())?), 1);
        let deadline = Deadline::within(ticking.as_ref(), Duration::from_micros(budget));
        let answer = search(&idle, &scopes, &request, deadline, &Learned::default())?;
        found.push(named(&answer));
    }
    idle.close()?;
    assert_eq!((found.first(), found.last()), (Some(&0), Some(&9)));
    assert_eq!(emptied(&found), Vec::<usize>::new());
    Ok(())
}

struct Held {
    kit: Kit,
    ticking: Arc<Ticking>,
    idle: Pool,
}

fn held(count: usize) -> Result<Held, Box<dyn std::error::Error>> {
    let ticking = Arc::new(Ticking::default());
    let kit = Kit::timed(Arc::<Ticking>::clone(&ticking))?;
    for number in 0..count {
        kit.tree.put(&format!("{number:03}.md"), &format!("zebra word{number} stripes{number}"));
    }
    kit.sync()?;
    kit.pool.close()?;
    ticking.tick(Duration::from_micros(1));
    Ok(Held { kit, ticking, idle: Pool::start(0, Arc::new(Still::default()))? })
}

#[test]
fn a_ranking_whose_passages_are_read_too_late_is_left_out_and_said_to_be() -> Tested {
    let Held { kit, ticking, idle } = held(3)?;
    let mut said = BTreeSet::new();
    for budget in 0..200 {
        let ranker: Arc<dyn Ranker> = Arc::new(FakeRanker::new("rank"));
        let learned = Learned { meaning: Offer::Off, ranking: Offer::Ready(ranker) };
        let scopes = cold(&kit.files, &ticking)?;
        let deadline = Deadline::within(ticking.as_ref(), Duration::from_micros(budget));
        said.extend(search(&idle, &scopes, &Request::one("zebra", 4_000), deadline, &learned)?.partial);
    }
    idle.close()?;
    assert_eq!(
        said.into_iter().collect::<Vec<_>>(),
        [format!("ranking was left out: {LATE}; {LATE}"), LATE.to_owned()]
    );
    Ok(())
}

fn said(numbers: Range<usize>, word: impl Fn(usize) -> String) -> String {
    numbers.map(word).collect::<Vec<_>>().join(" ")
}

fn zebras(count: usize) -> Result<Hurried, Box<dyn std::error::Error>> {
    Hurried::over(Arc::default(), |kit| {
        for number in 0..count {
            kit.tree.put(&format!("{number:03}.md"), &format!("zebra word{number} stripes{number}"));
        }
        kit.sync()?;
        Ok(())
    })
}

fn in_vain() -> Vec<String> {
    let phrase = |number: usize| format!("\"stripes{number} word{number}\"");
    [0..20, 20..40, 40..60].into_iter().map(|some| said(some, phrase)).collect()
}

fn many_words() -> Vec<String> {
    vec![format!("wor* {}", said(0..60, |number| format!("stripes{number}")))]
}

#[test]
fn an_answer_to_many_words_or_phrases_that_is_cut_short_says_so() -> Tested {
    let hurried = zebras(70)?;
    for queries in [in_vain(), many_words()] {
        let whole = hurried.within(&queries, 30_000_000)?.answer;
        for budget in (0..1_200).step_by(75) {
            let answer = hurried.within(&queries, budget)?.answer;
            let missed = answer.hits.len() < whole.hits.len() || answer.absent.len() < whole.absent.len();
            assert!(answer.partial.is_some() || !missed, "budget {budget}");
            assert!(answer.absent.iter().all(|absent| whole.absent.contains(absent)), "budget {budget}");
        }
    }
    Ok(())
}

#[test]
fn phrases_held_nowhere_are_looked_for_by_twenties_only_until_the_deadline() -> Tested {
    let (hurried, queries) = (zebras(60)?, in_vain());
    let bytes = |absent: usize| -> Result<u64, Refusal> {
        let least = hurried.least(&queries, |counted| counted.answer.absent.len() >= absent)?;
        Ok(hurried.within(&queries, least)?.counts.bytes)
    };
    let read = [bytes(20)?, bytes(40)?, bytes(60)?];
    let first = hurried.within(&queries.iter().take(1).cloned().collect::<Vec<_>>(), 30_000_000)?.counts.bytes;
    assert!(read.is_sorted_by(|one, next| one.saturating_add(first / 4) < *next), "{read:?} {first}");
    Ok(())
}

const BYTES_OF_A_LIST: u64 = 3;

fn bird(number: u8) -> String {
    let letter = |place: u8| char::from(b'a'.saturating_add(place));
    format!("gull{}{}", letter(number / 26), letter(number % 26))
}

fn birds(numbers: Range<u8>) -> String {
    numbers.map(bird).collect::<Vec<_>>().join(" ")
}

fn flock() -> Result<Hurried, Box<dyn std::error::Error>> {
    Hurried::over(Arc::default(), |kit| {
        kit.tree.put("a.md", &birds(0..120));
        kit.sync()?;
        assert_eq!(kit.collection.snapshot().parts().len(), 1);
        Ok(())
    })
}

#[test]
fn the_lists_of_many_words_are_opened_by_sixty_fours_only_until_the_deadline() -> Tested {
    let (hurried, queries) = (flock()?, [format!("gull* {}", birds(80..120))]);
    let mut opened = vec![hurried.within(&queries, 0)?.counts];
    while let Some(last) = opened.last().filter(|counts| counts.scored == 0) {
        let least = hurried.least(&queries, |counted| counted.counts.bytes > last.bytes)?;
        opened.push(hurried.within(&queries, least)?.counts);
    }
    let unscored: Vec<u64> = opened.iter().filter(|counts| counts.scored == 0).map(|counts| counts.bytes).collect();
    assert_eq!(unscored, [0, 40, 64, 104].map(|lists| lists * BYTES_OF_A_LIST));
    Ok(())
}

#[test]
fn the_words_of_a_long_phrase_are_narrowed_down_only_until_the_deadline() -> Tested {
    let hurried = flock()?;
    let taken = |query: String| hurried.least(&[query], |counted| !late(counted));
    let short = taken(format!("\"{}\" {}", birds(0..2), birds(2..40)))?;
    let long = taken(format!("\"{}\"", birds(0..40)))?;
    assert_eq!(long.checked_sub(short), Some(38));
    Ok(())
}
