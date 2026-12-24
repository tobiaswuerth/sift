use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_encode::{Encoder, Running, Submitted, Urgency, WorkerFault};
use sift_proto::message::Model;
use sift_sync::source::Source;
use sift_sync::{Plan, watched};
use sift_testkit::clock::{Still, until};
use sift_testkit::encoder::{Fake, at_hand};
use sift_testkit::kit::{Kit, nameless};
use sift_testkit::meaning::encode;

use crate::support::{plan, put, run};

const EVERY: Duration = Duration::from_millis(20);
const UNWOUND: &str = "the listener unwound";
const BATCH_TIME: Duration = Duration::from_millis(200);

type Tested = Result<(), Box<dyn std::error::Error>>;

fn assert_let_go(kit: &Kit) {
    until(|| Arc::strong_count(&kit.collection) == 1);
    assert_eq!(Arc::strong_count(&kit.collection), 1);
}

fn said(ended: std::thread::Result<bool>) -> Option<String> {
    ended.err().and_then(|payload| payload.downcast_ref::<&str>().map(|said| (*said).to_owned()))
}

#[test]
fn a_sync_whose_listener_unwinds_ends_and_does_not_wait_for_its_encode_job() -> Tested {
    let kit = Kit::new()?;
    put(&kit, 0, 20);
    let encoder: Arc<dyn Encoder> = Arc::new(Fake::new("one"));
    let asked = Plan { encoder: Some(at_hand(encoder)), ..plan(3, EVERY) };
    let source: Arc<dyn Source> = Arc::<sift_testkit::tree::Tree>::clone(&kit.tree);
    let ended = catch_unwind(AssertUnwindSafe(|| {
        watched(&kit.pool, &kit.collection, source, asked, &|_| resume_unwind(Box::new(UNWOUND))).is_ok()
    }));
    assert_eq!(said(ended).as_deref(), Some(UNWOUND));
    assert_let_go(&kit);
    Ok(())
}

#[test]
fn a_sync_whose_listener_unwinds_amid_the_encoding_ends_and_does_not_wait_for_its_encode_job() -> Tested {
    let kit = Kit::new()?;
    put(&kit, 0, 20);
    run(&kit, plan(3, Duration::from_secs(60)))?;
    let encoder: Arc<dyn Encoder> = Arc::new(Fake::new("one"));
    let asked = Plan { encoder: Some(at_hand(encoder)), ..plan(3, Duration::ZERO) };
    let source: Arc<dyn Source> = Arc::<sift_testkit::tree::Tree>::clone(&kit.tree);
    let heard = AtomicUsize::new(0);
    let listener = |_| {
        if heard.fetch_add(1, Ordering::SeqCst) > 0 {
            resume_unwind(Box::new(UNWOUND));
        }
    };
    let ended =
        catch_unwind(AssertUnwindSafe(|| watched(&kit.pool, &kit.collection, source, asked, &listener).is_ok()));
    assert_eq!(said(ended).as_deref(), Some(UNWOUND));
    assert_let_go(&kit);
    Ok(())
}

struct Paced {
    inner: Arc<Fake>,
    clock: Arc<Still>,
    calls: Arc<Mutex<Vec<usize>>>,
}

impl Running for Paced {
    fn model(&self) -> &Model {
        self.inner.model()
    }
}

impl Encoder for Paced {
    fn tokens(&self, text: &str, query: bool) -> Result<Vec<u32>, WorkerFault> {
        self.inner.tokens(text, query)
    }

    fn submit(&self, rows: Vec<Vec<u32>>, urgency: Urgency) -> Result<Submitted, WorkerFault> {
        locked(&self.calls).push(rows.len());
        let (computed, clock) = (self.inner.submit(rows, urgency)?, Arc::clone(&self.clock));
        Ok(Submitted::new(move || {
            clock.advance(BATCH_TIME);
            computed.finish()
        }))
    }
}

#[test]
fn batches_that_each_take_the_aimed_time_keep_their_size_though_two_are_in_flight() -> Tested {
    let clock = Arc::new(Still::default());
    let kit = Kit::timed(Arc::<Still>::clone(&clock))?;
    let words = vec!["cargo"; 300].join(" ");
    for number in 0..200 {
        kit.tree.put(&format!("docs/d{number:03}.txt"), &format!("{words} n{number}"));
    }
    run(&kit, plan(200, Duration::from_secs(60)))?;
    let calls = Arc::new(Mutex::new(Vec::new()));
    let paced = Paced { inner: Arc::new(Fake::new("one")), clock, calls: Arc::clone(&calls) };
    let encoder: Arc<dyn Encoder> = Arc::new(paced);
    let report = encode(&kit, &encoder, EVERY)?;
    assert_eq!((report.encoded, report.meaning), (200, None));
    assert_eq!(locked(&calls).as_slice(), [54, 54, 54, 38]);
    Ok(())
}

#[test]
fn a_sync_that_gets_no_thread_for_its_encoding_ends_with_the_reason_and_the_next_one_goes_on() -> Tested {
    let kit = nameless()?;
    put(&kit, 0, 20);
    let encoder: Arc<dyn Encoder> = Arc::new(Fake::new("one"));
    let asked = Plan { encoder: Some(at_hand(encoder)), ..plan(3, Duration::ZERO) };
    let refused = run(&kit, asked).err().map(|failure| failure.to_string()).ok_or("a failure")?;
    let why = "the work broke off: no thread could be started for it: a thread name cannot hold a null byte";
    assert!(refused.ends_with(&format!("{why}: sync again")), "{refused}");
    assert_let_go(&kit);
    assert_eq!(run(&kit, plan(3, Duration::ZERO))?.unchanged, 0);
    assert_eq!(kit.collection.snapshot().manifest().documents, 20);
    Ok(())
}
