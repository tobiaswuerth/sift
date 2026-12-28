use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use sift_encode::Encoder;
use sift_index::scan::covered;
use sift_store::failure::Failure;
use sift_sync::Report;
use sift_testkit::clock::until;
use sift_testkit::encoder::{Fake, Manner};
use sift_testkit::kit::{Kit, encoded_sync};
use sift_testkit::meaning::meant;

use crate::support::{put, rows, segments, vectors};

type Tested = Result<(), Box<dyn std::error::Error>>;

const EVERY: Duration = Duration::from_millis(5);
const STALL: Duration = Duration::from_millis(15);
const DOCUMENTS: usize = 48;
const MANY: usize = 400;

#[test]
fn vectors_of_the_first_segment_are_published_before_the_last_words_are_indexed() -> Tested {
    let kit = Kit::new()?;
    put(&kit, 0, DOCUMENTS);
    kit.tree.stall(STALL);
    let encoder: Arc<dyn Encoder> = Arc::new(Fake::new("m"));
    let done = AtomicBool::new(false);
    let seen = AtomicBool::new(false);
    let report = std::thread::scope(|scope| -> Result<Report, Failure> {
        let running = scope.spawn(|| {
            let report = encoded_sync(&kit, &encoder, EVERY);
            done.store(true, Ordering::SeqCst);
            report
        });
        until(|| {
            let snapshot = kit.collection.snapshot();
            let vector_rows: u32 = snapshot.parts().iter().map(|part| covered(&part.vectors)).sum();
            let indexed: u32 = snapshot.parts().iter().map(|part| part.opened.rows.count()).sum();
            let wanted = u32::try_from(DOCUMENTS).unwrap_or(u32::MAX);
            seen.fetch_or(vector_rows > 0 && indexed < wanted, Ordering::SeqCst);
            done.load(Ordering::SeqCst) || seen.load(Ordering::SeqCst)
        });
        running.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic))
    })?;
    let wanted = u64::try_from(DOCUMENTS)?;
    assert!(seen.load(Ordering::SeqCst), "no vector was published while the last words were still indexed");
    assert_eq!((report.passages, report.encoded), (wanted, wanted));
    assert_eq!(vectors(&kit), u32::try_from(DOCUMENTS)?);
    Ok(())
}

#[test]
fn merges_during_a_sync_keep_every_vector() -> Tested {
    let kit = Kit::new()?;
    put(&kit, 0, MANY);
    let encoder: Arc<dyn Encoder> = Arc::new(Fake::with("m", Manner::aliased(&[["boat", "ferry"]])));
    let report = encoded_sync(&kit, &encoder, EVERY)?;
    assert_eq!(report.encoded, u64::try_from(MANY)?);
    assert_eq!(vectors(&kit), u32::try_from(MANY)?);
    assert_eq!(rows(&kit), u32::try_from(MANY)?);
    assert!(segments(&kit) < 64, "the segments were not merged during the sync: {}", segments(&kit));
    let merged: u64 = report.stages.iter().filter(|stage| stage.name == "merge").map(|stage| stage.tally.units).sum();
    assert!(merged > 0, "{:?}", report.stages);
    let answer = meant(&kit, "boat", 100_000, Some(&encoder))?;
    assert_ne!(answer.hits.len(), 0, "{:?}", answer.hits);
    assert_eq!(answer.partial, None);
    Ok(())
}

#[test]
fn an_encoder_that_fails_during_a_sync_leaves_the_words_indexed_and_the_rest_to_the_next_sync() -> Tested {
    let kit = Kit::new()?;
    put(&kit, 0, MANY);
    let failing: Arc<dyn Encoder> = Arc::new(Fake::with("m", Manner { failing_from: Some(1), ..Manner::default() }));
    let report = encoded_sync(&kit, &failing, EVERY)?;
    assert!(report.meaning.as_deref().is_some_and(|why| why.contains("told to fail")), "{:?}", report.meaning);
    assert_eq!(report.passages, u64::try_from(MANY)?);
    assert_ne!(kit.found("ferry")?.len(), 0);
    let (rows, held) = (u32::try_from(MANY)?, vectors(&kit));
    assert_eq!(rows, rows_of(&kit));
    assert!(held > 0 && held < rows, "the failed run kept nothing: {held}");
    let working: Arc<dyn Encoder> = Arc::new(Fake::new("m"));
    let again = encoded_sync(&kit, &working, EVERY)?;
    assert_eq!((again.meaning, vectors(&kit)), (None, rows));
    Ok(())
}

fn rows_of(kit: &Kit) -> u32 {
    kit.collection.snapshot().parts().iter().map(|part| part.opened.rows.count()).sum()
}

#[test]
fn an_encoder_of_another_model_after_a_sync_is_refused_in_the_round() -> Tested {
    let kit = Kit::new()?;
    put(&kit, 0, 6);
    let one: Arc<dyn Encoder> = Arc::new(Fake::new("one"));
    encoded_sync(&kit, &one, EVERY)?;
    let held = vectors(&kit);
    let other: Arc<dyn Encoder> = Arc::new(Fake::new("two"));
    let report = encoded_sync(&kit, &other, EVERY)?;
    assert!(report.meaning.as_deref().is_some_and(|why| why.contains("another model")), "{:?}", report.meaning);
    assert_eq!(vectors(&kit), held);
    Ok(())
}

#[test]
fn a_panicking_encoder_marks_the_round_failed_and_keeps_the_words() -> Tested {
    let kit = Kit::new()?;
    put(&kit, 0, MANY);
    let panicking: Arc<dyn Encoder> =
        Arc::new(Fake::with("m", Manner { unwinding_from: Some(0), ..Manner::default() }));
    let report = encoded_sync(&kit, &panicking, EVERY)?;
    assert!(report.meaning.as_deref().is_some_and(|why| why.contains("broke")), "{:?}", report.meaning);
    assert_eq!(report.passages, u64::try_from(MANY)?);
    assert_ne!(kit.found("ferry")?.len(), 0);
    Ok(())
}

struct Unnamed {
    inner: Arc<Fake>,
}

impl sift_encode::ModelSeam for Unnamed {
    fn told(&self) -> sift_encode::ModelTold {
        self.inner.told()
    }

    fn standing(&self) -> sift_encode::ModelStanding {
        self.inner.standing()
    }
}

impl Encoder for Unnamed {
    fn tokens(&self, text: &str, role: sift_encode::TextRole) -> Result<Vec<u32>, sift_encode::WorkerFault> {
        self.inner.tokens(text, role)
    }

    fn submit(
        &self,
        _: Vec<Vec<u32>>,
        _: sift_encode::Urgency,
    ) -> Result<sift_encode::Submitted, sift_encode::WorkerFault> {
        std::panic::resume_unwind(Box::new(7_u8));
    }
}

#[test]
fn an_encoder_that_unwinds_without_a_message_still_ends_the_round() -> Tested {
    let kit = Kit::new()?;
    put(&kit, 0, 6);
    let unnamed: Arc<dyn Encoder> = Arc::new(Unnamed { inner: Arc::new(Fake::new("m")) });
    let report = encoded_sync(&kit, &unnamed, EVERY)?;
    let reason = "the encoding stopped on an internal error: the work broke off: it gave no reason";
    assert!(report.meaning.as_deref().is_some_and(|why| why.starts_with(reason)), "{:?}", report.meaning);
    assert_eq!(report.passages, 6);
    Ok(())
}
