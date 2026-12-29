use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use sift_encode::{Encoder, WorkerFault};
use sift_store::failure::Failure;
use sift_sync::control::CONTROL;
use sift_sync::encode::MOST_FLIGHTS;
use sift_sync::naming::WORKER_ENDED;
use sift_sync::{Plan, Report, watched};
use sift_testkit::clock::until;
use sift_testkit::encoder::{Fake, Manner, at_hand, times};
use sift_testkit::kit::{Kit, encoded_sync};
use sift_testkit::recall::{LineRecall, lent_on};
use sift_testkit::tree::Tree;

use crate::faltering::{Falter, Faltering, Judging, SentCall, ended, word};
use crate::support::{plan, put, rows, sized, tag, vectors};

type Tested = Result<(), Box<dyn std::error::Error>>;
type TurnedAway = fn(WorkerFault) -> Falter;

const EVERY: Duration = Duration::from_millis(1);
const MANY: usize = 400;
const FEW: usize = 6;
const HUNDRED: usize = 100;
const SEGMENT: usize = 100;
const CALLED_BACK: &str = "the model is wanted elsewhere";
const UNREACHED: &str = "the agent that serves the model is gone";

pub(crate) fn fake(manner: Manner) -> Arc<Fake> {
    Arc::new(Fake::with("m", manner))
}

fn holding(count: usize) -> Result<Kit, Box<dyn std::error::Error>> {
    let kit = Kit::new()?;
    put(&kit, 0, count);
    Ok(kit)
}

pub(crate) fn synced(kit: &Kit, model: &Arc<Faltering>) -> Result<Report, Failure> {
    let encoder: Arc<dyn Encoder> = Arc::<Faltering>::clone(model);
    let planned = Plan { encoder: Some(at_hand(encoder)), ..plan(3, EVERY) };
    watched(&kit.pool, &kit.collection, Arc::<Tree>::clone(&kit.tree), planned, &|_| {})
}

pub(crate) fn worded(count: usize) -> Result<Kit, Box<dyn std::error::Error>> {
    let kit = holding(count)?;
    sized(&kit, count)?;
    Ok(kit)
}

pub(crate) fn units(passages: usize) -> u64 {
    u64::try_from(passages.saturating_mul(3)).unwrap_or(u64::MAX)
}

fn lost_below(end: usize, call: usize) -> Falter {
    if call < end { Falter::Unanswered(ended()) } else { Falter::Sound }
}

pub(crate) fn synced_at_once(kit: &Kit, model: &Arc<Faltering>, owed: u64) -> Result<Report, Failure> {
    model.inner.seam().crowd();
    std::thread::scope(|scope| {
        let running = scope.spawn(|| synced(kit, model));
        until(|| model.inner.seam().owed().last().is_some_and(|told| told.units == owed) || running.is_finished());
        model.inner.seam().relieve();
        running.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic))
    })
}

fn once_at(at: usize, falter: impl Fn() -> Falter + Send + Sync + 'static) -> Judging {
    Box::new(move |call, _| if call == at { falter() } else { Falter::Sound })
}

#[test]
fn a_call_that_ends_its_worker_is_sent_again_and_every_passage_is_encoded_once() -> Tested {
    let kit = holding(MANY)?;
    let model = Faltering::over(fake(Manner::default()), once_at(1, || Falter::Unanswered(ended())));
    let report = synced(&kit, &model)?;
    assert_eq!((report.meaning, report.encoded, report.restarts), (None, u64::try_from(MANY)?, 1));
    assert_eq!(vectors(&kit), rows(&kit));
    for number in 0..MANY {
        let text = format!("ferry {} cargo", tag(number));
        assert_eq!(times(&model.inner, &text)?, 1, "{text}");
    }
    Ok(())
}

#[test]
fn a_call_that_cannot_be_sent_because_the_worker_is_gone_is_sent_again() -> Tested {
    let kit = holding(MANY)?;
    let model = Faltering::over(fake(Manner::default()), once_at(1, || Falter::Unsent(ended())));
    let report = synced(&kit, &model)?;
    assert_eq!((report.meaning, report.encoded, report.restarts), (None, u64::try_from(MANY)?, 1));
    assert_eq!(vectors(&kit), rows(&kit));
    Ok(())
}

#[test]
fn a_piece_whose_worker_ended_runs_again_as_a_call_with_the_control_sentence() -> Tested {
    let kit = holding(3)?;
    let model = Faltering::over(fake(Manner::default()), once_at(0, || Falter::Unanswered(ended())));
    let report = synced(&kit, &model)?;
    assert_eq!((report.meaning, report.encoded, report.restarts, vectors(&kit)), (None, 3, 1, 3));
    assert_eq!(model.log.sizes(), [3, 4]);
    assert_eq!(times(&model.inner, CONTROL)?, 1);
    Ok(())
}

