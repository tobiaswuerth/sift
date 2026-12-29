use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;

use sift_core::num::wide;
use sift_encode::Encoder;
use sift_store::failure::Failure;
use sift_sync::lent::{CalledBack, Lent};
use sift_sync::report::RecallCause;
use sift_sync::{Heard, Plan, Report, watched};
use sift_testkit::clock::until;
use sift_testkit::encoder::{Fake, Manner, at_hand};
use sift_testkit::kit::Kit;
use sift_testkit::tree::Tree;

use crate::joining::craft_scattered;
use crate::observed::{EVERY, Observed};
use crate::space::{space, spaced};
use crate::support::{plan, put, run, segments, sized};

type Tested = Result<(), Box<dyn std::error::Error>>;

const HOUR: Duration = Duration::from_secs(3_600);
const TAKEN_BACK: &str = "the test took its model back";
const OLDER: usize = 40;

struct Told {
    report: Report,
    looks: u64,
    encoded_before_the_words: u64,
    segments_at_the_words: usize,
}

fn older() -> Result<Kit, Box<dyn std::error::Error>> {
    let kit = Kit::new()?;
    put(&kit, 0, OLDER);
    sized(&kit, OLDER)?;
    Ok(kit)
}

fn told(kit: &Kit, at_the_words: &(dyn Fn() + Sync)) -> Result<Told, Failure> {
    let fake = Arc::new(Fake::with("m", Manner { pausing_bulk_at: Some(0), ..Manner::default() }));
    let (looks, before, live) = (AtomicU64::default(), AtomicU64::new(u64::MAX), AtomicUsize::default());
    let hear = |heard: Heard| match heard {
        Heard::Stages(_) => drop(looks.fetch_add(1, Ordering::SeqCst)),
        Heard::Losses(_)
        | Heard::Pages(_)
        | Heard::PageLosses(_)
        | Heard::LinkLost
        | Heard::Readings(_)
        | Heard::AllButPages(_) => {}
        Heard::Words(_) => {
            before.store(fake.encoded().rows, Ordering::SeqCst);
            live.store(segments(kit), Ordering::SeqCst);
            at_the_words();
            fake.resume();
        }
    };
    let encoder: Arc<dyn Encoder> = Arc::<Fake>::clone(&fake);
    let planned = Plan { encoder: Some(at_hand(encoder)), dimensions: Some(8), ..plan(1, HOUR) };
    let report = watched(&kit.pool, &kit.collection, Arc::<Tree>::clone(&kit.tree), planned, &hear)?;
    Ok(Told {
        report,
        looks: looks.into_inner(),
        encoded_before_the_words: before.into_inner(),
        segments_at_the_words: live.into_inner(),
    })
}

#[test]
fn the_words_of_a_sync_are_reported_while_the_model_holds_passages_of_an_earlier_one_and_the_loop_looks_thrice()
-> Tested {
    let kit = older()?;
    put(&kit, OLDER, 1);
    let told = told(&kit, &|| {})?;
    assert_eq!((told.report.added, told.report.encoded), (1, wide(OLDER) + 1));
    assert_eq!((told.encoded_before_the_words, told.looks), (0, 3));
    Ok(())
}

#[test]
fn the_words_are_reported_once_the_merge_they_wait_for_has_ended_while_the_model_holds_its_first_call() -> Tested {
    let kit = older()?;
    put(&kit, OLDER, 8);
    let told = told(&kit, &|| {})?;
    assert_eq!((told.report.added, told.encoded_before_the_words, told.segments_at_the_words), (8, 0, 2));
    Ok(())
}

fn files(kit: &Kit) -> usize {
    kit.collection.snapshot().parts().iter().map(|part| part.vectors.len()).sum()
}

#[test]
fn a_join_that_ends_while_the_model_holds_its_first_call_makes_the_loop_look_no_sooner() -> Tested {
    let kit = spaced()?;
    craft_scattered(&kit.collection, 0)?;
    assert_eq!(files(&kit), 4);
    let told = told(&kit, &|| {
        until(|| files(&kit) == 1);
        space(&kit, 0);
    })?;
    assert_eq!((told.report.encoded, told.encoded_before_the_words, told.looks), (12, 0, 2));
    assert_eq!(files(&kit), 2);
    Ok(())
}

#[test]
fn the_loop_looks_again_while_the_files_of_the_last_vectors_are_being_joined() -> Tested {
    let observed = Observed::new()?;
    let Observed { kit, published } = &observed;
    craft_scattered(&kit.collection, 0)?;
    let fake = Arc::new(Fake::with("m", Manner { pausing_bulk_at: Some(0), ..Manner::default() }));
    let looks_amid_the_join = AtomicU64::default();
    let hear = |heard: Heard| match heard {
        Heard::Stages(_) if published.begun.load(Ordering::SeqCst) > 0 => {
            let amid = published.stalled.swap(false, Ordering::SeqCst);
            looks_amid_the_join.fetch_add(u64::from(amid), Ordering::SeqCst);
        }
        Heard::Stages(_)
        | Heard::Losses(_)
        | Heard::Pages(_)
        | Heard::PageLosses(_)
        | Heard::LinkLost
        | Heard::Readings(_)
        | Heard::AllButPages(_) => {}
        Heard::Words(_) => {
            until(|| files(kit) == 1);
            published.begun.store(0, Ordering::SeqCst);
            published.stalled.store(true, Ordering::SeqCst);
            fake.resume();
        }
    };
    let encoder: Arc<dyn Encoder> = Arc::<Fake>::clone(&fake);
    let planned = Plan { encoder: Some(at_hand(encoder)), dimensions: Some(8), ..plan(1, EVERY) };
    let report = watched(&kit.pool, &kit.collection, Arc::<Tree>::clone(&kit.tree), planned, &hear)?;
    assert_eq!((report.encoded, looks_amid_the_join.into_inner(), files(kit)), (12, 1, 1));
    assert_eq!(published.overdue.load(Ordering::SeqCst), 0);
    Ok(())
}

fn taken_back(fake: &Arc<Fake>) -> Lent<dyn Encoder> {
    let (model, asked) = (Arc::<Fake>::clone(fake), Arc::clone(fake));
    let taken_back = || CalledBack { cause: RecallCause::Yielded, said: TAKEN_BACK.to_owned() };
    let recall = move || (asked.encoded().rows > 0).then(taken_back);
    Lent { model, recall: Arc::new(recall) }
}

#[test]
fn a_round_that_is_called_back_encodes_no_further_batch() -> Tested {
    let kit = older()?;
    let fake = Arc::new(Fake::with("m", Manner { most_rows: Some(1), ..Manner::default() }));
    let report = run(&kit, Plan { encoder: Some(taken_back(&fake)), ..plan(1, HOUR) })?;
    assert_eq!((report.encoded, report.meaning.as_deref()), (1, Some(TAKEN_BACK)));
    assert_eq!(fake.encoded().rows, 1);
    Ok(())
}
