use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_core::time::Clock;
use sift_encode::{Encoder, LinkLost, WorkerFault};
use sift_proto::page::Picture;
use sift_store::failure::Failure;
use sift_sync::{AgentLosses, Heard, PagesReport, Plan, Report, watched};
use sift_testkit::clock::{Still, until};
use sift_testkit::drawer::DrawLot;
use sift_testkit::encoder::{Manner, at_hand};
use sift_testkit::kit::Kit;
use sift_testkit::reader::{PageLot, pictured};
use sift_testkit::tree::Tree;

use crate::faltering::{Falter, Faltering, Judging, ended};
use crate::reading_ends::{begun, ended as reading_ended};
use crate::reading_rig::{ReadingRig, reading_rig};
use crate::retrials::{fake, synced_at_once, units, worded};
use crate::support::{plan, vectors};

type Tested = Result<(), Box<dyn std::error::Error>>;
type LossesHeard = Arc<Mutex<Vec<Option<AgentLosses>>>>;

const AGENT: &str = "far.example:7";
const MANY: u32 = 7;
const CONTROL_SIDE: u32 = 64;
const EVERY: Duration = Duration::from_millis(1);

fn lost(link: u64) -> WorkerFault {
    WorkerFault::Lost(LinkLost { agent: AGENT.to_owned(), link })
}

fn several(times: u32) -> AgentLosses {
    AgentLosses { agent: AGENT.to_owned(), times }
}

fn held(times: u32, what: &str) -> String {
    format!("the agent at {AGENT} was lost {times} times while it held the same {what}")
}

fn turned_away(rig: &ReadingRig, links: &[u64], number: u32) -> Tested {
    for link in links {
        let page = pictured("a.aa", number).map_err(|_damaged| "a picture of a page")?;
        rig.line.outliner.turn_away(lost(*link), 1, move |seen| seen.pixels() == page.pixels());
    }
    Ok(())
}

fn not_now() -> WorkerFault {
    WorkerFault::NotNow("the agent does not answer".to_owned())
}

fn listened(kit: &Kit, model: &Arc<Faltering>, heard: &LossesHeard) -> Result<Report, Failure> {
    let encoder: Arc<dyn Encoder> = Arc::<Faltering>::clone(model);
    let planned = Plan { encoder: Some(at_hand(encoder)), ..plan(3, EVERY) };
    let hear = |one: Heard| {
        if let Heard::Losses(losses) = one {
            locked(heard).push(losses);
        }
    };
    watched(&kit.pool, &kit.collection, Arc::<Tree>::clone(&kit.tree), planned, &hear)
}

#[test]
fn a_batch_in_flight_at_three_losses_in_a_row_is_given_up_and_the_agent_is_named() -> Tested {
    let turned: [fn(WorkerFault) -> Falter; 2] = [Falter::Unanswered, Falter::Unsent];
    for turn in turned {
        let kit = worded(1)?;
        let judging: Judging = Box::new(move |call, _| turn(lost(u64::try_from(call).unwrap_or(u64::MAX))));
        let model = Faltering::over(fake(Manner::default()), judging);
        let report = listened(&kit, &model, &LossesHeard::default())?;
        let said = format!("{}: what is encoded is kept and the next sync goes on from there", held(3, "passages"));
        assert_eq!((report.meaning, report.encoded, report.restarts), (Some(said), 0, 3));
        assert_eq!(model.log.sent().len(), 3);
    }
    Ok(())
}

#[test]
fn a_batch_answered_after_two_losses_leaves_the_count_at_nothing_and_the_sync_goes_on() -> Tested {
    let kit = worded(2)?;
    let heard = LossesHeard::default();
    let hearing = Arc::clone(&heard);
    let judging: Judging = Box::new(move |call, _| match call {
        0 | 1 | 4 => Falter::Unanswered(lost(u64::try_from(call).unwrap_or(u64::MAX))),
        3 => {
            until(|| locked(&hearing).last() == Some(&None));
            Falter::Unanswered(lost(3))
        }
        _ => {
            until(|| locked(&hearing).last() == Some(&Some(several(2))));
            Falter::Sound
        }
    });
    let model = Faltering::over(fake(Manner { most_rows: Some(1), ..Manner::default() }), judging);
    model.hold_room(1);
    let report = listened(&kit, &model, &heard)?;
    assert_eq!((report.meaning, report.encoded, report.restarts), (None, 2, 4));
    assert_eq!(locked(&heard).get(..2), Some(&[Some(several(2)), None][..]));
    Ok(())
}

