use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_encode::{Encoder, Running};
use sift_store::failure::Failure;
use sift_sync::encode::borne_ends;
use sift_sync::promise::{Lent, Promised};
use sift_sync::{Plan, Report, watched};
use sift_testkit::encoder::{Fake, Manner, times};
use sift_testkit::kit::{Kit, encoded_sync};
use sift_testkit::tree::Tree;

use crate::support::{plan, put, rows, tag, vectors};

type Tested = Result<(), Box<dyn std::error::Error>>;

const EVERY: Duration = Duration::from_millis(1);
const MANY: usize = 400;
const LOADING_LOOKS: u64 = 2;
const UNRENEWED: &str = "the model failed and was not started anew";
const CALLED_BACK: &str = "the model is wanted elsewhere";
const ANOTHER: &str = "what came in its place is broken too, or another model";

type Next = Result<Arc<Fake>, String>;

pub(crate) struct Line {
    waiting: Mutex<VecDeque<Next>>,
    serving: Mutex<Option<Arc<Fake>>>,
    looks: AtomicU64,
    started: AtomicU64,
}

impl Line {
    pub(crate) fn of(waiting: Vec<Next>) -> Arc<Self> {
        let waiting = Mutex::new(waiting.into());
        Arc::new(Self { waiting, serving: Mutex::default(), looks: AtomicU64::new(0), started: AtomicU64::new(0) })
    }

    fn started(&self) -> u64 {
        self.started.load(Ordering::SeqCst)
    }
}

impl Promised<dyn Encoder> for Line {
    fn lent(&self, _patience: Duration) -> Lent<dyn Encoder> {
        let mut serving = locked(&self.serving);
        if let Some(whole) = serving.as_ref().filter(|held| held.broken().is_none()) {
            let lent: Arc<dyn Encoder> = Arc::<Fake>::clone(whole);
            return Lent::Ready(lent);
        }
        if serving.is_some() && self.looks.fetch_add(1, Ordering::SeqCst) < LOADING_LOOKS {
            return Lent::Loading;
        }
        let next = locked(&self.waiting).pop_front();
        match next {
            Some(Ok(next)) => {
                self.started.fetch_add(1, Ordering::SeqCst);
                *serving = Some(Arc::clone(&next));
                Lent::Ready(next)
            }
            Some(Err(why)) => Lent::Failed(why),
            None => Lent::Failed("the line of encoders is empty".to_owned()),
        }
    }
}

pub(crate) fn fake(manner: Manner) -> Arc<Fake> {
    Arc::new(Fake::with("m", manner))
}

fn whole() -> Arc<Fake> {
    fake(Manner::default())
}

fn ending_at(call: u64) -> Arc<Fake> {
    fake(Manner { ending_at: Some(call), ..Manner::default() })
}

pub(crate) fn synced(kit: &Kit, line: &Arc<Line>) -> Result<Report, Failure> {
    let promised: Arc<dyn Promised<dyn Encoder>> = Arc::<Line>::clone(line);
    let planned = Plan { encoder: Some(promised), ..plan(3, EVERY) };
    watched(&kit.pool, &kit.collection, Arc::<Tree>::clone(&kit.tree), planned, &|_| {})
}

fn many() -> Result<Kit, Box<dyn std::error::Error>> {
    let kit = Kit::new()?;
    put(&kit, 0, MANY);
    Ok(kit)
}

#[test]
fn a_worker_that_ends_once_is_started_anew_and_every_passage_is_encoded_once() -> Tested {
    let kit = many()?;
    let (first, second) = (ending_at(1), whole());
    let line = Line::of(vec![Ok(Arc::clone(&first)), Ok(Arc::clone(&second))]);
    let report = synced(&kit, &line)?;
    let wanted = u64::try_from(MANY)?;
    assert_eq!((report.meaning, report.encoded, report.restarts), (None, wanted, 1));
    assert_eq!((vectors(&kit), line.started()), (rows(&kit), 2));
    for number in 0..MANY {
        let text = format!("ferry {} cargo", tag(number));
        assert_eq!(times(&first, &text)?.saturating_add(times(&second, &text)?), 1, "{text}");
    }
    Ok(())
}

#[test]
fn a_send_that_fails_because_the_worker_is_gone_is_sent_again_to_a_new_one() -> Tested {
    let kit = many()?;
    let closed = fake(Manner { closed_from: Some(1), ..Manner::default() });
    let line = Line::of(vec![Ok(closed), Ok(whole())]);
    let report = synced(&kit, &line)?;
    assert_eq!((report.meaning, report.encoded, report.restarts), (None, u64::try_from(MANY)?, 1));
    assert_eq!(vectors(&kit), rows(&kit));
    Ok(())
}

