use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_encode::{Encoder, ModelSeam, ModelStanding, ModelTold, Submitted, TextRole, Urgency, WorkOwed, WorkerFault};
use sift_store::failure::Failure;
use sift_sync::encode::MOST_FLIGHTS;
use sift_sync::merge::merges;
use sift_sync::{Heard, Plan, Report, watched};
use sift_testkit::clock::until;
use sift_testkit::encoder::{Fake, Manner, at_hand};
use sift_testkit::kit::Kit;
use sift_testkit::tree::Tree;

use crate::space::{space, spaced};
use crate::support::{plan, put, rows, run, segments, sized, vectors};

type Tested = Result<(), Box<dyn std::error::Error>>;

const EVERY: Duration = Duration::from_millis(1);
const ROOM_FOR: usize = 2;
const ROOMY: u64 = 1 << 40;

fn paused() -> Arc<Fake> {
    Arc::new(Fake::with("m", Manner { pausing_bulk_at: Some(0), ..Manner::default() }))
}

fn resumed_at_the_words(
    kit: &Kit,
    fake: &Arc<Fake>,
    encoder: Arc<dyn Encoder>,
) -> Result<(Report, Vec<usize>), Failure> {
    let seen = Mutex::new(Vec::new());
    let hear = |heard: Heard| {
        if matches!(heard, Heard::Words(_)) {
            locked(&seen).push(segments(kit));
            fake.resume();
        }
    };
    let planned = Plan { encoder: Some(at_hand(encoder)), ..plan(3, EVERY) };
    let report = watched(&kit.pool, &kit.collection, Arc::<Tree>::clone(&kit.tree), planned, &hear)?;
    let segments_at_the_words = locked(&seen).clone();
    Ok((report, segments_at_the_words))
}

#[test]
fn segments_whose_passages_wait_for_the_model_are_not_merged_and_no_passage_is_encoded_twice() -> Tested {
    let kit = Kit::new()?;
    for round in 0..7 {
        put(&kit, round * 3, 3);
        assert_eq!(sized(&kit, 3)?.added, 3, "round {round}");
    }
    assert_eq!((segments(&kit), vectors(&kit)), (7, 0));
    put(&kit, 21, 3);
    let fake = paused();
    let (report, segments_at_the_words) = resumed_at_the_words(&kit, &fake, Arc::<Fake>::clone(&fake))?;
    assert_eq!(segments_at_the_words, [8]);
    assert_eq!((report.encoded, fake.encoded().rows), (24, 24));
    assert_eq!((rows(&kit), vectors(&kit)), (24, 24));
    Ok(())
}

#[test]
fn the_uncovered_segments_of_an_earlier_sync_are_held_from_the_start_and_not_merged_under_the_model() -> Tested {
    let kit = spaced()?;
    space(&kit, 0);
    put(&kit, 0, 24);
    kit.sync()?;
    assert_eq!((segments(&kit), vectors(&kit)), (8, 0));
    space(&kit, ROOMY);
    let fake = paused();
    let (report, segments_at_the_words) = resumed_at_the_words(&kit, &fake, Arc::<Fake>::clone(&fake))?;
    assert_eq!(segments_at_the_words, [8]);
    assert_eq!((report.encoded, fake.encoded().rows, vectors(&kit)), (24, 24, 24));
    Ok(())
}

#[test]
fn segments_that_have_all_their_vectors_are_not_held_and_merge_in_the_next_sync() -> Tested {
    let kit = spaced()?;
    space(&kit, 0);
    put(&kit, 0, 24);
    let encoder: Arc<dyn Encoder> = Arc::new(Fake::new("m"));
    let first = run(&kit, Plan { encoder: Some(at_hand(Arc::clone(&encoder))), ..plan(3, EVERY) })?;
    assert_eq!((first.encoded, segments(&kit), vectors(&kit)), (24, 8, 24));
    space(&kit, ROOMY);
    let second = run(&kit, Plan { encoder: Some(at_hand(encoder)), ..plan(3, EVERY) })?;
    assert_eq!((second.unchanged, segments(&kit), vectors(&kit)), (24, 1, 24));
    Ok(())
}

