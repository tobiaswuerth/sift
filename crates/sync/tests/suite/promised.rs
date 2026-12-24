use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_encode::Encoder;
use sift_store::failure::Failure;
use sift_sync::promise::{Lent, Promised};
use sift_sync::{Heard, Plan, Report, watched};
use sift_testkit::encoder::{Fake, at_hand};
use sift_testkit::kit::Kit;
use sift_testkit::tree::Tree;

use crate::support::{plan, put, rows, vectors};

type Tested = Result<(), Box<dyn std::error::Error>>;

const EVERY: Duration = Duration::from_millis(1);
const DOCUMENTS: usize = 12;

#[derive(Default)]
struct Later {
    settled: Mutex<Option<Result<Arc<dyn Encoder>, String>>>,
    asked: AtomicU64,
}

impl Later {
    fn settle(&self, with: Result<Arc<dyn Encoder>, String>) {
        locked(&self.settled).get_or_insert(with);
    }
}

impl Promised<dyn Encoder> for Later {
    fn lent(&self, _patience: Duration) -> Lent<dyn Encoder> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        match &*locked(&self.settled) {
            None => Lent::Loading,
            Some(Ok(encoder)) => Lent::Ready(Arc::clone(encoder)),
            Some(Err(reason)) => Lent::Failed(reason.clone()),
        }
    }
}

struct Worded {
    report: Report,
    at_the_words: Vec<[u64; 3]>,
    asked: u64,
}

fn synced(kit: &Kit, with: &Result<Arc<dyn Encoder>, String>) -> Result<Worded, Failure> {
    let later = Arc::new(Later::default());
    let seen = Mutex::new(Vec::new());
    let hear = |heard: Heard| {
        if let Heard::Words(report) = heard {
            locked(&seen).push([report.passages, u64::from(rows(kit)), u64::from(vectors(kit))]);
            later.settle(with.clone());
        }
    };
    let promised: Arc<dyn Promised<dyn Encoder>> = Arc::<Later>::clone(&later);
    let planned = Plan { encoder: Some(promised), ..plan(3, EVERY) };
    let report = watched(&kit.pool, &kit.collection, Arc::<Tree>::clone(&kit.tree), planned, &hear)?;
    let at_the_words = locked(&seen).clone();
    Ok(Worded { report, at_the_words, asked: later.asked.load(Ordering::SeqCst) })
}

#[test]
fn a_sync_indexes_its_words_while_its_model_loads_and_encodes_in_the_same_run_once_it_is_ready() -> Tested {
    let kit = Kit::new()?;
    put(&kit, 0, DOCUMENTS);
    let fake: Arc<dyn Encoder> = Arc::new(Fake::new("m"));
    let worded = synced(&kit, &Ok(fake))?;
    assert_eq!(worded.at_the_words, [[12, 12, 0]]);
    assert_eq!((worded.report.passages, worded.report.encoded, worded.report.meaning), (12, 12, None));
    assert_eq!((rows(&kit), vectors(&kit)), (12, 12));
    assert!(worded.asked > 1, "the promise was asked {} times", worded.asked);
    Ok(())
}

#[test]
fn a_sync_whose_model_does_not_come_keeps_its_words_says_why_and_a_later_sync_encodes_them() -> Tested {
    let kit = Kit::new()?;
    put(&kit, 0, DOCUMENTS);
    let worded = synced(&kit, &Err("the model did not start: no such folder".to_owned()))?;
    assert_eq!(worded.at_the_words, [[12, 12, 0]]);
    let told = Some("the model did not start: no such folder".to_owned());
    assert_eq!((worded.report.passages, worded.report.encoded, worded.report.meaning), (12, 0, told));
    assert_eq!((rows(&kit), vectors(&kit)), (12, 0));
    let fake: Arc<dyn Encoder> = Arc::new(Fake::new("m"));
    let planned = Plan { encoder: Some(at_hand(fake)), ..plan(3, EVERY) };
    let again = watched(&kit.pool, &kit.collection, Arc::<Tree>::clone(&kit.tree), planned, &|_| {})?;
    assert_eq!((again.unchanged, again.encoded, again.meaning), (12, 12, None));
    assert_eq!(vectors(&kit), 12);
    Ok(())
}

#[test]
fn a_model_that_comes_late_and_is_another_than_the_store_holds_is_refused_and_the_vectors_stay() -> Tested {
    let kit = Kit::new()?;
    put(&kit, 0, DOCUMENTS);
    let first: Arc<dyn Encoder> = Arc::new(Fake::new("one"));
    assert_eq!(synced(&kit, &Ok(first))?.report.encoded, 12);
    put(&kit, DOCUMENTS, 3);
    let other = Arc::new(Fake::new("two"));
    let second: Arc<dyn Encoder> = Arc::<Fake>::clone(&other);
    let worded = synced(&kit, &Ok(second))?;
    let told = "store: its vectors come from another model: set that model again, or build the collection anew with `sift stop`, `sift remove` and `sift add`";
    assert_eq!((worded.report.added, worded.report.encoded, worded.report.meaning.as_deref()), (3, 0, Some(told)));
    assert_eq!((rows(&kit), vectors(&kit), other.encoded().rows), (15, 12, 0));
    assert_eq!(kit.collection.snapshot().manifest().encoder, Some(Fake::key("one")));
    Ok(())
}