#[test]
fn three_losses_of_different_batches_end_nothing() -> Tested {
    let kit = worded(3)?;
    let judging: Judging = Box::new(|call, _| match call {
        0 | 2 | 4 => Falter::Unanswered(lost(u64::try_from(call).unwrap_or(u64::MAX))),
        _ => Falter::Sound,
    });
    let model = Faltering::over(fake(Manner { most_rows: Some(1), ..Manner::default() }), judging);
    model.hold_room(1);
    let heard = LossesHeard::default();
    let report = listened(&kit, &model, &heard)?;
    assert_eq!((report.meaning, report.encoded, report.restarts), (None, 3, 3));
    assert_eq!(*locked(&heard), []);
    Ok(())
}

#[test]
fn batches_lost_with_one_link_are_one_loss_and_a_single_loss_is_not_told_as_several() -> Tested {
    let kit = worded(4)?;
    let paired = fake(Manner { most_rows: Some(2), ..Manner::default() });
    let judging: Judging = Box::new(|call, _| if call < 2 { Falter::Unanswered(lost(9)) } else { Falter::Sound });
    let model = Faltering::over(paired, judging);
    let report = synced_at_once(&kit, &model, units(4))?;
    assert_eq!((report.meaning, report.encoded, report.restarts, vectors(&kit)), (None, 4, 1, 4));
    assert!(model.log.sent().iter().all(|sent| !sent.accompanied), "{:?}", model.log.sent());
    Ok(())
}

#[test]
fn a_batch_whose_first_call_is_answered_each_time_still_counts_its_losses() -> Tested {
    let kit = worded(2)?;
    let heard = LossesHeard::default();
    let hearing = Arc::clone(&heard);
    let judging: Judging = Box::new(move |call, _| match call {
        0 => Falter::Unanswered(ended()),
        2 | 4 => Falter::Unanswered(lost(u64::try_from(call).unwrap_or(u64::MAX))),
        5 => {
            until(|| locked(&hearing).contains(&Some(several(2))));
            Falter::Sound
        }
        _ => Falter::Sound,
    });
    let model = Faltering::over(fake(Manner { most_rows: Some(2), ..Manner::default() }), judging);
    let report = listened(&kit, &model, &heard)?;
    assert_eq!((report.meaning, report.encoded, report.restarts), (None, 2, 3));
    Ok(())
}

#[test]
fn a_batch_that_is_put_off_waits_and_counts_for_nothing() -> Tested {
    let kit = worded(1)?;
    let judging: Judging = Box::new(|call, _| match call {
        0..=3 => Falter::Unsent(not_now()),
        4..=7 => Falter::Unanswered(not_now()),
        _ => Falter::Sound,
    });
    let model = Faltering::over(fake(Manner::default()), judging);
    let heard = LossesHeard::default();
    let report = listened(&kit, &model, &heard)?;
    assert_eq!((report.meaning, report.encoded, report.restarts), (None, 1, 0));
    assert_eq!(*locked(&heard), []);
    Ok(())
}

#[test]
fn each_link_lost_while_pages_are_read_counts_once_from_the_first_on_also_under_a_blank_page() -> Tested {
    let rig = reading_rig(1)?;
    rig.scanned("a.aa", 2)?;
    rig.kit.sync()?;
    turned_away(&rig, &[1, 2], 1)?;
    turned_away(&rig, &[1], 2)?;
    let told = rig.read()?;
    assert_eq!((told.read, told.restarts, told.ended), (2, 2, None));
    let mut counts: Vec<u64> = locked(&rig.heard).iter().map(|heard| heard.restarts).collect();
    counts.dedup();
    assert_eq!(counts, [1, 2]);
    let ending = scanned()?;
    ending.lot("a.aa", 1, PageLot::Ends)?;
    ending.line.outliner.turn_away(lost(3), 1, |page| page.width() == CONTROL_SIDE);
    assert_eq!(ending.read()?.restarts, 1);
    Ok(())
}

fn scanned() -> Result<ReadingRig, Box<dyn std::error::Error>> {
    let rig = reading_rig(1)?;
    rig.scanned("a.aa", 1)?;
    rig.kit.sync()?;
    Ok(rig)
}

