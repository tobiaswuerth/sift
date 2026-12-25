use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;

use sift_convert::Converter;
use sift_core::time::{Clock, Deadline};
use sift_index::collection::Collection;
use sift_store::clock::SystemClock;
use sift_store::failure::Failure;
use sift_sync::source::Source;
use sift_sync::{Heard, Plan, ROOMS, watched};
use sift_testkit::clock::until;
use sift_testkit::converter::ConverterFake;
use sift_testkit::gated::Gated;
use sift_testkit::kit::Kit;

use crate::lossless::lines;
use crate::rig::Rig;
use crate::support::{plan, tag};

type Tested = Result<(), Box<dyn std::error::Error>>;

const LIMIT: Duration = Duration::from_secs(4);
const LATE: &str = "docs/late.jsonl";
const OLD: &str = "docs/old.jsonl";
const OTHER: &str = "docs/other.jsonl";
const MOVED: &str = "basalt moved";
const STAYS: &str = "slate stays";
const LARGE: usize = 80;
const MOST_ROUNDS: usize = 20;
const BEFORE: usize = 15;
const CONVERTING: &str = "convert";

struct Seen {
    segments: usize,
    rounds: usize,
}

fn text(number: usize) -> String {
    format!("ferry {} cargo", tag(number))
}

fn dead(collection: &Collection) -> u32 {
    collection.snapshot().parts().iter().map(|part| part.dead.count()).sum()
}

fn await_in_time(met: impl Fn() -> bool) {
    let clock = SystemClock::default();
    let deadline = Deadline::within(&clock, LIMIT);
    until(|| met() || deadline.passed(&clock));
}

fn segments_due_twice() -> Result<Arc<Rig>, Box<dyn std::error::Error>> {
    let rig = Rig::staffed(4)?;
    rig.tree.put(OLD, &lines(&[MOVED]));
    rig.tree.put(OTHER, &lines(&["tuff other"]));
    rig.tree.put("docs/stay.jsonl", &lines(&[STAYS]));
    for number in 3..70 {
        rig.tree.put(&format!("docs/d{number:03}.txt"), &text(number));
    }
    rig.sync(10)?;
    rig.craft(&(70..78).map(text).collect::<Vec<String>>())?;
    for large in 0..7 {
        rig.craft(&(0..LARGE).map(|row| format!("granite {large} {row}")).collect::<Vec<String>>())?;
    }
    assert_eq!((rig.collection.snapshot().parts().len(), dead(&rig.collection)), (BEFORE, 0));
    Ok(rig)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LateFile {
    ClaimsFirst,
    ComesLast,
}

fn converted(heard: &Heard) -> u64 {
    let Heard::Stages(stages) = heard else { return 0 };
    stages.iter().filter(|stage| stage.name == CONVERTING).map(|stage| stage.tally.units).sum()
}

fn left_while_a_moved_text_waits(
    rig: &Rig,
    buried: &str,
    late: LateFile,
    enough: fn(&Seen) -> bool,
) -> Result<usize, Failure> {
    let fake = Arc::new(ConverterFake::new());
    fake.supporting("aa", "alpha", 1);
    fake.hold();
    rig.tree.put("docs/zz.aa", "the bytes of an archive");
    rig.tree.put(LATE, &lines(&[MOVED, "marl new"]));
    let arriving = Arc::new(Gated::holding(Arc::clone(&rig.tree), LATE));
    if late == LateFile::ClaimsFirst {
        arriving.open();
    }
    let source = Arc::new(Gated::over(Arc::<Gated>::clone(&arriving), buried));
    let claimed = Arc::new(AtomicU64::new(0));
    let (gate, collection, seen) = (Arc::clone(&source), Arc::clone(&rig.collection), Arc::clone(&claimed));
    let merging = move || {
        await_in_time(|| late == LateFile::ComesLast || seen.load(Ordering::SeqCst) > 0);
        gate.open();
        await_in_time(|| dead(&collection) == 1);
        Ok(())
    };
    rig.files.arm(".lex", 0, Box::new(merging));
    let rounds = AtomicUsize::new(0);
    let hear = |heard| {
        claimed.fetch_max(converted(&heard), Ordering::SeqCst);
        rounds.fetch_add(1, Ordering::SeqCst);
    };
    let converter: Option<Arc<dyn Converter>> = Some(Arc::<ConverterFake>::clone(&fake));
    let planned = Plan { rooms: ROOMS, converter, ..plan(10, Duration::from_millis(1)) };
    let segments = || rig.collection.snapshot().parts().len();
    std::thread::scope(|scope| {
        let gated: Arc<dyn Source> = source;
        let running = scope.spawn(|| watched(&rig.pool, &rig.collection, gated, planned, &hear));
        await_in_time(|| segments() < BEFORE);
        let begun = rounds.load(Ordering::SeqCst);
        await_in_time(|| {
            enough(&Seen { segments: segments(), rounds: rounds.load(Ordering::SeqCst).saturating_sub(begun) })
        });
        let left = segments();
        arriving.open();
        fake.release();
        running.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic))?;
        Ok(left)
    })
}

fn found(rig: &Rig, word: &str) -> Result<Vec<String>, Box<dyn std::error::Error>> {
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::default());
    Ok(Kit::over(Arc::new(rig.files.inner.faults.restarted()), Arc::clone(&rig.tree), clock)?.found(word)?)
}

#[test]
fn a_moved_text_that_died_while_its_segment_was_merged_is_not_dropped_by_the_next_merge() -> Tested {
    let rig = segments_due_twice()?;
    rig.tree.put(OLD, &lines(&[STAYS]));
    let left = left_while_a_moved_text_waits(&rig, OLD, LateFile::ClaimsFirst, |seen| {
        seen.segments == 1 || seen.rounds > MOST_ROUNDS
    })?;
    assert_eq!((left, found(&rig, "basalt")?), (8, vec!["kit/docs/late.jsonl#1:1-1".to_owned()]));
    assert_eq!(found(&rig, "marl")?, ["kit/docs/late.jsonl#2:1-1"]);
    Ok(())
}

#[test]
fn a_moved_text_that_a_merge_dropped_before_its_new_file_was_read_is_written_anew() -> Tested {
    let rig = segments_due_twice()?;
    rig.tree.put(OLD, &lines(&[STAYS]));
    let left = left_while_a_moved_text_waits(&rig, OLD, LateFile::ComesLast, |seen| seen.segments == 1)?;
    assert_eq!((left, found(&rig, "basalt")?), (1, vec!["kit/docs/late.jsonl#1:1-1".to_owned()]));
    assert_eq!(found(&rig, "marl")?, ["kit/docs/late.jsonl#2:1-1"]);
    Ok(())
}

#[test]
fn a_text_that_died_unclaimed_keeps_no_segment_from_the_next_merge_though_another_text_is_claimed() -> Tested {
    let rig = segments_due_twice()?;
    rig.tree.put(OTHER, &lines(&[STAYS]));
    let left = left_while_a_moved_text_waits(&rig, OTHER, LateFile::ClaimsFirst, |seen| seen.segments == 1)?;
    assert_eq!((left, found(&rig, "basalt")?), (1, vec!["kit/docs/late.jsonl#1:1-1".to_owned()]));
    assert_eq!(found(&rig, "tuff")?, Vec::<String>::new());
    Ok(())
}