#[test]
fn a_passage_that_ends_its_worker_every_time_is_left_out_alone_and_a_later_sync_sends_it_once_more() -> Tested {
    let kit = holding(MANY)?;
    kit.tree.put("docs/d399.txt", "poison ferry cargo amber cedar");
    sized(&kit, SEGMENT)?;
    let whole = fake(Manner::default());
    let poison = word(&whole, "poison")?;
    let poisoned = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&poisoned);
    let judging: Judging = Box::new(move |_, sent| {
        if !sent.iter().any(|row| row.contains(&poison)) {
            return Falter::Sound;
        }
        counted.fetch_add(1, Ordering::SeqCst);
        Falter::Unanswered(ended())
    });
    let model = Faltering::over(Arc::clone(&whole), judging);
    let report = synced(&kit, &model)?;
    let (ends, all) = (poisoned.load(Ordering::SeqCst), rows(&kit));
    assert_eq!((report.meaning.as_deref(), report.numberless, vectors(&kit)), (None, 1, all));
    let reasons: Vec<&str> = report.numberless_files.iter().map(|file| file.reason.as_str()).collect();
    assert_eq!(reasons, [WORKER_ENDED]);
    assert!(ends > 3, "the batch was given up whole after {ends} ends");
    assert_eq!(report.restarts, u64::try_from(ends)?);
    assert_eq!(times(&whole, "poison ferry cargo amber cedar")?, 0);
    let again = synced(&kit, &model)?;
    assert_eq!((again.meaning, again.restarts, vectors(&kit)), (None, 1, all));
    assert_eq!(poisoned.load(Ordering::SeqCst), ends.saturating_add(1));
    Ok(())
}

#[test]
fn pieces_lost_with_one_worker_count_as_one_end_however_many_they_are() -> Tested {
    let kit = worded(FEW)?;
    let single = fake(Manner { most_rows: Some(1), ..Manner::default() });
    let model = Faltering::over(single, Box::new(|call, _| lost_below(FEW, call)));
    let report = synced_at_once(&kit, &model, units(FEW))?;
    let few = u64::try_from(FEW)?;
    assert_eq!((report.meaning, report.encoded, report.restarts, vectors(&kit)), (None, few, 1, rows(&kit)));
    Ok(())
}

#[test]
fn after_an_end_the_suspects_fly_one_at_a_time_and_nothing_else_is_sent_until_all_are_through() -> Tested {
    let kit = worded(HUNDRED)?;
    let single = fake(Manner { most_rows: Some(1), ..Manner::default() });
    let model = Faltering::over(single, Box::new(|call, _| lost_below(MOST_FLIGHTS, call)));
    let report = synced_at_once(&kit, &model, units(HUNDRED))?;
    assert_eq!((report.meaning, report.encoded, report.restarts, vectors(&kit)), (None, 100, 1, 100));
    let lost = (0..MOST_FLIGHTS).map(|beside| SentCall { rows: 1, accompanied: false, beside });
    let alone = (0..MOST_FLIGHTS * 2).map(|place| SentCall { rows: 1, accompanied: place % 2 == 1, beside: 0 });
    let others = (0..HUNDRED - MOST_FLIGHTS).map(|beside| SentCall { rows: 1, accompanied: false, beside });
    assert_eq!(model.log.sent(), lost.chain(alone).chain(others).collect::<Vec<SentCall>>());
    Ok(())
}

#[test]
fn a_passage_that_ran_alone_and_ended_its_worker_three_times_is_left_out_and_the_others_are_encoded() -> Tested {
    let kit = Kit::new()?;
    put(&kit, 0, HUNDRED);
    kit.tree.put("docs/d050.txt", "poison");
    sized(&kit, HUNDRED)?;
    let single = fake(Manner { most_rows: Some(1), ..Manner::default() });
    let poison = word(&single, "poison")?;
    let judging: Judging = Box::new(move |call, sent| {
        let poisoned = sent.iter().any(|row| row.contains(&poison));
        if call < MOST_FLIGHTS || poisoned { Falter::Unanswered(ended()) } else { Falter::Sound }
    });
    let model = Faltering::over(Arc::clone(&single), judging);
    let report = synced_at_once(&kit, &model, units(HUNDRED).saturating_sub(2))?;
    assert_eq!((report.meaning, report.numberless), (None, 1));
    let mut encoded = 0;
    for number in (0..HUNDRED).filter(|number| *number != 50) {
        encoded += times(&single, &format!("ferry {} cargo", tag(number)))?;
    }
    assert_eq!(encoded, u64::try_from(HUNDRED - 1)?);
    let working: Arc<dyn Encoder> = fake(Manner::default());
    let again = encoded_sync(&kit, &working, EVERY)?;
    assert_eq!((again.meaning, again.restarts, vectors(&kit)), (None, 0, rows(&kit)));
    Ok(())
}

