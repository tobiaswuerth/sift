use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_encode::{Encoder, LinkLost, WorkerFault};
use sift_proto::page::Picture;
use sift_store::failure::Failure;
use sift_sync::naming::AGENT_LOST;
use sift_sync::{AgentLosses, Heard, PagesEntered, Plan, Report, watched};
use sift_testkit::clock::until;
use sift_testkit::encoder::{Manner, at_hand};
use sift_testkit::kit::Kit;
use sift_testkit::reader::{PageLot, pictured};
use sift_testkit::tree::Tree;

use crate::faltering::{Falter, Faltering, Judging, ended};
use crate::reading_rig::{
    ReadingRig, all, asked, back, begun, ended as ended_reading, failed, held as held_files, pages_of, reading_rig,
    refusals, stored, texts, texts_of, why_it_failed,
};
use crate::retrials::{fake, synced_at_once, units, worded};
use crate::support::{plan, vectors};

type Tested = Result<(), Box<dyn std::error::Error>>;
type LossesHeard = Arc<Mutex<Vec<Option<AgentLosses>>>>;

const AGENT: &str = "far.example:7";
const MANY: u32 = 7;
const MANY_LOOKS: usize = 5;
const ONE_OF_TWO: PagesEntered = PagesEntered { read: 1, cut: 0, refused: 1 };
const CONTROL_SIDE: u32 = 64;
const HOUR: Duration = Duration::from_secs(3_600);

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
    let planned = Plan { encoder: Some(at_hand(encoder)), ..plan(3, HOUR) };
    let hear = |one: Heard| {
        if let Heard::Losses(losses) = one {
            locked(heard).push(losses);
        }
    };
    watched(&kit.pool, &kit.collection, Arc::<Tree>::clone(&kit.tree), planned, &hear)
}

#[test]
fn a_passage_lost_with_an_agent_three_times_and_once_more_alone_is_left_out_and_the_sync_ends_well() -> Tested {
    let turned: [fn(WorkerFault) -> Falter; 2] = [Falter::Unanswered, Falter::Unsent];
    for turn in turned {
        let kit = worded(1)?;
        let judging: Judging = Box::new(move |call, _| turn(lost(u64::try_from(call).unwrap_or(u64::MAX))));
        let model = Faltering::over(fake(Manner::default()), judging);
        let report = listened(&kit, &model, &LossesHeard::default())?;
        let reasons: Vec<&str> = report.numberless_files.iter().map(|file| file.reason.as_str()).collect();
        assert_eq!(reasons, [AGENT_LOST]);
        assert_eq!((report.meaning, report.numberless, report.restarts), (None, 1, 4));
        assert_eq!(model.log.sent().len(), 4);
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
    let rig = scanned(2)?;
    turned_away(&rig, &[1, 2], 1)?;
    turned_away(&rig, &[1], 2)?;
    let told = rig.read()?;
    assert_eq!((told.reading.entered, told.reading.ended, told.restarts), (all(2), None, 2));
    assert_eq!(rig.links_lost.load(Ordering::SeqCst), 2);
    let ending = scanned(1)?;
    ending.lot("a.aa", 1, PageLot::Ends)?;
    ending.line.outliner.turn_away(lost(3), 1, |page| page.width() == CONTROL_SIDE);
    assert_eq!((ending.read()?.restarts, ending.links_lost.load(Ordering::SeqCst)), (1, 1));
    Ok(())
}

fn scanned(pages: u32) -> Result<ReadingRig, Box<dyn std::error::Error>> {
    let rig = reading_rig(1)?;
    rig.scanned("a.aa", pages)?;
    Ok(rig)
}

fn losses_told(rig: &ReadingRig) -> Vec<Option<AgentLosses>> {
    locked(&rig.page_losses).clone()
}

fn unread_since() -> String {
    format!("{}: no page was read since, so none is blamed and all wait", held(3, "page"))
}

#[test]
fn a_page_in_flight_at_three_losses_in_a_row_is_given_up_and_waits_while_no_other_was_read() -> Tested {
    let rig = scanned(1)?;
    turned_away(&rig, &[1, 2, 3], 1)?;
    let told = rig.read()?;
    assert_eq!((told.reading.entered, told.reading.held), (all(0), back(1, 1)));
    assert_eq!((told.reading.ended, told.restarts), (Some(failed(&unread_since())), 3));
    assert_eq!(losses_told(&rig), [Some(several(2)), None]);
    assert_eq!(held_files(&rig)?, ["a.aa"]);
    assert_eq!((rig.read()?.reading.entered, held_files(&rig)?), (all(1), Vec::new()));
    Ok(())
}

#[test]
fn a_page_lost_three_times_is_refused_with_the_agents_name_once_another_page_shows_that_it_reads() -> Tested {
    let rig = scanned(2)?;
    turned_away(&rig, &[1, 2, 3], 2)?;
    let told = rig.read()?.reading;
    assert_eq!((told.entered, told.ended, held_files(&rig)?), (ONE_OF_TWO, None, Vec::new()));
    assert_eq!(texts(&rig, "a.aa")?, texts_of("a.aa", [1]));
    assert_eq!(refusals(&rig, "a.aa")?, [format!("2: {}", held(3, "page"))]);
    Ok(())
}

struct Judged {
    told: Report,
    looks: usize,
    losses: Vec<Option<AgentLosses>>,
    kept: usize,
}

fn judged_after(faults: &[WorkerFault]) -> Result<Judged, Box<dyn std::error::Error>> {
    let rig = scanned(2)?;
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
        until(|| stored(&rig, "a.aa", [1]).is_ok_and(|kept| kept.len() == 1) || reading.is_finished());
        collected.store(true, Ordering::SeqCst);
        ended_reading(reading)
    })?;
    let kept = stored(&rig, "a.aa", [1, 2])?.len();
    Ok(Judged { told, looks: looks.load(Ordering::SeqCst), losses: losses_told(&rig), kept })
}

