use std::sync::Arc;
use std::time::Duration;

use sift_encode::Encoder;
use sift_index::scan::covered;
use sift_sync::merge::{Limits, due};
use sift_testkit::encoder::{Fake, Manner};
use sift_testkit::kit::Kit;
use sift_testkit::meaning::{encode, meant};
use sift_testkit::memory::Memory;

use crate::support::{plan, put, rows, run, sized, tag, vectors, without_room};

type Tested = Result<(), Box<dyn std::error::Error>>;

const EVERY: Duration = Duration::from_secs(60);
const SHARES: usize = 4;
const ROWS: usize = 10;
const DOCUMENTS: usize = 70;
const ADDED: usize = 10;
const LIVE: usize = 76;
const DEAD: [usize; 4] = [0, 1, 10, 20];
const NEW: usize = 10;
const WORDS: [&str; 5] = ["ferry", "cargo", "qf", "missing", "foxtrot"];
const NAMES: [&str; 10] = ["alpha", "bravo", "charlie", "delta", "echo", "foxtrot", "golf", "hotel", "india", "juliet"];

#[derive(Debug, PartialEq, Eq)]
struct Seen {
    hits: Vec<String>,
    left_out: Vec<String>,
    absent: Vec<String>,
    more: u64,
}

fn encoder() -> Arc<dyn Encoder> {
    Arc::new(Fake::with("model", Manner::aliased(&[["boat", "ferry"]])))
}

fn prepared(encoder: &Arc<dyn Encoder>) -> Result<Kit, Box<dyn std::error::Error>> {
    let kit = Kit::new()?;
    put(&kit, 0, DOCUMENTS);
    sized(&kit, ROWS)?;
    encode(&kit, encoder, EVERY)?;
    for number in DEAD {
        kit.tree.remove(&format!("docs/d{number:03}.txt"));
    }
    sized(&kit, ROWS)?;
    put(&kit, DOCUMENTS, ADDED);
    sized(&kit, ROWS)?;
    let crowded = without_room(&kit)?;
    encode(&crowded, encoder, EVERY)?;
    cold(&kit, &crowded.files)
}

fn arrived(kit: &Kit) {
    for (number, name) in NAMES.into_iter().enumerate() {
        kit.tree.put(&format!("docs/e{number:03}.txt"), &format!("arrived granite {name}"));
    }
}

fn old_paths() -> Vec<String> {
    (0..DOCUMENTS.saturating_add(ADDED))
        .filter(|number| !DEAD.contains(number))
        .map(|number| format!("kit/docs/d{number:03}.txt:1-1"))
        .collect()
}

fn new_paths() -> Vec<String> {
    (0..NEW).map(|number| format!("kit/docs/e{number:03}.txt:1-1")).collect()
}

fn answer(kit: &Kit, query: &str, encoder: Option<&Arc<dyn Encoder>>) -> Result<Seen, Box<dyn std::error::Error>> {
    let answer = match encoder {
        Some(encoder) => meant(kit, query, 100_000, Some(encoder))?,
        None => kit.search(query, 100_000)?,
    };
    let hits =
        answer.hits.iter().map(|hit| format!("{}|{}|{}|{:?}", hit.at, hit.under, hit.text, hit.copies)).collect();
    let absent = answer.absent.iter().map(|missing| format!("{}|{:?}", missing.word, missing.nearest)).collect();
    Ok(Seen { hits, left_out: answer.left_out, absent, more: answer.more })
}

fn answers(kit: &Kit, encoder: &Arc<dyn Encoder>) -> Result<Vec<Seen>, Box<dyn std::error::Error>> {
    let mut answers: Vec<Seen> = Vec::new();
    for query in WORDS {
        answers.push(answer(kit, query, None)?);
    }
    answers.push(answer(kit, "boat", Some(encoder))?);
    Ok(answers)
}

fn cold(kit: &Kit, files: &Arc<Memory>) -> Result<Kit, Box<dyn std::error::Error>> {
    kit.again(&Arc::new(files.faults.restarted()))
}