#[test]
fn a_batch_that_fails_three_times_ends_the_round_with_what_it_has_and_the_next_sync_goes_on() -> Tested {
    let kit = many()?;
    let line = Line::of(vec![Ok(ending_at(1)), Ok(ending_at(0)), Ok(ending_at(0)), Ok(whole())]);
    let report = synced(&kit, &line)?;
    let said = "the model failed on the same batch 3 times, though it was started anew in between: what is encoded is kept \
                and the next sync goes on from there (the fake encoder ended at call 0)";
    assert_eq!((report.meaning.as_deref(), report.restarts, line.started()), (Some(said), 2, 3));
    let (held, all) = (vectors(&kit), rows(&kit));
    assert!(held > 0 && held < all, "the failed round kept {held} of {all}");
    let working: Arc<dyn Encoder> = whole();
    let again = encoded_sync(&kit, &working, EVERY)?;
    assert_eq!((again.meaning, again.restarts, vectors(&kit)), (None, 0, all));
    Ok(())
}

#[test]
fn a_sync_bears_five_ends_of_its_model_and_a_long_one_an_end_in_twenty_batches() {
    assert_eq!([0, 6, 119].map(borne_ends), [5; 3]);
    assert_eq!([120, 139, 140, 20_000].map(borne_ends), [6, 6, 7, 1_000]);
}

fn restless(ends: usize) -> Arc<Line> {
    Line::of((0..ends).map(|_| Ok(ending_at(1))).chain([Ok(whole())]).collect())
}

#[test]
fn a_model_that_ends_again_and_again_over_other_batches_stops_the_round_and_says_how_often() -> Tested {
    let (borne, kit) = (many()?, many()?);
    let bearable = synced(&borne, &restless(5))?;
    assert_eq!((bearable.meaning, bearable.restarts, vectors(&borne)), (None, 5, rows(&borne)));
    let line = restless(6);
    let report = synced(&kit, &line)?;
    let said = "the model ended 6 times within 6 batches, though none of them failed for good: something is wrong with the \
                model or with what it runs on; what is encoded is kept and the next sync goes on from there (the fake \
                encoder ended at call 1)";
    assert_eq!((report.meaning.as_deref(), report.restarts, line.started()), (Some(said), 5, 6));
    let (held, all) = (vectors(&kit), rows(&kit));
    assert!(held > 0 && held < all, "the stopped round kept {held} of {all}");
    let working: Arc<dyn Encoder> = whole();
    let again = encoded_sync(&kit, &working, EVERY)?;
    assert_eq!((again.meaning, again.restarts, vectors(&kit)), (None, 0, all));
    Ok(())
}

#[test]
fn a_worker_that_cannot_be_started_anew_ends_the_round_at_once_with_that_cause() -> Tested {
    let kit = many()?;
    let line = Line::of(vec![Ok(ending_at(1)), Err("the model did not start: no memory is left".to_owned())]);
    let report = synced(&kit, &line)?;
    let said = format!("{UNRENEWED}: the model did not start: no memory is left");
    assert_eq!((report.meaning, report.restarts, line.started()), (Some(said), 0, 1));
    Ok(())
}

#[test]
fn another_model_in_place_of_the_ended_worker_ends_the_round() -> Tested {
    let kit = many()?;
    let other = Arc::new(Fake::new("another"));
    let line = Line::of(vec![Ok(ending_at(1)), Ok(other)]);
    let report = synced(&kit, &line)?;
    assert_eq!((report.meaning, report.restarts), (Some(format!("{UNRENEWED}: {ANOTHER}")), 0));
    Ok(())
}

#[test]
fn an_encoder_at_hand_that_ends_has_nothing_to_come_in_its_place() -> Tested {
    let kit = many()?;
    let ending: Arc<dyn Encoder> = ending_at(1);
    let report = encoded_sync(&kit, &ending, EVERY)?;
    assert_eq!((report.meaning, report.restarts), (Some(format!("{UNRENEWED}: {ANOTHER}")), 0));
    Ok(())
}

struct Reloading {
    ending: Arc<Fake>,
    asked_anew: AtomicBool,
}

impl Promised<dyn Encoder> for Reloading {
    fn lent(&self, _patience: Duration) -> Lent<dyn Encoder> {
        let ended = self.ending.broken().is_some();
        self.asked_anew.fetch_or(ended, Ordering::SeqCst);
        if ended { Lent::Loading } else { Lent::Ready(Arc::<Fake>::clone(&self.ending)) }
    }

    fn recalled(&self) -> Option<String> {
        self.asked_anew.load(Ordering::SeqCst).then(|| CALLED_BACK.to_owned())
    }
}

#[test]
fn a_round_called_back_while_a_new_worker_loads_ends_without_waiting_for_it() -> Tested {
    let kit = many()?;
    let reloading = Reloading { ending: ending_at(1), asked_anew: AtomicBool::new(false) };
    let planned = Plan { encoder: Some(Arc::new(reloading)), ..plan(3, EVERY) };
    let report = watched(&kit.pool, &kit.collection, Arc::<Tree>::clone(&kit.tree), planned, &|_| {})?;
    assert_eq!((report.meaning.as_deref(), report.restarts), (Some(CALLED_BACK), 0));
    assert!(vectors(&kit) < rows(&kit));
    Ok(())
}
