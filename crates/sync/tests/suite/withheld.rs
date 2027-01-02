use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use sift_encode::Encoder;
use sift_store::failure::Failure;
use sift_store::manifest::{Attached, Segment};
use sift_sync::lent::{CalledBack, Lent};
use sift_sync::numberless::{Numberless, PIECES_A_SEGMENT};
use sift_sync::report::RecallCause;
use sift_sync::source::Source;
use sift_sync::{Plan, Report, sync};
use sift_testkit::clock::until;
use sift_testkit::encoder::{Fake, Manner, times};
use sift_testkit::gated::Gated;
use sift_testkit::kit::Kit;
use sift_testkit::meaning::meant;
use sift_testkit::memory::Faults;
use sift_testkit::seeded::Seeded;

use crate::numberless::{blank_rows, put_void};
use crate::support::{plan, put, rows, vectors};

type Tested = Result<(), Box<dyn std::error::Error>>;

const EVERY: Duration = Duration::from_millis(1);
const HELD: &str = "held.txt";
const GONE: &str = "the test took its model back";
const SIZE: usize = 100_000;
const QUARTERS: usize = 4;

pub(crate) struct Lending {
    encoder: Arc<dyn Encoder>,
    recalled: OnceLock<String>,
}

impl Lending {
    pub(crate) fn whole() -> Arc<Self> {
        let aliases = Manner::aliased(&[["freight", "cargo"]]).aliases;
        let fake = Fake::with("m", Manner { aliases, numberless: Some("void".to_owned()), ..Manner::default() });
        Self::of(Arc::new(fake))
    }

    pub(crate) fn of(encoder: Arc<dyn Encoder>) -> Arc<Self> {
        Arc::new(Self { encoder, recalled: OnceLock::new() })
    }
}

fn lent(lending: &Arc<Lending>) -> Lent<dyn Encoder> {
    let asked = Arc::clone(lending);
    let recalled = move || asked.recalled.get().cloned().map(|said| CalledBack { cause: RecallCause::Yielded, said });
    Lent { model: Arc::clone(&lending.encoder), recall: Arc::new(recalled) }
}

pub(crate) fn lent_to(kit: &Kit, lending: &Arc<Lending>, source: Arc<dyn Source>) -> Result<Report, Failure> {
    sync(&kit.pool, &kit.collection, source, Plan { encoder: Some(lent(lending)), ..plan(3, EVERY) })
}

pub(crate) fn synced(kit: &Kit) -> Result<Report, Failure> {
    lent_to(kit, &Lending::whole(), Arc::<sift_testkit::tree::Tree>::clone(&kit.tree))
}

pub(crate) fn unnamed(kit: &Kit) -> Vec<PathBuf> {
    let named = kit.collection.snapshot().manifest().names();
    let named: Vec<PathBuf> = named.iter().map(|name| kit.collection.folder().join(name)).collect();
    let vectors = |path: &PathBuf| {
        path.starts_with(kit.collection.folder().join("seg")) && path.to_string_lossy().contains(".vec-")
    };
    kit.files.faults.paths().into_iter().filter(|path| vectors(path) && !named.contains(path)).collect()
}

pub(crate) fn leaked(kit: &Kit) -> Result<Vec<PathBuf>, Failure> {
    kit.collection.files().sweep()?;
    Ok(unnamed(kit))
}

pub(crate) struct Amid<T> {
    pub(crate) ended: Result<Report, Failure>,
    pub(crate) seen: T,
}

struct Opening<'a> {
    gated: &'a Gated,
}

impl Drop for Opening<'_> {
    fn drop(&mut self) {
        self.gated.open();
    }
}

pub(crate) fn amid<T>(
    kit: &Kit,
    lending: &Arc<Lending>,
    reached: impl Fn() -> bool,
    act: impl FnOnce() -> T,
) -> Amid<T> {
    kit.tree.put(HELD, "a last cargo");
    let gated = Arc::new(Gated::holding(Arc::clone(&kit.tree), HELD));
    let source: Arc<dyn Source> = Arc::<Gated>::clone(&gated);
    std::thread::scope(|scope| {
        let running = scope.spawn(|| lent_to(kit, lending, source));
        let opening = Opening { gated: &gated };
        until(reached);
        let seen = act();
        drop(opening);
        Amid { ended: running.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic)), seen }
    })
}