#[test]
fn a_page_lost_three_times_is_judged_by_a_page_that_was_read_once_that_look_is_answered() -> Tested {
    for faults in [vec![not_now(); 5], vec![WorkerFault::Crowded; 5], vec![lost(4), not_now(), lost(5)]] {
        let Judged { told, looks, losses, .. } = judged_after(&faults)?;
        assert_eq!((told.reading.entered, told.reading.ended), (ONE_OF_TWO, None), "{faults:?}");
        assert_eq!(Some(looks), faults.len().checked_add(2), "{faults:?}");
        assert_eq!(losses.last(), Some(&None), "{faults:?}");
    }
    Ok(())
}

#[test]
fn a_page_that_was_read_and_is_then_lost_three_times_ends_the_reading_and_blames_no_page() -> Tested {
    let Judged { told, looks, losses, kept } = judged_after(&[lost(4), lost(5), not_now(), lost(6), lost(7)])?;
    assert_eq!((told.reading.entered, told.reading.held, kept), (all(0), back(1, 1), 1));
    assert_eq!(told.reading.ended, Some(failed(&unread_since())));
    assert_eq!((looks, told.restarts), (5, 6));
    let (twice, thrice) = (Some(several(2)), Some(several(3)));
    assert_eq!(losses, [twice.clone(), None, twice, thrice]);
    Ok(())
}

#[test]
fn a_page_read_after_two_losses_leaves_the_count_at_nothing_and_the_reading_goes_on() -> Tested {
    let rig = scanned(1)?;
    turned_away(&rig, &[1, 2], 1)?;
    let told = rig.read()?;
    assert_eq!((told.reading.entered, told.reading.ended, told.restarts), (all(1), None, 2));
    assert_eq!(losses_told(&rig), [Some(several(2)), None]);
    Ok(())
}

#[test]
fn three_losses_of_different_pages_end_nothing() -> Tested {
    let rig = scanned(3)?;
    for (link, page) in [(1, 1), (2, 2), (3, 3)] {
        turned_away(&rig, &[link], page)?;
    }
    let told = rig.read()?;
    assert_eq!((told.reading.entered, told.reading.ended, told.restarts), (all(3), None, 3));
    assert_eq!(losses_told(&rig), []);
    Ok(())
}