#[derive(Default)]
struct Counts {
    submitted: AtomicUsize,
    finished: AtomicUsize,
    looks_when_all_is_answered: AtomicUsize,
}

struct Settling {
    inner: Arc<Fake>,
    counts: Arc<Counts>,
}

impl ModelSeam for Settling {
    fn told(&self) -> ModelTold {
        self.inner.told()
    }

    fn standing(&self) -> ModelStanding {
        let (submitted, finished) =
            (self.counts.submitted.load(Ordering::SeqCst), self.counts.finished.load(Ordering::SeqCst));
        if submitted > 0 && submitted == finished {
            self.counts.looks_when_all_is_answered.fetch_add(1, Ordering::SeqCst);
        }
        self.inner.standing()
    }
}

impl Encoder for Settling {
    fn tokens(&self, text: &str, role: TextRole) -> Result<Vec<u32>, WorkerFault> {
        self.inner.tokens(text, role)
    }

    fn submit(&self, rows: Vec<Vec<u32>>, urgency: Urgency) -> Result<Submitted, WorkerFault> {
        let pending = self.inner.submit(rows, urgency)?;
        self.counts.submitted.fetch_add(1, Ordering::SeqCst);
        let counts = Arc::clone(&self.counts);
        Ok(Submitted::new(move || {
            let answered = pending.finish();
            counts.finished.fetch_add(1, Ordering::SeqCst);
            answered
        }))
    }
}

#[test]
fn vectors_that_arrive_after_the_last_look_at_the_stages_are_attached_before_the_sync_ends() -> Tested {
    let kit = Kit::new()?;
    put(&kit, 0, 3);
    let fake = paused();
    let counts = Arc::new(Counts::default());
    let encoder: Arc<dyn Encoder> = Arc::new(Settling { inner: Arc::clone(&fake), counts: Arc::clone(&counts) });
    let hear = |heard: Heard| {
        if matches!(heard, Heard::Words(_)) {
            fake.resume();
            until(|| counts.looks_when_all_is_answered.load(Ordering::SeqCst) > 0);
        }
    };
    let planned = Plan { encoder: Some(at_hand(encoder)), ..plan(3, EVERY) };
    let report = watched(&kit.pool, &kit.collection, Arc::<Tree>::clone(&kit.tree), planned, &hear)?;
    assert_eq!((report.encoded, vectors(&kit)), (3, 3));
    Ok(())
}

#[test]
fn a_sync_whose_encoding_ran_dry_goes_on_while_segments_beyond_its_reach_want_vectors() -> Tested {
    let kit = Kit::new()?;
    for round in 0..63 {
        put(&kit, round * 3, 3);
        assert_eq!(sized(&kit, 3)?.added, 3, "round {round}");
    }
    assert_eq!((segments(&kit), rows(&kit), vectors(&kit)), (14, 189, 0));
    let fake = paused();
    let counts = Arc::new(Counts::default());
    let encoder: Arc<dyn Encoder> = Arc::new(Settling { inner: Arc::clone(&fake), counts: Arc::clone(&counts) });
    let settled = || counts.submitted.load(Ordering::SeqCst) == counts.finished.load(Ordering::SeqCst);
    let hear = |heard: Heard| {
        if matches!(heard, Heard::Words(_)) {
            fake.resume();
            until(|| fake.encoded().rows == 48 && settled());
            let looked = counts.looks_when_all_is_answered.load(Ordering::SeqCst);
            until(|| counts.looks_when_all_is_answered.load(Ordering::SeqCst) > looked.saturating_add(8));
        }
    };
    let planned = Plan { encoder: Some(at_hand(encoder)), ..plan(3, EVERY) };
    let report = watched(&kit.pool, &kit.collection, Arc::<Tree>::clone(&kit.tree), planned, &hear)?;
    assert_eq!((report.encoded, fake.encoded().rows, vectors(&kit)), (189, 189, 189));
    Ok(())
}

pub(crate) fn roomed(fake: &Arc<Fake>, room: usize) -> Arc<dyn Encoder> {
    Arc::new(Flying { inner: Arc::clone(fake), now: Arc::default(), most: Arc::default(), room })
}

