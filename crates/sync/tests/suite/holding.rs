use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_encode::{Encoder, Running, Submitted, Urgency, WorkerFault};
use sift_index::collection::Collection;
use sift_proto::message::Model;
use sift_store::failure::Failure;
use sift_sync::merge::merges;
use sift_sync::promise::at_hand;
use sift_sync::{Heard, Plan, Report, watched};
use sift_testkit::clock::until;
use sift_testkit::encoder::{Fake, Manner};
use sift_testkit::kit::Kit;
use sift_testkit::tree::Tree;

use crate::space::{space, spaced};
use crate::support::{plan, put, rows, run, segments, sized, vectors};

type Tested = Result<(), Box<dyn std::error::Error>>;

const EVERY: Duration = Duration::from_millis(1);
const FLYING_AT_MOST: usize = 2;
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

impl Running for Settling {
    fn model(&self) -> &Model {
        let (submitted, finished) =
            (self.counts.submitted.load(Ordering::SeqCst), self.counts.finished.load(Ordering::SeqCst));
        if submitted > 0 && submitted == finished {
            self.counts.looks_when_all_is_answered.fetch_add(1, Ordering::SeqCst);
        }
        self.inner.model()
    }
}

impl Encoder for Settling {
    fn tokens(&self, text: &str, query: bool) -> Result<Vec<u32>, WorkerFault> {
        self.inner.tokens(text, query)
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

struct Flying {
    inner: Arc<Fake>,
    now: Arc<AtomicUsize>,
    most: Arc<AtomicUsize>,
}

impl Running for Flying {
    fn model(&self) -> &Model {
        self.inner.model()
    }
}

impl Encoder for Flying {
    fn tokens(&self, text: &str, query: bool) -> Result<Vec<u32>, WorkerFault> {
        self.inner.tokens(text, query)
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
fn at_most_two_batches_are_with_the_model_at_once_however_many_wait() -> Tested {
    let kit = Kit::new()?;
    put(&kit, 0, 300);
    let fake = paused();
    let most = Arc::new(AtomicUsize::new(0));
    let flying = Flying { inner: Arc::clone(&fake), now: Arc::default(), most: Arc::clone(&most) };
    let (report, _) = resumed_at_the_words(&kit, &fake, Arc::new(flying))?;
    assert_eq!((report.encoded, vectors(&kit)), (300, 300));
    assert_eq!(most.load(Ordering::SeqCst), FLYING_AT_MOST);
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

fn vector_files(collection: &Collection) -> usize {
    collection.snapshot().parts().iter().map(|part| part.vectors.len()).max().unwrap_or(0)
}

struct Stepwise {
    inner: Fake,
    model: Model,
    collection: Arc<Collection>,
    sent: AtomicUsize,
}

impl Running for Stepwise {
    fn model(&self) -> &Model {
        &self.model
    }
}

impl Encoder for Stepwise {
    fn tokens(&self, text: &str, query: bool) -> Result<Vec<u32>, WorkerFault> {
        self.inner.tokens(text, query)
    }

    fn submit(&self, rows: Vec<Vec<u32>>, urgency: Urgency) -> Result<Submitted, WorkerFault> {
        let pending = self.inner.submit(rows, urgency)?;
        let (before, collection) = (self.sent.fetch_add(1, Ordering::SeqCst), Arc::clone(&self.collection));
        Ok(Submitted::new(move || {
            until(|| vector_files(&collection) >= before);
            pending.finish()
        }))
    }
}

#[test]
fn a_round_whose_encoding_failed_answers_before_the_vector_files_of_a_segment_are_joined() -> Tested {
    let kit = Kit::new()?;
    put(&kit, 0, 10);
    let inner = Fake::with("m", Manner { failing_from: Some(9), ..Manner::default() });
    let model = Model { most_rows: 1, ..inner.model().clone() };
    let encoder = Stepwise { inner, model, collection: Arc::clone(&kit.collection), sent: AtomicUsize::new(0) };
    let report = run(&kit, Plan { encoder: Some(at_hand(Arc::new(encoder))), ..plan(10, EVERY) })?;
    assert_eq!(report.meaning.as_deref(), Some("the fake encoder was told to fail, at call 9"));
    assert_eq!((segments(&kit), vector_files(&kit.collection), vectors(&kit)), (1, 9, 9));
    assert_eq!((merges(&kit.collection)?, vector_files(&kit.collection), vectors(&kit)), (1, 2, 9));
    Ok(())
}
