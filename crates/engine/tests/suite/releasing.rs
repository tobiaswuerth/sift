use std::error::Error;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use sift_core::time::Clock;
use sift_encode::Running;
use sift_engine::model::{ModelSlot, Start, Stationed};
use sift_engine::reply::ModelStatus;
use sift_engine::starter::{Starter, threaded};
use sift_engine::tuning::MODEL_IDLE;
use sift_testkit::clock::Still;
use sift_testkit::lingering::{Leaving, Lingering};

use crate::rig::{PATIENCE, Tested};

const IDLE: Duration = Duration::from_mins(5);

struct Counted {
    begun: Arc<AtomicUsize>,
    started: Arc<AtomicUsize>,
    after_the_release: Arc<AtomicBool>,
}

fn loaded(slot: &Arc<ModelSlot<dyn Running>>, patience: Duration) -> Result<Arc<dyn Running>, Box<dyn Error>> {
    Ok(slot.awaited(patience).ok_or("the model is still loading")??)
}

fn slot(leaving: &Arc<Leaving>, clock: &Arc<Still>) -> (Arc<ModelSlot<dyn Running>>, Counted) {
    let counted = Counted {
        begun: Arc::new(AtomicUsize::new(0)),
        started: Arc::new(AtomicUsize::new(0)),
        after_the_release: Arc::new(AtomicBool::new(false)),
    };
    let (begun, standard) = (Arc::clone(&counted.begun), threaded());
    let starter: Starter = Arc::new(move |name, work| {
        begun.fetch_add(1, Ordering::SeqCst);
        standard(name, work)
    });
    let (starts, after, leaving) =
        (Arc::clone(&counted.started), Arc::clone(&counted.after_the_release), Arc::clone(leaving));
    let start: Start<dyn Running> = Arc::new(move || {
        if starts.fetch_add(1, Ordering::SeqCst) == 1 {
            after.store(leaving.ended(), Ordering::SeqCst);
        }
        Ok(Stationed { model: Arc::new(Lingering::new(&leaving)), note: None })
    });
    let shared: Arc<dyn Clock> = Arc::<Still>::clone(clock);
    (ModelSlot::new(start, shared, starter), counted)
}

#[test]
fn a_load_asked_for_during_a_release_whose_thread_cannot_start_fails_with_the_reason() -> Tested {
    let (leaving, clock) = (Arc::new(Leaving::default()), Arc::new(Still::default()));
    let begun = Arc::new(AtomicUsize::new(0));
    let (counting, standard) = (Arc::clone(&begun), threaded());
    let starter: Starter = Arc::new(move |name, work| {
        if counting.fetch_add(1, Ordering::SeqCst) > 0 {
            return Err(std::io::Error::other("the test refuses a second start"));
        }
        standard(name, work)
    });
    let lingering = Arc::clone(&leaving);
    let start: Start<dyn Running> =
        Arc::new(move || Ok(Stationed { model: Arc::new(Lingering::new(&lingering)), note: None }));
    let shared: Arc<dyn Clock> = Arc::<Still>::clone(&clock);
    let slot = ModelSlot::new(start, shared, starter);
    drop(loaded(&slot, PATIENCE)?);
    clock.advance(IDLE);
    let resting = Arc::clone(&slot);
    let rest = std::thread::spawn(move || resting.rest(MODEL_IDLE));
    assert!(leaving.begun_within(PATIENCE));
    let during = loaded(&slot, Duration::ZERO).err().map(|fault| fault.to_string());
    assert_eq!(during.as_deref(), Some("the model is still loading"));
    leaving.allow();
    rest.join().map_err(|_panicked| "the rest panicked")?;
    let refused = "no thread could be started for the model: the test refuses a second start; \
         sift tries again in 30 s, or at once with `sift sync`";
    assert_eq!(slot.status(), ModelStatus::Failed(refused.to_owned()));
    assert_eq!(loaded(&slot, PATIENCE).err().map(|fault| fault.to_string()).as_deref(), Some(refused));
    assert_eq!(begun.load(Ordering::SeqCst), 2);
    clock.advance(Duration::from_secs(30));
    let due = "no thread could be started for the model: the test refuses a second start; \
         sift tries again with the next call that needs the model";
    assert_eq!(slot.status(), ModelStatus::Failed(due.to_owned()));
    Ok(())
}

#[test]
fn a_load_asked_for_while_the_model_is_released_starts_only_once_the_release_ended() -> Tested {
    let (leaving, clock) = (Arc::new(Leaving::default()), Arc::new(Still::default()));
    let (slot, counted) = slot(&leaving, &clock);
    drop(loaded(&slot, PATIENCE)?);
    clock.advance(IDLE);
    let resting = Arc::clone(&slot);
    let rest = std::thread::spawn(move || resting.rest(MODEL_IDLE));
    assert!(leaving.begun_within(PATIENCE));
    let during = loaded(&slot, Duration::ZERO).err().map(|fault| fault.to_string());
    assert_eq!(during.as_deref(), Some("the model is still loading"));
    assert_eq!((counted.begun.load(Ordering::SeqCst), slot.status()), (1, ModelStatus::Unloaded));
    leaving.allow();
    rest.join().map_err(|_panicked| "the rest panicked")?;
    assert_eq!(counted.begun.load(Ordering::SeqCst), 2);
    assert_eq!(loaded(&slot, PATIENCE)?.model().device, "none");
    assert_eq!(counted.started.load(Ordering::SeqCst), 2);
    assert!(counted.after_the_release.load(Ordering::SeqCst));
    Ok(())
}