struct Seen {
    blank: usize,
    found: usize,
    covered: u32,
}

struct Midway {
    ended: Result<Report, Failure>,
    seen: Seen,
}

fn midway(kit: &Kit, lending: &Arc<Lending>, ending: impl Fn()) -> Result<Midway, Box<dyn std::error::Error>> {
    put(kit, 0, 8);
    put_void(kit, 1);
    let look = || -> Result<Seen, Box<dyn std::error::Error>> {
        let blank = blank_rows(kit)?;
        let (mut found, mut covered) = (0, 0);
        while covered < vectors(kit) {
            let now = vectors(kit);
            let between = usize::try_from(covered)?..=usize::try_from(now)?;
            assert!(between.contains(&found), "a search found {found} rows while {between:?} had vectors");
            covered = now;
            found = meant(kit, "freight", SIZE, Some(&lending.encoder))?.hits.len();
        }
        ending();
        Ok(Seen { blank, found, covered })
    };
    let Amid { ended, seen } = amid(kit, lending, || !unnamed(kit).is_empty() && vectors(kit) >= 6, look);
    Ok(Midway { ended, seen: seen? })
}

#[test]
fn no_search_sees_a_row_from_the_first_passage_without_a_vector_on_until_the_sync_has_ended_well() -> Tested {
    let kit = Kit::new()?;
    let lending = Lending::whole();
    let Midway { ended, seen: Seen { blank, found, covered } } = midway(&kit, &lending, || {})?;
    let report = ended?;
    assert_eq!((blank, found), (0, usize::try_from(covered)?));
    assert!(covered < 9, "{covered}");
    assert_eq!((report.meaning, report.encoded, report.numberless), (None, 10, 1));
    assert_eq!((vectors(&kit), rows(&kit), blank_rows(&kit)?), (10, 10, 1));
    assert_eq!(leaked(&kit)?, Vec::<PathBuf>::new());
    assert_eq!(meant(&kit, "freight", SIZE, Some(&lending.encoder))?.hits.len(), 9);
    Ok(())
}

#[test]
fn a_sync_whose_encoding_stops_on_a_fault_leaves_no_passage_out_and_the_next_one_meets_them_again() -> Tested {
    let kit = Kit::new()?;
    let lending = Lending::whole();
    let recall = || drop(lending.recalled.set(GONE.to_owned()));
    let Midway { ended, .. } = midway(&kit, &lending, recall)?;
    assert_eq!(ended?.meaning.as_deref(), Some(GONE));
    assert_eq!((blank_rows(&kit)?, leaked(&kit)?), (0, Vec::new()));
    let next = synced(&kit)?;
    assert_eq!((next.meaning, next.numberless), (None, 1));
    assert_eq!((vectors(&kit), blank_rows(&kit)?), (10, 1));
    Ok(())
}

fn assert_whole_after(first: u64, break_at: fn(&Faults, u64)) -> Tested {
    let kit = Kit::new()?;
    put(&kit, 0, 4);
    put_void(&kit, 2);
    kit.sync()?;
    let whole = kit.again(&Arc::new(kit.files.faults.restarted()))?;
    synced(&whole)?;
    let changes = whole.files.faults.changes();
    assert!(changes > 8, "{changes}");
    for broken in (first..changes).step_by(QUARTERS) {
        let breaking = kit.again(&Arc::new(kit.files.faults.restarted()))?;
        break_at(&breaking.files.faults, broken);
        drop(synced(&breaking));
        let after = kit.again(&Arc::new(breaking.files.faults.restarted()))?;
        assert_eq!(after.collection.snapshot().damaged(), [], "at {broken}");
        let blank = blank_rows(&after)?;
        assert!(blank == 0 || blank == 2, "at {broken}: {blank}");
        assert_eq!(leaked(&after)?, Vec::<PathBuf>::new(), "at {broken}");
        synced(&after)?;
        assert_eq!((vectors(&after), blank_rows(&after)?), (6, 2), "at {broken}");
    }
    Ok(())
}

#[test]
fn a_sync_killed_at_every_fourth_write_from_the_first_leaves_all_passages_without_a_vector_out_or_none() -> Tested {
    assert_whole_after(0, Faults::crash_at)
}

#[test]
fn a_sync_killed_at_every_fourth_write_from_the_second_leaves_all_passages_without_a_vector_out_or_none() -> Tested {
    assert_whole_after(1, Faults::crash_at)
}