fn losses_told(rig: &ReadingRig) -> Vec<Option<AgentLosses>> {
    let mut heard: Vec<Option<AgentLosses>> = locked(&rig.heard).iter().map(|heard| heard.losses.clone()).collect();
    heard.dedup();
    heard
}

#[test]
fn a_page_in_flight_at_three_losses_in_a_row_is_given_up_and_waits_while_no_other_was_read() -> Tested {
    let rig = scanned()?;
    turned_away(&rig, &[1, 2, 3], 1)?;
    let told = rig.read()?;
    let said = format!("{}: no page was read since, so none is blamed and all wait", held(3, "page"));
    assert_eq!((told.read, told.refused, told.ended, rig.waiting()), (0, 0, Some(said), 1));
    assert_eq!(told.restarts, 3);
    assert_eq!(losses_told(&rig), [None, Some(several(2)), None]);
    assert_eq!(rig.read()?.read, 1);
    Ok(())
}

#[test]
fn a_page_lost_three_times_is_refused_with_the_agents_name_once_another_page_shows_that_it_reads() -> Tested {
    let rig = reading_rig(1)?;
    rig.scanned("a.aa", 2)?;
    rig.kit.sync()?;
    turned_away(&rig, &[1, 2, 3], 2)?;
    let told = rig.read()?;
    assert_eq!((told.read, told.refused, told.ended, rig.waiting()), (1, 1, None, 0));
    assert_eq!(rig.texts("a.aa")?, ["1: a.aa text 1".to_owned(), format!("2 refused: {}", held(3, "page"))]);
    Ok(())
}

struct Judged {
    told: PagesReport,
    looks: usize,
    losses: Vec<Option<AgentLosses>>,
    waiting: u64,
}

fn judged_after(faults: &[WorkerFault]) -> Result<Judged, Box<dyn std::error::Error>> {
    let clock = Arc::new(Still::default());
    let ticking: Arc<dyn Clock> = Arc::<Still>::clone(&clock);
    let rig = ReadingRig::timed(1, ticking)?;
    rig.scanned("a.aa", 2)?;
    rig.kit.sync()?;
    let shown = |number| pictured("a.aa", number).map_err(|_damaged| "a picture of a page");
    let (witness, doubted) = (shown(1)?, shown(2)?);
    let (looks, collected) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicBool::new(false)));
    let (looked, shut) = (Arc::clone(&looks), Arc::clone(&collected));
    let read = witness.clone();
    let count = move |page: &Picture| {
        looked.fetch_add(usize::from(page.pixels() == read.pixels()), Ordering::SeqCst);
        page.pixels() == doubted.pixels() && !shut.load(Ordering::SeqCst)
    };
    rig.line.outliner.turn_away(not_now(), usize::MAX, count);
    turned_away(&rig, &[1, 2, 3], 2)?;
    for fault in faults {
        let (seen, page) = (Arc::clone(&looks), witness.clone());
        let judging = move |look: &Picture| look.pixels() == page.pixels() && seen.load(Ordering::SeqCst) > 1;
        rig.line.outliner.turn_away(fault.clone(), 1, judging);
    }
    let told = std::thread::scope(|scope| {
        let reading = begun(scope, &rig);
        until(|| {
            clock.advance(Duration::from_secs(1));
            locked(&rig.heard).last().is_some_and(|heard| heard.read == 1)
        });
        collected.store(true, Ordering::SeqCst);
        reading_ended(reading)
    })?;
    Ok(Judged { told, looks: looks.load(Ordering::SeqCst), losses: losses_told(&rig), waiting: rig.waiting() })
}

#[test]
fn a_page_lost_three_times_is_judged_by_a_page_that_was_read_once_that_look_is_answered() -> Tested {
    for faults in [vec![not_now(); 5], vec![WorkerFault::Crowded; 5], vec![lost(4), not_now(), lost(5)]] {
        let Judged { told, looks, losses, waiting } = judged_after(&faults)?;
        assert_eq!((told.read, told.refused, told.ended, waiting), (1, 1, None, 0), "{faults:?}");
        assert_eq!(Some(looks), faults.len().checked_add(2), "{faults:?}");
        assert_eq!(losses.last(), Some(&None), "{faults:?}");
    }
    Ok(())
}

