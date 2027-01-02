use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::RecvTimeoutError;
use std::thread::{ScopedJoinHandle, scope};
use std::time::Duration;

use sift_core::held::locked;
use sift_core::page::DecoderTask;
use sift_core::time::Clock;
use sift_encode::models::CropKind;
use sift_encode::{Decoder, WorkerFault};
use sift_proto::calls::{CallWork, ModelCall, OutlinedRegion};
use sift_proto::worker::ModelKind;
use sift_sched::pool::Pool;
use sift_testkit::clock::{Occurrence, Still, until};
use sift_testkit::drawer::DrawLot;
use sift_testkit::memory::stalled_write;
use sift_testkit::reader::pictured;

use crate::answering::{AgentSide, HANG, agent, agent_taking, model_at};
use crate::nested::Tested;
use crate::reading_rig::{
    CHANGED, ModelHandles, Read, ReadingRig, back, begun, ended, failed, held, left_unread, listed, reading_rig,
    stored, sum,
};

const UNREACHED: &str = "the agent at host.example:7000 cannot be reached";
const DRAFTS: &str = "pages-";
const PAGES: u32 = 8;
const WINDOW: u32 = 8;
const PLACES: usize = 4;
const STEPS_WAITED: usize = 10;
const A_SECOND: Duration = Duration::from_secs(1);
const A_LOOK: Duration = Duration::from_millis(1);
const LOOKS_WAITED: usize = 100;
const MOST_LOOKS: usize = 5_000;
const HOUR: Duration = Duration::from_secs(3_600);
const ROUNDS_OF_THE_READER: usize = 3;
const CONTROL_SIDE: u32 = 64;

struct WrittenByAnAgent {
    rig: ReadingRig,
    agent: AgentSide,
}

fn is_draft(path: &Path) -> bool {
    path.file_name().is_some_and(|name| name.to_string_lossy().starts_with(DRAFTS))
}

fn by_an_agent(mut rig: ReadingRig) -> Tested<WrittenByAnAgent> {
    rig.kit.pool = Pool::start(1, Arc::clone(&rig.kit.clock))?;
    let (site, agent) = agent(ModelKind::Reading)?;
    let decoder = Arc::new(model_at(site, ModelKind::Reading).doing(CropKind { describes: false }));
    let line = Arc::new(ModelHandles::of(PLACES).writing_through(decoder));
    Ok(WrittenByAnAgent { rig: ReadingRig { line, ..rig }, agent })
}

fn drawn_anew_soon(clock: &Arc<Still>) -> Tested<WrittenByAnAgent> {
    let still: Arc<dyn Clock> = Arc::<Still>::clone(clock);
    let WrittenByAnAgent { rig, agent } = by_an_agent(ReadingRig::timed(PLACES, still)?)?;
    rig.scanned("a.aa", PAGES)?;
    for number in 2..=PAGES {
        rig.drawer.page("a.aa", number, DrawLot::Large);
    }
    rig.line.outliner.seam().crowd();
    Ok(WrittenByAnAgent { rig, agent })
}

fn change(rig: &ReadingRig) {
    rig.kit.tree.put("a.aa", "other bytes, half written");
}

fn changed_while_the_first_page_is_written(rig: &ReadingRig, agent: &AgentSide) -> Tested<ModelCall> {
    until(|| listed(rig) == sum(1, u64::from(PAGES)) && rig.drawer.given() == u64::from(PAGES));
    let line = Arc::downgrade(&rig.line);
    rig.line.outliner.turn_away(WorkerFault::Crowded, 1, move |_page| {
        line.upgrade().into_iter().for_each(|line| line.outliner.seam().crowd());
        false
    });
    rig.line.outliner.seam().relieve();
    let first = agent.calls.recv_timeout(HANG)?;
    rig.line.outliner.reach();
    change(rig);
    rig.line.outliner.seam().relieve();
    Ok(first)
}