#[test]
fn a_sync_killed_at_every_fourth_write_from_the_third_leaves_all_passages_without_a_vector_out_or_none() -> Tested {
    assert_whole_after(2, Faults::crash_at)
}

#[test]
fn a_sync_killed_at_every_fourth_write_from_the_fourth_leaves_all_passages_without_a_vector_out_or_none() -> Tested {
    assert_whole_after(3, Faults::crash_at)
}

#[test]
fn a_store_opened_after_every_fourth_write_from_the_first_was_refused_lacks_no_file_and_no_passage() -> Tested {
    assert_whole_after(0, Faults::refuse_at)
}

#[test]
fn a_store_opened_after_every_fourth_write_from_the_second_was_refused_lacks_no_file_and_no_passage() -> Tested {
    assert_whole_after(1, Faults::refuse_at)
}

#[test]
fn a_store_opened_after_every_fourth_write_from_the_third_was_refused_lacks_no_file_and_no_passage() -> Tested {
    assert_whole_after(2, Faults::refuse_at)
}

#[test]
fn a_store_opened_after_every_fourth_write_from_the_fourth_was_refused_lacks_no_file_and_no_passage() -> Tested {
    assert_whole_after(3, Faults::refuse_at)
}

#[test]
fn a_sync_that_fails_on_a_write_deletes_what_it_had_written_for_its_end() -> Tested {
    let kit = Kit::new()?;
    let faults = &kit.files.faults;
    let Midway { ended, .. } = midway(&kit, &Lending::whole(), || faults.refuse_at(faults.changes()))?;
    assert_eq!(ended.err().map(|failure| failure.to_string().ends_with("refused this write")), Some(true));
    assert_eq!((blank_rows(&kit)?, leaked(&kit)?), (0, Vec::new()));
    Ok(())
}

#[test]
fn passages_without_a_vector_in_more_segments_than_are_fed_at_once_do_not_hold_the_sync_up() -> Tested {
    let kit = Kit::new()?;
    put(&kit, 0, 60);
    put_void(&kit, 60);
    let report = synced(&kit)?;
    assert_eq!((report.meaning, report.encoded, report.numberless), (None, 120, 60));
    assert_eq!((vectors(&kit), blank_rows(&kit)?), (120, 60));
    Ok(())
}

#[test]
fn a_withheld_segment_is_written_in_a_bounded_number_of_pieces_however_its_rows_arrive() {
    let mut seeded = Seeded::new(507);
    for rows in [1, 2, 255, 256, 257, 1 << 15, (1 << 24) - 1, 1 << 24] {
        let segment = Segment { id: 7, rows, ..Segment::default() };
        let mut numberless = Numberless::default();
        let mut ready = 0_u32;
        let mut range = numberless.wanted(&segment, 0);
        let most = u64::from(rows).div_ceil(u64::from(PIECES_A_SEGMENT)).saturating_mul(2);
        while range.first < rows {
            let arrived = u32::try_from(seeded.below(most)).unwrap_or(1).max(1);
            ready = ready.saturating_add(arrived).min(rows.saturating_sub(range.first));
            if range.worth(ready) {
                numberless.withhold(7, Attached { first: range.first, rows: ready, ..Attached::default() });
                (range, ready) = (numberless.wanted(&segment, 0), 0);
            }
        }
        let pieces = numberless.released(7);
        assert_eq!(pieces.iter().map(|piece| u64::from(piece.rows)).sum::<u64>(), u64::from(rows));
        assert!(pieces.len() <= usize::try_from(PIECES_A_SEGMENT).unwrap_or(0), "{rows} rows: {}", pieces.len());
    }
}

#[test]
fn a_passage_that_arrives_once_the_round_is_called_back_is_not_encoded() -> Tested {
    let (kit, fake) = (Kit::new()?, Arc::new(Fake::new("m")));
    let lending = Lending::of(Arc::<Fake>::clone(&fake));
    put(&kit, 0, 8);
    let Amid { ended, .. } =
        amid(&kit, &lending, || vectors(&kit) >= 6, || drop(lending.recalled.set(GONE.to_owned())));
    assert_eq!(ended?.meaning.as_deref(), Some(GONE));
    assert_eq!(times(&fake, "a last cargo")?, 0);
    Ok(())
}