struct Flying {
    inner: Arc<Fake>,
    now: Arc<AtomicUsize>,
    most: Arc<AtomicUsize>,
    room: usize,
}

impl ModelSeam for Flying {
    fn told(&self) -> ModelTold {
        self.inner.told()
    }

    fn standing(&self) -> ModelStanding {
        let standing = self.inner.standing();
        let roomy = standing.roomy && self.now.load(Ordering::SeqCst) < self.room;
        ModelStanding { roomy, ..standing }
    }

    fn owe(&self, owed: WorkOwed) {
        self.inner.owe(owed);
    }
}

impl Encoder for Flying {
    fn tokens(&self, text: &str, role: TextRole) -> Result<Vec<u32>, WorkerFault> {
        self.inner.tokens(text, role)
    }

    fn submit(&self, rows: Vec<Vec<u32>>, urgency: Urgency) -> Result<Submitted, WorkerFault> {
        let pending = self.inner.submit(rows, urgency)?;
        self.most.fetch_max(self.now.fetch_add(1, Ordering::SeqCst).saturating_add(1), Ordering::SeqCst);
        let now = Arc::clone(&self.now);
        Ok(Submitted::new(move || {
            let answered = pending.finish();
            now.fetch_sub(1, Ordering::SeqCst);
            answered
        }))
    }
}

#[test]
fn no_more_calls_are_sent_than_the_model_has_room_for_however_many_wait() -> Tested {
    let kit = Kit::new()?;
    put(&kit, 0, 300);
    let fake = paused();
    let most = Arc::new(AtomicUsize::new(0));
    let flying = Flying { inner: Arc::clone(&fake), now: Arc::default(), most: Arc::clone(&most), room: ROOM_FOR };
    let (report, _) = resumed_at_the_words(&kit, &fake, Arc::new(flying))?;
    assert_eq!((report.encoded, vectors(&kit)), (300, 300));
    assert_eq!(most.load(Ordering::SeqCst), ROOM_FOR);
    Ok(())
}

#[test]
fn sixty_four_calls_are_with_a_model_that_has_room_before_the_first_is_answered() -> Tested {
    let kit = Kit::new()?;
    put(&kit, 0, 100);
    sized(&kit, 100)?;
    let fake = Arc::new(Fake::with("m", Manner { most_rows: Some(1), ..Manner::default() }));
    fake.seam().crowd();
    let most = Arc::new(AtomicUsize::new(0));
    let flying = Flying { inner: Arc::clone(&fake), now: Arc::default(), most: Arc::clone(&most), room: usize::MAX };
    let encoder: Arc<dyn Encoder> = Arc::new(flying);
    let asked = Plan { encoder: Some(at_hand(encoder)), ..plan(100, EVERY) };
    let report = std::thread::scope(|scope| {
        let running = scope.spawn(|| run(&kit, asked));
        until(|| fake.seam().owed().last().is_some_and(|owed| owed.units == 300) || running.is_finished());
        fake.seam().relieve();
        running.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic))
    })?;
    assert_eq!((report.encoded, vectors(&kit)), (100, 100));
    assert_eq!(most.load(Ordering::SeqCst), MOST_FLIGHTS);
    Ok(())
}

fn merged(report: &Report) -> u64 {
    report.stages.iter().filter(|stage| stage.name == "merge").map(|stage| stage.tally.units).sum()
}

#[test]
fn a_round_whose_encoding_failed_answers_before_the_merges_it_held_back() -> Tested {
    let kit = Kit::new()?;
    put(&kit, 0, 24);
    let failing = Manner { pausing_bulk_at: Some(0), failing_from: Some(0), ..Manner::default() };
    let fake = Arc::new(Fake::with("m", failing));
    let (report, segments_at_the_words) = resumed_at_the_words(&kit, &fake, Arc::<Fake>::clone(&fake))?;
    assert_eq!(report.meaning.as_deref(), Some("the fake encoder was told to fail, at call 0"));
    assert_eq!((segments_at_the_words, segments(&kit), merged(&report)), (vec![8], 8, 0));
    assert_eq!((merges(&kit.collection)?, segments(&kit), rows(&kit)), (1, 1, 24));
    Ok(())
}
