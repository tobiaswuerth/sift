use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use sift_encode::Encoder;
use sift_sync::source::Source;
use sift_sync::{Plan, watched};
use sift_testkit::clock::until;
use sift_testkit::encoder::{Fake, at_hand};
use sift_testkit::kit::{Kit, nameless};

use crate::support::{plan, put, run};

const EVERY: Duration = Duration::from_millis(20);
const UNWOUND: &str = "the listener unwound";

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