#[test]
fn a_page_that_was_read_and_is_then_lost_three_times_ends_the_reading_and_blames_no_page() -> Tested {
    let Judged { told, looks, losses, waiting } = judged_after(&[lost(4), lost(5), not_now(), lost(6), lost(7)])?;
    let reason = format!("{}: no page was read since, so none is blamed and all wait", held(3, "page"));
    assert_eq!((told.read, told.refused, told.ended, waiting), (1, 0, Some(reason), 1));
    assert_eq!((looks, told.restarts), (5, 6));
    let (twice, thrice) = (Some(several(2)), Some(several(3)));
    assert_eq!(losses, [None, twice.clone(), None, twice, thrice]);
    Ok(())
}

#[test]
fn a_page_lost_twice_that_then_needs_no_look_is_counted_no_more() -> Tested {
    let blank = || DrawLot::Blank;
    let like = || DrawLot::Like { file: "b.aa".to_owned(), number: 1 };
    let undrawn = || DrawLot::Undrawn("is damaged".to_owned());
    let lots: [(fn() -> DrawLot, u64); 3] = [(blank, 0), (like, 0), (undrawn, 1)];
    for (lot, refused) in lots {
        let rig = reading_rig(1)?;
        rig.scanned("b.aa", 1)?;
        rig.kit.sync()?;
        assert_eq!(rig.read()?.read, 1);
        rig.scanned("a.aa", 1)?;
        rig.kit.sync()?;
        locked(&rig.heard).clear();
        turned_away(&rig, &[1], 1)?;
        let (page, drawer) = (pictured("a.aa", 1).map_err(|_damaged| "a picture of a page")?, Arc::clone(&rig.drawer));
        let second = move |seen: &Picture| {
            let lost = seen.pixels() == page.pixels();
            if lost {
                drawer.page("a.aa", 1, lot());
            }
            lost
        };
        rig.line.outliner.turn_away(lost(2), 1, second);
        let told = rig.read()?;
        assert_eq!((told.refused, told.ended, told.restarts, rig.waiting()), (refused, None, 2, 0));
        assert_eq!(losses_told(&rig), [None, Some(several(2)), None]);
    }
    Ok(())
}

#[test]
fn a_page_read_after_two_losses_leaves_the_count_at_nothing_and_the_reading_goes_on() -> Tested {
    let rig = scanned()?;
    turned_away(&rig, &[1, 2], 1)?;
    let told = rig.read()?;
    assert_eq!((told.read, told.refused, told.ended, told.restarts), (1, 0, None, 2));
    assert_eq!(losses_told(&rig), [None, Some(several(2)), None]);
    Ok(())
}

#[test]
fn three_losses_of_different_pages_end_nothing() -> Tested {
    let rig = reading_rig(1)?;
    rig.scanned("a.aa", 3)?;
    rig.kit.sync()?;
    for (link, page) in [(1, 1), (2, 2), (3, 3)] {
        turned_away(&rig, &[link], page)?;
    }
    let told = rig.read()?;
    assert_eq!((told.read, told.refused, told.ended, rig.waiting()), (3, 0, None, 0));
    assert_eq!((told.restarts, losses_told(&rig)), (3, vec![None]));
    Ok(())
}

#[test]
fn a_page_that_is_put_off_is_looked_at_again_without_a_try() -> Tested {
    let rig = scanned()?;
    rig.line.outliner.turn_away(not_now(), usize::try_from(MANY)?, |_| true);
    let told = rig.read()?;
    assert_eq!((told.read, told.refused, told.ended, rig.waiting()), (1, 0, None, 0));
    Ok(())
}

#[test]
fn a_blank_page_put_off_or_lost_with_the_agent_proves_nothing_and_blames_no_page() -> Tested {
    for fault in [not_now(), lost(1)] {
        let rig = scanned()?;
        rig.lot("a.aa", 1, PageLot::Ends)?;
        rig.line.outliner.turn_away(fault, usize::MAX, |page| page.width() == CONTROL_SIDE);
        let told = rig.read()?;
        let ended = told.ended.unwrap_or_default();
        assert!(ended.starts_with("the reading model ended on every page it had to write for"), "{ended}");
        assert_eq!((told.read, told.refused, rig.waiting()), (0, 0, 1));
    }
    Ok(())
}