#[test]
fn a_suspect_the_model_had_no_room_for_stays_a_suspect_and_runs_alone_again() -> Tested {
    let crowded: [TurnedAway; 2] = [Falter::Unanswered, Falter::Unsent];
    for turned_away in crowded {
        let kit = worded(4)?;
        let paired = fake(Manner { most_rows: Some(2), ..Manner::default() });
        let judging: Judging = Box::new(move |call, _| match call {
            2 => turned_away(WorkerFault::Crowded),
            _ => lost_below(2, call),
        });
        let model = Faltering::over(paired, judging);
        let report = synced_at_once(&kit, &model, units(4))?;
        assert_eq!((report.meaning, report.encoded, report.restarts, vectors(&kit)), (None, 4, 1, 4));
        let sent = model.log.sent();
        let first = |beside| SentCall { rows: 2, accompanied: false, beside };
        let alone = SentCall { rows: 2, accompanied: true, beside: 0 };
        assert_eq!(sent, [vec![first(0), first(1)], vec![alone; 5]].concat());
    }
    Ok(())
}

#[test]
fn the_calls_in_flight_land_in_the_order_they_were_sent() -> Tested {
    let kit = holding(HUNDRED)?;
    let model =
        Faltering::over(fake(Manner { most_rows: Some(1), ..Manner::default() }), Box::new(|_, _| Falter::Sound));
    let report = synced(&kit, &model)?;
    assert_eq!((report.meaning, report.encoded), (None, u64::try_from(HUNDRED)?));
    assert_eq!(model.log.landed(), (0..HUNDRED).collect::<Vec<usize>>());
    Ok(())
}

#[test]
fn a_model_that_cannot_be_reached_ends_the_round_at_once_with_that_reason() -> Tested {
    let kit = holding(3)?;
    let gone = || Falter::Unanswered(WorkerFault::Unreachable(UNREACHED.to_owned()));
    let model = Faltering::over(fake(Manner::default()), once_at(0, gone));
    let report = synced(&kit, &model)?;
    assert_eq!((report.meaning.as_deref(), report.restarts, vectors(&kit)), (Some(UNREACHED), 0, 0));
    assert_eq!(model.log.sizes(), [3]);
    Ok(())
}

#[test]
fn a_call_that_the_model_had_no_room_to_take_is_sent_again_unchanged_and_counts_as_no_end() -> Tested {
    let kit = holding(3)?;
    let crowded = || Falter::Unanswered(WorkerFault::Crowded);
    let model = Faltering::over(fake(Manner::default()), once_at(0, crowded));
    let report = synced(&kit, &model)?;
    assert_eq!((report.meaning, report.encoded, report.restarts, vectors(&kit)), (None, 3, 0, 3));
    assert_eq!(model.log.sizes(), [3, 3]);
    Ok(())
}

#[test]
fn a_call_that_finds_no_room_while_others_are_out_is_sent_again_beside_them() -> Tested {
    let kit = worded(FEW)?;
    let single = fake(Manner { most_rows: Some(1), ..Manner::default() });
    let model = Faltering::over(single, once_at(0, || Falter::Unanswered(WorkerFault::Crowded)));
    let report = synced_at_once(&kit, &model, units(FEW))?;
    let few = u64::try_from(FEW)?;
    assert_eq!((report.meaning, report.encoded, report.restarts, vectors(&kit)), (None, few, 0, rows(&kit)));
    let sent = (0..FEW).chain([FEW - 1]).map(|beside| SentCall { rows: 1, accompanied: false, beside });
    assert_eq!(model.log.sent(), sent.collect::<Vec<SentCall>>());
    Ok(())
}

#[test]
fn a_round_called_back_amid_a_retrial_ends_and_encodes_nothing_more() -> Tested {
    let kit = holding(3)?;
    let line = Arc::new(LineRecall::default());
    let called = Arc::clone(&line);
    let judging: Judging = Box::new(move |_, _| {
        called.begin(CALLED_BACK);
        Falter::Unanswered(ended())
    });
    let model = Faltering::over(fake(Manner::default()), judging);
    let encoder: Arc<dyn Encoder> = Arc::<Faltering>::clone(&model);
    let planned = Plan { encoder: Some(lent_on(&line, encoder)), ..plan(3, EVERY) };
    let report = watched(&kit.pool, &kit.collection, Arc::<Tree>::clone(&kit.tree), planned, &|_| {})?;
    assert_eq!((report.meaning.as_deref(), report.restarts, vectors(&kit)), (Some(CALLED_BACK), 1, 0));
    assert_eq!(model.log.sizes(), [3]);
    Ok(())
}
