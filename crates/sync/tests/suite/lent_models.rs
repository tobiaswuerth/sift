use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_encode::Encoder;
use sift_sync::{Heard, Plan, Report, watched};
use sift_testkit::encoder::{Fake, at_hand};
use sift_testkit::kit::Kit;
use sift_testkit::recall::{LineRecall, lent_on};
use sift_testkit::tree::Tree;

use crate::support::{plan, put, rows, vectors};

type Tested = Result<(), Box<dyn std::error::Error>>;

const EVERY: Duration = Duration::from_millis(1);
const DOCUMENTS: usize = 12;
const UNSTARTED: &str = "the model did not start: no such folder";

struct AtWords {
    report: Report,
    at_the_words: Vec<[u64; 3]>,
}

fn synced(kit: &Kit, lent: Plan, at_the_words: &(dyn Fn() + Sync)) -> Result<AtWords, Box<dyn std::error::Error>> {
    let seen = Mutex::new(Vec::new());
    let hear = |heard: Heard| {
        if let Heard::Words(report) = heard {
            locked(&seen).push([report.passages, u64::from(rows(kit)), u64::from(vectors(kit))]);
            at_the_words();
        }
    };
    let report = watched(&kit.pool, &kit.collection, Arc::<Tree>::clone(&kit.tree), lent, &hear)?;
    let heard = locked(&seen).clone();
    Ok(AtWords { report, at_the_words: heard })
}

fn loading() -> Arc<Fake> {
    let fake = Arc::new(Fake::new("m"));
    fake.seam().crowd();
    fake
}

fn lending(fake: &Arc<Fake>) -> Plan {
    let encoder: Arc<dyn Encoder> = Arc::<Fake>::clone(fake);
    Plan { encoder: Some(at_hand(encoder)), ..plan(3, EVERY) }
}

#[test]
fn a_sync_indexes_its_words_while_its_model_takes_no_call_and_encodes_in_the_same_run_once_it_does() -> Tested {
    let kit = Kit::new()?;
    put(&kit, 0, DOCUMENTS);
    let fake = loading();
    let worded = synced(&kit, lending(&fake), &|| fake.seam().relieve())?;
    assert_eq!(worded.at_the_words, [[12, 12, 0]]);
    assert_eq!((worded.report.passages, worded.report.encoded, worded.report.meaning), (12, 12, None));
    assert_eq!((rows(&kit), vectors(&kit)), (12, 12));
    Ok(())
}

#[test]
fn a_sync_called_back_before_its_model_takes_a_call_keeps_its_words_and_a_later_sync_encodes_them() -> Tested {
    let kit = Kit::new()?;
    put(&kit, 0, DOCUMENTS);
    let fake = loading();
    let line = Arc::new(LineRecall::default());
    let encoder: Arc<dyn Encoder> = Arc::<Fake>::clone(&fake);
    let called = Plan { encoder: Some(lent_on(&line, encoder)), ..plan(3, EVERY) };
    let worded = synced(&kit, called, &|| line.begin(UNSTARTED))?;
    assert_eq!(worded.at_the_words, [[12, 12, 0]]);
    let told = Some(UNSTARTED.to_owned());
    assert_eq!((worded.report.passages, worded.report.encoded, worded.report.meaning), (12, 0, told));
    assert_eq!((rows(&kit), vectors(&kit), fake.encoded().rows), (12, 0, 0));
    fake.seam().relieve();
    let again = synced(&kit, lending(&fake), &|| {})?.report;
    assert_eq!((again.unchanged, again.encoded, again.meaning), (12, 12, None));
    assert_eq!(vectors(&kit), 12);
    Ok(())
}

#[test]
fn a_model_that_is_another_than_the_store_holds_is_refused_and_the_vectors_stay() -> Tested {
    let kit = Kit::new()?;
    put(&kit, 0, DOCUMENTS);
    let first = Arc::new(Fake::new("one"));
    assert_eq!(synced(&kit, lending(&first), &|| {})?.report.encoded, 12);
    put(&kit, DOCUMENTS, 3);
    let other = Arc::new(Fake::new("two"));
    let worded = synced(&kit, lending(&other), &|| {})?;
    let told = "store: its vectors come from another model: set that model again, or build the collection anew with `sift stop`, `sift remove` and `sift add`";
    assert_eq!((worded.report.added, worded.report.encoded, worded.report.meaning.as_deref()), (3, 0, Some(told)));
    assert_eq!((rows(&kit), vectors(&kit), other.encoded().rows), (15, 12, 0));
    assert_eq!(kit.collection.snapshot().manifest().encoder, Some(Fake::key("one")));
    Ok(())
}