#[test]
fn a_page_that_is_put_off_is_looked_at_again_without_a_try() -> Tested {
    let rig = scanned(1)?;
    rig.line.outliner.turn_away(not_now(), usize::try_from(MANY)?, |_| true);
    let told = rig.read()?;
    assert_eq!((told.reading.entered, told.reading.ended, told.restarts), (all(1), None, 0));
    Ok(())
}

#[test]
fn a_blank_page_put_off_waits_and_one_lost_with_the_agent_proves_nothing_and_neither_blames_a_page() -> Tested {
    for (fault, times) in [(not_now(), 3), (lost(1), usize::MAX)] {
        let rig = scanned(1)?;
        rig.lot("a.aa", 1, PageLot::Ends)?;
        rig.line.outliner.turn_away(fault, times, |page| page.width() == CONTROL_SIDE);
        let told = rig.read()?.reading;
        let why = why_it_failed(&told);
        assert!(why.starts_with("the reading model ended on every page it had to write for"), "{why}");
        assert_eq!((told.entered, held_files(&rig)?), (all(0), vec!["a.aa".to_owned()]));
    }
    Ok(())
}

#[test]
fn a_region_that_is_put_off_or_lost_is_asked_again_and_a_loss_of_it_counts_for_its_page() -> Tested {
    for (faults, losses) in
        [(vec![not_now(); 3], vec![]), (vec![lost(1), not_now(), lost(2)], vec![Some(several(2)), None])]
    {
        let rig = scanned(1)?;
        let page = pictured("a.aa", 1).map_err(|_damaged| "a picture of a page")?;
        locked(&rig.line.decoder.turned_at).insert(page.pixels().to_vec(), faults);
        let told = rig.read()?;
        assert_eq!((told.reading.entered, told.reading.ended), (all(1), None));
        assert_eq!((losses_told(&rig), asked(&rig)), (losses, pages_of("a.aa", [1])));
    }
    Ok(())
}

#[test]
fn a_region_whose_answer_is_that_it_cannot_be_read_just_now_is_asked_again_without_a_try() -> Tested {
    let rig = scanned(1)?;
    *locked(&rig.line.decoder.answered) = vec![not_now(); 5];
    let told = rig.read()?;
    assert_eq!((told.reading.entered, told.reading.ended, told.restarts), (all(1), None, 0));
    assert_eq!(rig.line.decoder.asked.load(Ordering::SeqCst), 6);
    Ok(())
}

#[test]
fn a_region_is_not_asked_for_while_its_decoder_has_no_room_and_is_once_it_has() -> Tested {
    let rig = scanned(1)?;
    let decoder = &rig.line.decoder;
    decoder.seam().crowd();
    let (told, asked_early) = std::thread::scope(|scope| {
        let reading = begun(scope, &rig);
        until(|| decoder.stood.load(Ordering::SeqCst) > MANY_LOOKS || reading.is_finished());
        let asked_early = decoder.asked.load(Ordering::SeqCst);
        decoder.seam().relieve();
        ended_reading(reading).map(|told| (told, asked_early))
    })?;
    assert_eq!((told.reading.entered, asked_early, decoder.asked.load(Ordering::SeqCst)), (all(1), 0, 1));
    Ok(())
}

#[test]
fn a_page_whose_layout_was_put_off_is_not_asked_for_again_while_the_model_has_no_room() -> Tested {
    let rig = scanned(1)?;
    let outliner = &rig.line.outliner;
    let crowding = Arc::clone(outliner);
    outliner.turn_away(not_now(), 1, move |_| {
        crowding.seam().crowd();
        true
    });
    let (told, looked) = std::thread::scope(|scope| {
        let reading = begun(scope, &rig);
        until(|| !outliner.looked().is_empty() || reading.is_finished());
        let stood = outliner.stood();
        until(|| outliner.stood() > stood + MANY_LOOKS || reading.is_finished());
        let looked = outliner.looked().len();
        outliner.seam().relieve();
        ended_reading(reading).map(|told| (told, looked))
    })?;
    assert_eq!((told.reading.entered, looked, outliner.looked().len()), (all(1), 1, 2));
    Ok(())
}