fn finished_merge(kit: &Kit, encoder: &Arc<dyn Encoder>, after: &[Seen]) -> Tested {
    let due = due(&kit.collection.snapshot(), &|_| false, Limits::default());
    assert_eq!(due.map(|fold| fold.segments().len()), None);
    assert_eq!(kit.collection.snapshot().parts().len(), 1);
    assert_eq!(kit.collection.snapshot().manifest().documents, u64::try_from(LIVE)?);
    assert_eq!((rows(kit), vectors(kit)), (u32::try_from(LIVE)?, u32::try_from(LIVE)?));
    let dead: Vec<u32> = kit.collection.snapshot().parts().iter().map(|part| part.dead.count()).collect();
    assert_eq!(dead, [0]);
    let mut found = kit.found("ferry")?;
    found.sort();
    assert_eq!(found, old_paths());
    assert_eq!(kit.found(&tag(0))?, Vec::<String>::new());
    assert_eq!(kit.found(&tag(5))?, ["kit/docs/d005.txt:1-1"]);
    assert_eq!(answers(kit, encoder)?, after);
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Reached {
    Always,
    NotInEveryRun,
}

fn crashed_sync(kit: &Kit, crash: u64, every: Duration, reached: Reached) -> Result<Kit, Box<dyn std::error::Error>> {
    let files = Arc::new(kit.files.faults.restarted());
    let dying = kit.again(&files)?;
    files.faults.crash_at(files.faults.changes().saturating_add(crash));
    let ended = run(&dying, plan(ROWS, every));
    if reached == Reached::NotInEveryRun && !files.faults.crashed() {
        let report = ended?;
        assert_eq!((report.added, report.changed, report.failures), (u64::try_from(NEW)?, 0, 0), "crash {crash}");
    } else {
        assert!(files.faults.crashed(), "crash {crash}");
        let failed = ended.err().map_or_else(String::new, |failure| failure.to_string());
        assert!(failed.ends_with("the process crashed"), "crash {crash}: {failed}");
    }
    drop(dying);
    kit.again(&Arc::new(files.faults.restarted()))
}

fn base_round(kit: &Kit, encoder: &Arc<dyn Encoder>, crash: u64, before: &[Seen], after: &[Seen]) -> Tested {
    let opened = crashed_sync(kit, crash, EVERY, Reached::Always)?;
    let seen = answers(&opened, encoder)?;
    assert!(seen == before || seen == after, "crash {crash}: {seen:?}");
    opened.sync()?;
    finished_merge(&opened, encoder, after)
}

fn assert_merge_killed_at_every_fourth_write(first: u64) -> Tested {
    let encoder = encoder();
    let kit = prepared(&encoder)?;
    let due = due(&kit.collection.snapshot(), &|_| false, Limits::default());
    assert_eq!(due.map(|fold| fold.segments().len()), Some(8));
    let before = cold(&kit, &kit.files)?;
    assert_eq!(before.collection.snapshot().parts().len(), 8);
    let before_seen = answers(&before, &encoder)?;
    let clean = Arc::new(kit.files.faults.restarted());
    let probe = kit.again(&clean)?;
    let begin = clean.faults.changes();
    let report = probe.sync()?;
    assert_eq!((report.added, report.changed, report.failures), (0, 0, 0));
    let changes = clean.faults.changes().saturating_sub(begin);
    assert!(changes > 30, "only {changes} writes were killed");
    let after = cold(&kit, &clean)?;
    let after_seen = answers(&after, &encoder)?;
    for crash in (first..changes).step_by(SHARES) {
        base_round(&kit, &encoder, crash, &before_seen, &after_seen)?;
    }
    Ok(())
}

#[test]
fn a_merge_killed_at_every_fourth_write_from_the_first_leaves_the_last_or_next_state_and_a_sync_completes_it() -> Tested
{
    assert_merge_killed_at_every_fourth_write(0)
}

#[test]
fn a_merge_killed_at_every_fourth_write_from_the_second_leaves_the_last_or_next_state_and_a_sync_completes_it() -> Tested
{
    assert_merge_killed_at_every_fourth_write(1)
}

#[test]
fn a_merge_killed_at_every_fourth_write_from_the_third_leaves_the_last_or_next_state_and_a_sync_completes_it() -> Tested
{
    assert_merge_killed_at_every_fourth_write(2)
}

#[test]
fn a_merge_killed_at_every_fourth_write_from_the_fourth_leaves_the_last_or_next_state_and_a_sync_completes_it() -> Tested
{
    assert_merge_killed_at_every_fourth_write(3)
}

fn finished_during(kit: &Kit, encoder: &Arc<dyn Encoder>, after: &[Seen]) -> Tested {
    let snapshot = kit.collection.snapshot();
    assert_eq!(snapshot.parts().len(), 2);
    assert_eq!(snapshot.manifest().documents, u64::try_from(LIVE + NEW)?);
    let merged = snapshot.parts().iter().find(|part| !part.vectors.is_empty()).ok_or("the merged segment")?;
    let held = (merged.opened.rows.count(), covered(&merged.vectors), merged.dead.count());
    assert_eq!(held, (u32::try_from(LIVE)?, u32::try_from(LIVE)?, 0));
    let fresh = snapshot.parts().iter().find(|part| part.vectors.is_empty()).ok_or("the new segment")?;
    assert_eq!((fresh.opened.rows.count(), fresh.dead.count()), (u32::try_from(NEW)?, 0));
    assert_eq!(vectors(kit), u32::try_from(LIVE)?);
    let mut found = kit.found("ferry")?;
    found.sort();
    assert_eq!(found, old_paths());
    let mut new_found = kit.found("arrived")?;
    new_found.sort();
    assert_eq!(new_found, new_paths());
    assert_eq!(answers(kit, encoder)?, after);
    Ok(())
}

struct Published {
    before: Vec<Seen>,
    merged: Vec<Seen>,
    arrived: Vec<Seen>,
    after: Vec<Seen>,
    writes: u64,
}

fn extended_round(kit: &Kit, encoder: &Arc<dyn Encoder>, crash: u64, published: &Published) -> Tested {
    let reached = if crash.saturating_add(1) == published.writes { Reached::NotInEveryRun } else { Reached::Always };
    let opened = crashed_sync(kit, crash, Duration::ZERO, reached)?;
    let seen = answers(&opened, encoder)?;
    let states = [&published.before, &published.merged, &published.arrived, &published.after];
    assert!(states.contains(&&seen), "crash {crash}: {seen:?}");
    run(&opened, plan(ROWS, Duration::ZERO))?;
    finished_during(&opened, encoder, &published.after)
}

fn assert_merge_during_a_sync_killed_at_every_fourth_write(first: u64) -> Tested {
    let encoder = encoder();
    let kit = prepared(&encoder)?;
    let merging = cold(&kit, &kit.files)?;
    run(&merging, plan(ROWS, Duration::ZERO))?;
    assert_eq!(merging.collection.snapshot().parts().len(), 1);
    let merged = answers(&merging, &encoder)?;
    arrived(&kit);
    let before = answers(&cold(&kit, &kit.files)?, &encoder)?;
    let arriving = without_room(&kit)?;
    run(&arriving, plan(ROWS, Duration::ZERO))?;
    assert_eq!(arriving.collection.snapshot().parts().len(), 9);
    let arrived = answers(&arriving, &encoder)?;
    let clean = Arc::new(kit.files.faults.restarted());
    let probe = kit.again(&clean)?;
    let begin = clean.faults.changes();
    let report = run(&probe, plan(ROWS, Duration::ZERO))?;
    assert_eq!((report.added, report.changed, report.failures), (u64::try_from(NEW)?, 0, 0));
    let changes = clean.faults.changes().saturating_sub(begin);
    assert!(changes > 30, "only {changes} writes were killed");
    let after = answers(&cold(&kit, &clean)?, &encoder)?;
    assert_ne!(before, after);
    let published = Published { before, merged, arrived, after, writes: changes };
    for crash in (first..changes).step_by(SHARES) {
        extended_round(&kit, &encoder, crash, &published)?;
    }
    Ok(())
}

#[test]
fn a_merge_during_a_sync_with_new_documents_killed_at_every_fourth_write_from_the_first_leaves_a_state_the_sync_publishes()
-> Tested {
    assert_merge_during_a_sync_killed_at_every_fourth_write(0)
}

#[test]
fn a_merge_during_a_sync_with_new_documents_killed_at_every_fourth_write_from_the_second_leaves_a_state_the_sync_publishes()
-> Tested {
    assert_merge_during_a_sync_killed_at_every_fourth_write(1)
}

#[test]
fn a_merge_during_a_sync_with_new_documents_killed_at_every_fourth_write_from_the_third_leaves_a_state_the_sync_publishes()
-> Tested {
    assert_merge_during_a_sync_killed_at_every_fourth_write(2)
}

#[test]
fn a_merge_during_a_sync_with_new_documents_killed_at_every_fourth_write_from_the_fourth_leaves_a_state_the_sync_publishes()
-> Tested {
    assert_merge_during_a_sync_killed_at_every_fourth_write(3)
}