fn changed_at_the_end_of_a_window(rig: &ReadingRig, met: impl Fn() -> bool + Send + 'static) -> Tested {
    rig.scanned("a.aa", WINDOW + 1)?;
    let tree = Arc::clone(&rig.kit.tree);
    let change: Occurrence = Box::new(move || {
        until(&met);
        tree.put("a.aa", "other bytes, half written");
    });
    rig.drawer.at_page("a.aa", WINDOW, change);
    rig.scanned("b.aa", WINDOW * 2)?;
    for number in 1..=WINDOW * 2 {
        rig.drawer.page("b.aa", number, DrawLot::Blank);
    }
    Ok(())
}

fn until_the_first_document_is_left(rig: &ReadingRig, reading: &ScopedJoinHandle<'_, Read>) {
    let next_is_drawn = || rig.drawer.calls().iter().any(|call| call.name == "b.aa");
    until(|| next_is_drawn() || reading.is_finished());
}

fn answer_the_rest(agent: &mut AgentSide, reading: &ScopedJoinHandle<'_, Read>) -> Tested {
    while !reading.is_finished() {
        match agent.calls.recv_timeout(A_LOOK) {
            Ok(call) => agent.answer(&call)?,
            Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => {}
        }
    }
    Ok(())
}

fn shows_the_first_page(call: &ModelCall) -> Tested<bool> {
    let first = pictured("a.aa", 1).map_err(|_damaged| "a picture of a page")?;
    Ok(
        matches!(&call.work, CallWork::Read { crops } if crops.iter().any(|crop| crop.picture.pixels() == first.pixels())),
    )
}

#[test]
fn a_page_still_at_the_model_when_its_document_is_left_is_heard_before_the_sync_ends() -> Tested {
    let WrittenByAnAgent { rig, mut agent } = drawn_anew_soon(&Arc::new(Still::default()))?;
    let report = scope(|scope| {
        let reading = begun(scope, &rig);
        let first = changed_while_the_first_page_is_written(&rig, &agent)?;
        rig.looks.store(0, Ordering::SeqCst);
        until(|| rig.looks.load(Ordering::SeqCst) > LOOKS_WAITED || reading.is_finished());
        agent.answer(&first)?;
        answer_the_rest(&mut agent, &reading)?;
        Ok::<_, Box<dyn std::error::Error>>(ended(reading)?)
    })?;
    assert_eq!(report.reading.left, left_unread("a.aa", CHANGED));
    assert_eq!((held(&rig)?, stored(&rig, "a.aa", [1])?.len()), (vec!["a.aa".to_owned()], 1));
    Ok(())
}

#[test]
fn a_page_read_while_the_store_writes_and_its_document_is_left_is_stored_with_the_next_step() -> Tested {
    let clock = Arc::new(Still::default());
    let WrittenByAnAgent { rig, mut agent } = drawn_anew_soon(&clock)?;
    let report = scope(|scope| {
        let reading = begun(scope, &rig);
        until(|| listed(&rig) == sum(1, u64::from(PAGES)));
        let mut storing = stalled_write(&rig.kit.files.faults, DRAFTS);
        let first = changed_while_the_first_page_is_written(&rig, &agent)?;
        until(|| storing.met());
        let mut drafts = BTreeSet::new();
        while drafts.len() < 2 {
            let next = stalled_write(&rig.kit.files.faults, DRAFTS);
            std::mem::replace(&mut storing, next).end();
            until(|| storing.met());
            drafts.extend(rig.kit.files.faults.paths().into_iter().filter(|path| is_draft(path)));
        }
        agent.answer(&first)?;
        let steps = locked(&rig.heard).len() + STEPS_WAITED;
        until(|| {
            clock.advance(A_SECOND);
            locked(&rig.heard).len() > steps
        });
        storing.end();
        answer_the_rest(&mut agent, &reading)?;
        Ok::<_, Box<dyn std::error::Error>>(ended(reading)?)
    })?;
    assert_eq!(report.reading.left, left_unread("a.aa", CHANGED));
    assert_eq!((held(&rig)?, stored(&rig, "a.aa", [1])?.len()), (vec!["a.aa".to_owned()], 1));
    Ok(())
}

