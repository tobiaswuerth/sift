use std::time::Duration;

use sift_agent::machine::AgentEffect;
use sift_proto::agent::{AgentTold, HostingStands};
use sift_proto::worker::{ModelKind, WorkerNews, WorkerOrder};

use crate::crowding::{nowhere_and_why, reader};
use crate::folders::loads;
use crate::nowhere::{asked, named_on, one_card, reading, weighing};
use crate::rig::{
    CARD, CPU, HUNDREDTH, Lane, Rig, call, called, crops, device, end, joined_with, loaded, package, rows, tell, waits,
};

const TOTAL: u64 = 1_000 * HUNDREDTH;
const NOT_NOW: &str = "until then the search goes by its words alone";
const CROWDED: &str = "the processor has too little memory free for it: it is loaded once 3.0 GB are free there, with the \
     tenth that stays free, and 2.5 GB are now, counting what sift's own models hold";

#[test]
fn a_search_is_answered_at_once_where_other_programs_leave_too_little_memory_and_bulk_work_waits() {
    let processor = |free: u64| vec![device(CPU, 1_600 * HUNDREDTH, free * HUNDREDTH)];
    let mut rig = joined_with(processor(250), weighing(140 * HUNDREDTH));
    rig.uses(1, 7, &package(1, ModelKind::Embedding));
    assert_eq!(rig.ask(1, call(100, 7, Lane::Bulk, rows())), []);
    rig.sought(1, &[7]);
    let refused = tell(1, AgentTold::Refused { call: 101, reason: format!("{CROWDED}; {NOT_NOW}") });
    assert_eq!(rig.ask(1, call(101, 7, Lane::Search, rows())), [refused]);
    assert_eq!(nowhere_and_why(&mut rig), [(HostingStands::Awaited, CROWDED.to_owned())]);
    rig.pass(Duration::from_secs(1));
    let mut after = rig.read(processor(300));
    after.extend(rig.tick());
    assert_eq!(loads(after).len(), 1);
}

fn read(rig: &mut Rig, hundredths: u64) -> Vec<AgentEffect> {
    rig.pass(Duration::from_secs(1));
    let mut told = rig.read(vec![device(CARD, TOTAL, hundredths.saturating_mul(HUNDREDTH))]);
    told.extend(rig.tick());
    told
}

fn says_unable(told: &[AgentEffect]) -> bool {
    told.iter().any(|effect| matches!(effect, AgentEffect::Tell { told: AgentTold::Unable { .. }, .. }))
}

#[test]
fn a_model_put_out_for_a_programs_memory_keeps_its_bulk_calls_waiting_and_answers_them_once_that_is_back() {
    let (mut rig, _) = named_on(one_card(TOTAL), weighing(300 * HUNDREDTH));
    rig.ask(1, waits(8, 1_000));
    rig.news(reader(), loaded(2, &reading()));
    read(&mut rig, 700);
    let mut told = read(&mut rig, 20);
    told.extend(read(&mut rig, 20));
    told.extend(rig.news(reader(), WorkerNews::Unloaded { model: 2 }));
    told.extend(asked(&mut rig, 100));
    for _ in 0..120 {
        told.extend(read(&mut rig, 320));
    }
    assert!(!says_unable(&told), "{told:?}");
    assert_eq!(loads(told).len(), 0);
    assert_eq!(loads(read(&mut rig, 1_000)).len(), 1);
    let landed = rig.news(reader(), loaded(2, &reading()));
    assert!(landed.contains(&called(reader(), 1, 2, Lane::Bulk, crops())), "{landed:?}");
}

fn out_of_memory() -> WorkerNews {
    WorkerNews::Failed { call: 0, model: 2, reason: "out of memory".to_owned() }
}

fn failed_itself(call: u64) -> AgentEffect {
    tell(1, AgentTold::Failed { call, model: 8, reason: "out of memory".to_owned() })
}

#[test]
fn a_call_that_grows_its_model_past_the_device_is_asked_again_once_and_is_then_told_as_failed() {
    let (mut rig, _) = named_on(one_card(TOTAL), weighing(800 * HUNDREDTH));
    let mut told = asked(&mut rig, 100);
    for _ in 0..10 {
        told.extend(rig.news(reader(), loaded(2, &reading())));
        told.extend(read(&mut rig, 200));
        told.extend(read(&mut rig, 50));
        told.extend(rig.news(reader(), out_of_memory()));
        told.extend(read(&mut rig, 1_000));
    }
    assert_eq!(told.iter().filter(|effect| **effect == failed_itself(100)).count(), 1, "{told:?}");
    assert!(!says_unable(&told), "{told:?}");
    assert_eq!(loads(told).len(), 2);
}

const fn ordered(effect: &AgentEffect) -> bool {
    matches!(effect, AgentEffect::Order { order: WorkerOrder::Load(_), .. })
}

#[test]
fn a_call_that_failed_for_want_of_memory_counts_so_though_a_reading_says_the_device_is_free_before_that_news() {
    let (mut rig, _) = named_on(one_card(TOTAL), weighing(800 * HUNDREDTH));
    let mut told = asked(&mut rig, 100);
    for _ in 0..10 {
        rig.news(reader(), loaded(2, &reading()));
        for free in [200, 50, 1_000] {
            told.extend(read(&mut rig, free));
        }
        let mut lost = rig.news(reader(), out_of_memory());
        if !lost.iter().any(ordered) {
            lost.extend(read(&mut rig, 1_000));
        }
        told.extend(lost);
    }
    assert!(told.contains(&failed_itself(100)) && !says_unable(&told), "{told:?}");
    assert_eq!(loads(told).len(), 2);
}

#[test]
fn a_call_sent_after_the_memory_was_read_as_free_and_before_the_news_that_the_model_failed_is_asked_anew() {
    let (mut rig, _) = named_on(one_card(TOTAL), weighing(800 * HUNDREDTH));
    asked(&mut rig, 100);
    rig.news(reader(), loaded(2, &reading()));
    for free in [200, 50, 1_000] {
        read(&mut rig, free);
    }
    let sent = asked(&mut rig, 101);
    assert!(sent.contains(&called(reader(), 2, 2, Lane::Bulk, crops())), "{sent:?}");
    assert_eq!(rig.news(reader(), out_of_memory()), [end(reader())]);
}