#[test]
fn a_page_put_off_by_the_model_is_not_waited_for_once_its_document_is_left() -> Tested {
    let rig = ReadingRig { most_looks: MOST_LOOKS, ..reading_rig(PLACES)? };
    let line = Arc::clone(&rig.line);
    changed_at_the_end_of_a_window(&rig, move || line.decoder.stood.load(Ordering::SeqCst) > 0)?;
    rig.line.decoder.seam().crowd();
    let told = rig.read()?.reading;
    assert_eq!((told.left, told.ended), (left_unread("a.aa", CHANGED), None));
    assert_eq!(rig.line.decoder.asked.load(Ordering::SeqCst), 0);
    Ok(())
}

fn region_to_write() -> OutlinedRegion {
    let corners = [0.0, 0.0, 4.0, 0.0, 4.0, 4.0, 0.0, 4.0];
    OutlinedRegion { label: "text".to_owned(), corners, text: String::new(), owed: Some(DecoderTask::Text) }
}

fn looked_on(rig: &ReadingRig, reading: &ScopedJoinHandle<'_, Read>) {
    let looks = rig.line.recall().looks().saturating_add(LOOKS_WAITED);
    until(|| rig.line.recall().looks() > looks || reading.is_finished());
}

#[test]
fn the_rest_of_a_page_is_asked_for_no_more_once_its_document_is_left() -> Tested {
    let WrittenByAnAgent { rig, mut agent } = by_an_agent(reading_rig(PLACES)?)?;
    let both = Arc::new(AtomicBool::new(false));
    let met = Arc::clone(&both);
    changed_at_the_end_of_a_window(&rig, move || met.load(Ordering::SeqCst))?;
    rig.line.fake().regions("a.aa page 1", vec![region_to_write(), region_to_write()]);
    (2..=WINDOW).for_each(|number| rig.drawer.page("a.aa", number, DrawLot::Blank));
    let further = scope(|scope| {
        let reading = begun(scope, &rig);
        let [first, second] = [agent.calls.recv_timeout(HANG)?, agent.calls.recv_timeout(HANG)?];
        both.store(true, Ordering::SeqCst);
        until_the_first_document_is_left(&rig, &reading);
        agent.put_off(&second)?;
        looked_on(&rig, &reading);
        let further = agent.calls.try_iter().count();
        agent.answer(&first)?;
        answer_the_rest(&mut agent, &reading)?;
        assert_eq!(ended(reading)?.reading.left, left_unread("a.aa", CHANGED));
        Ok::<_, Box<dyn std::error::Error>>(further)
    })?;
    assert_eq!(further, 0);
    Ok(())
}

#[test]
fn a_page_whose_document_is_left_is_not_doubted_though_it_ended_the_model_three_times() -> Tested {
    let WrittenByAnAgent { rig, mut agent } = by_an_agent(reading_rig(PLACES)?)?;
    let third = Arc::new(AtomicBool::new(false));
    let met = Arc::clone(&third);
    changed_at_the_end_of_a_window(&rig, move || met.load(Ordering::SeqCst))?;
    let report = scope(|scope| {
        let reading = begun(scope, &rig);
        let mut times = 0;
        let last = loop {
            let call = agent.calls.recv_timeout(HANG)?;
            if !shows_the_first_page(&call)? {
                agent.answer(&call)?;
            } else if times == 2 {
                break call;
            } else {
                times += 1;
                agent.fail(&call)?;
            }
        };
        third.store(true, Ordering::SeqCst);
        until_the_first_document_is_left(&rig, &reading);
        agent.fail(&last)?;
        answer_the_rest(&mut agent, &reading)?;
        Ok::<_, Box<dyn std::error::Error>>(ended(reading)?)
    })?;
    assert_eq!((report.reading.left, report.reading.ended), (left_unread("a.aa", CHANGED), None));
    assert!(!rig.line.outliner.looked().contains(&CONTROL_SIDE), "no blank page is asked for as a proof");
    Ok(())
}

#[test]
fn a_page_in_flight_when_the_reading_ends_is_waited_for_and_kept() -> Tested {
    let WrittenByAnAgent { rig, mut agent } = by_an_agent(reading_rig(PLACES)?)?;
    rig.scanned("a.aa", 2)?;
    let first_is_out = Arc::new(AtomicBool::new(false));
    let out = Arc::clone(&first_is_out);
    rig.drawer.at_page("a.aa", 2, Box::new(move || until(|| out.load(Ordering::SeqCst))));
    let second = pictured("a.aa", 2).map_err(|_damaged| "a picture of a page")?;
    let gone = WorkerFault::Unreachable(UNREACHED.to_owned());
    rig.line.outliner.turn_away(gone, usize::MAX, move |page| page.pixels() == second.pixels());
    let report = scope(|scope| {
        let reading = begun(scope, &rig);
        let first = agent.calls.recv_timeout(HANG)?;
        first_is_out.store(true, Ordering::SeqCst);
        until(|| rig.line.outliner.looked().len() > 1 || reading.is_finished());
        looked_on(&rig, &reading);
        agent.answer(&first)?;
        Ok::<_, Box<dyn std::error::Error>>(ended(reading)?)
    })?;
    assert_eq!((report.reading.held, report.reading.ended), (back(1, 1), Some(failed(UNREACHED))));
    assert_eq!(stored(&rig, "a.aa", 1..=2)?.len(), 1);
    Ok(())
}

#[test]
fn a_page_whose_answer_is_met_by_the_recall_is_kept_and_told_as_read() -> Tested {
    let (site, mut agent) = agent_taking(ModelKind::Reading, 1)?;
    let decoder: Arc<dyn Decoder> = Arc::new(model_at(site, ModelKind::Reading).doing(CropKind { describes: false }));
    let line = Arc::new(ModelHandles::of(PLACES).writing_through(Arc::clone(&decoder)));
    let rig = ReadingRig { line, ..reading_rig(PLACES)? };
    rig.scanned("a.aa", 2)?;
    let told = scope(|scope| {
        let reading = begun(scope, &rig);
        let first = agent.calls.recv_timeout(HANG)?;
        let recall = Arc::clone(rig.line.recall());
        rig.line.recall().before_a_look(Box::new(move || {
            let answered = agent.answer(&first).is_ok();
            until(|| decoder.standing().roomy || !answered);
            recall.begin("another sync was asked for");
        }));
        Ok::<_, Box<dyn std::error::Error>>(ended(reading)?)
    })?;
    assert_eq!((told.reading.held, stored(&rig, "a.aa", 1..=2)?.len()), (back(1, 1), 1));
    Ok(())
}

#[test]
fn a_sync_ends_once_the_page_of_a_document_that_was_left_is_answered_though_it_does_not_look_for_it() -> Tested {
    let WrittenByAnAgent { rig, mut agent } = drawn_anew_soon(&Arc::new(Still::default()))?;
    let rig = ReadingRig { every: HOUR, ..rig };
    let report = scope(|scope| {
        let reading = begun(scope, &rig);
        let first = changed_while_the_first_page_is_written(&rig, &agent)?;
        let before = rig.line.recall().looks();
        until(|| rig.line.recall().looks() > before + ROUNDS_OF_THE_READER || reading.is_finished());
        agent.answer(&first)?;
        answer_the_rest(&mut agent, &reading)?;
        Ok::<_, Box<dyn std::error::Error>>(ended(reading)?)
    })?;
    assert_eq!(report.reading.left, left_unread("a.aa", CHANGED));
    Ok(())
}
