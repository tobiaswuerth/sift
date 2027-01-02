use std::time::Duration;

use sift_agent::known::WorkerKey;
use sift_agent::machine::{AgentEffect, AgentEvent};
use sift_agent::watching::{LONGEST_CALL, LONGEST_LOAD, STILL_SAMPLES};
use sift_proto::agent::{AgentTold, HostingStands};
use sift_proto::asks::{EngineAsk, PackageAt};
use sift_proto::worker::{LoadAt, ModelKind, WorkerNews, WorkerOrder, WorkerSign};

use crate::rig::{
    CARD, CPU, Lane, MODEL_BYTES, Rig, Tariff, answer, call, called, card_and_processor, embedding_in, end, failed,
    joined_with, load_order, loaded, loading_sign, order, package, processor_only, quoted, rows, sign_loading, start,
    tariff, tell, waits, worker,
};

pub(crate) const STUCK: &str = "the model worker did nothing for thirty seconds and was ended";
const LOAD_TOO_LONG: &str = "the load took more than fifteen minutes, and the model worker was ended";
const CALL_TOO_LONG: &str = "a call took more than ten minutes, and the model worker was ended";
const BESIDE: &str = "the model worker was ended because the load of another model beside it took too long";
const QUEUED: &str = "it waits in the model worker until the load of another model there has ended";
const ASKED: &str = "a search asks for it";
const EMBEDDING: u32 = 1;
const RANKING: u32 = 2;
const SIGNED_EVERY: Duration = Duration::from_secs(5);

fn text() -> PackageAt {
    package(1, ModelKind::Embedding)
}

fn ranking() -> PackageAt {
    package(2, ModelKind::Ranking)
}

fn on_card() -> WorkerKey {
    worker(ModelKind::Embedding, CARD)
}

fn on_processor() -> WorkerKey {
    worker(ModelKind::Embedding, CPU)
}

fn sampled(rig: &mut Rig, worker: WorkerKey, used: Option<u64>) -> Vec<AgentEffect> {
    rig.feed(AgentEvent::Worked { worker, used })
}

fn stand_still(rig: &mut Rig, worker: WorkerKey, samples: u32) -> Vec<AgentEffect> {
    (0..samples).flat_map(|_| sampled(rig, worker, Some(7))).collect()
}

fn get_stuck(rig: &mut Rig, worker: WorkerKey) -> Vec<AgentEffect> {
    assert_eq!(sampled(rig, worker, Some(6)), []);
    stand_still(rig, worker, STILL_SAMPLES.saturating_add(1))
}

fn sought_on(devices: Vec<sift_agent::known::DeviceRead>) -> Rig {
    let mut rig = joined_with(devices, tariff());
    rig.uses(1, 7, &text());
    rig.sought(1, &[7]);
    rig
}

fn standing(rig: &mut Rig) -> Vec<(HostingStands, String)> {
    let state = |effect| {
        if let AgentEffect::Tell { told: AgentTold::State(state), .. } = effect { Some(state.hostings) } else { None }
    };
    let told = rig.ask(1, EngineAsk::Status).into_iter().filter_map(state).flatten();
    told.map(|hosting| (hosting.stands, hosting.why)).collect()
}

fn load_there(at: WorkerKey) -> [AgentEffect; 2] {
    [start(at), load_order(at, EMBEDDING, &text())]
}

fn busy_for(rig: &mut Rig, worker: WorkerKey, news: &dyn Fn() -> WorkerNews, span: Duration) -> Vec<AgentEffect> {
    let mut effects = Vec::new();
    let mut left = span;
    while !left.is_zero() {
        rig.news(worker, news());
        let step = left.min(SIGNED_EVERY);
        rig.pass(step);
        left = left.saturating_sub(step);
        effects.extend(rig.tick());
    }
    rig.news(worker, news());
    effects
}

#[test]
fn a_worker_that_does_nothing_while_it_loads_is_ended_after_thirty_samples_and_its_model_goes_elsewhere() {
    let mut rig = sought_on(card_and_processor());
    assert_eq!(sampled(&mut rig, on_card(), Some(7)), []);
    assert_eq!(stand_still(&mut rig, on_card(), STILL_SAMPLES - 1), []);
    let [begun, ordered] = load_there(on_processor());
    assert_eq!(sampled(&mut rig, on_card(), Some(7)), [end(on_card()), begun, ordered]);
    let why = format!("card 0 could not load it: {STUCK}: it is tried there again after 10 s");
    assert_eq!(standing(&mut rig), [(HostingStands::Loading, why)]);
}

#[test]
fn a_worker_whose_processor_time_moved_once_in_between_lives_and_so_does_one_that_cannot_be_sampled() {
    let mut rig = sought_on(card_and_processor());
    for _ in 0..3 {
        assert_eq!(sampled(&mut rig, on_card(), Some(6)), []);
        assert_eq!(stand_still(&mut rig, on_card(), STILL_SAMPLES), []);
    }
    let unread: Vec<AgentEffect> = (0..STILL_SAMPLES * 3).flat_map(|_| sampled(&mut rig, on_card(), None)).collect();
    assert_eq!(unread, []);
}

#[test]
fn a_worker_without_work_may_stand_still_and_its_samples_count_only_from_the_call_on() {
    let mut rig = embedding_in(card_and_processor(), CARD);
    assert_eq!(stand_still(&mut rig, on_card(), STILL_SAMPLES * 3), []);
    rig.ask(1, call(100, 7, Lane::Bulk, rows()));
    assert_eq!(stand_still(&mut rig, on_card(), STILL_SAMPLES - 1), []);
    let [begun, ordered] = load_there(on_card());
    let told = failed(1, 100, 7, STUCK);
    assert_eq!(stand_still(&mut rig, on_card(), 1), [told, end(on_card()), begun, ordered]);
}

#[test]
fn a_load_that_is_busy_for_far_longer_than_any_before_lives_until_the_longest_that_a_load_may_take() {
    let mut rig = sought_on(card_and_processor());
    let busy = busy_for(&mut rig, on_card(), &|| loading_sign(EMBEDDING), LONGEST_LOAD);
    assert!(!busy.contains(&end(on_card())), "{busy:?}");
    rig.pass(Duration::from_nanos(1));
    assert!(rig.tick().contains(&end(on_card())));
    let why = format!("card 0 could not load it: {LOAD_TOO_LONG}: it is tried there again after 10 s");
    assert_eq!(standing(&mut rig), [(HostingStands::Loading, why)]);
}

#[test]
fn a_call_that_is_busy_lives_until_the_longest_that_a_call_may_take_and_its_model_is_not_put_off() {
    let mut rig = embedding_in(card_and_processor(), CARD);
    rig.ask(1, call(100, 7, Lane::Bulk, rows()));
    let sign = || WorkerNews::Sign(WorkerSign::default());
    let busy = busy_for(&mut rig, on_card(), &sign, LONGEST_CALL);
    assert!(!busy.contains(&end(on_card())), "{busy:?}");
    rig.pass(Duration::from_nanos(1));
    let effects = rig.tick();
    assert!(effects.contains(&failed(1, 100, 7, CALL_TOO_LONG)), "{effects:?}");
    assert_eq!(rig.sought(1, &[7]), load_there(on_card()));
}

#[test]
fn a_call_in_hand_beside_a_load_that_took_too_long_fails_with_a_reason_of_its_own() {
    let mut rig = embedding_in(processor_only(), CPU);
    rig.uses(1, 8, &ranking());
    rig.sought(1, &[8]);
    rig.ask(1, waits(7, 1 << 40));
    let last = Duration::from_mins(1);
    busy_for(&mut rig, on_processor(), &|| loading_sign(RANKING), LONGEST_LOAD.saturating_sub(last));
    rig.ask(1, call(100, 7, Lane::Bulk, rows()));
    busy_for(&mut rig, on_processor(), &|| loading_sign(RANKING), last);
    rig.pass(Duration::from_nanos(1));
    let effects = rig.tick();
    assert!(effects.contains(&failed(1, 100, 7, BESIDE)), "{effects:?}");
}

fn retried_on_the_card(rig: &mut Rig, after: Duration) {
    rig.pass(after.saturating_sub(Duration::from_nanos(1)));
    let early = rig.tick();
    assert!(!early.contains(&start(on_card())), "tried again before {after:?}: {early:?}");
    rig.pass(Duration::from_nanos(1));
    let due = rig.tick();
    assert!(due.ends_with(&load_there(on_card())), "not tried again after {after:?}: {due:?}");
}

#[test]
fn after_a_pause_that_doubles_the_card_is_tried_again_while_the_processor_serves_until_a_load_lands_there() {
    let mut rig = sought_on(card_and_processor());
    get_stuck(&mut rig, on_card());
    rig.news(on_processor(), loaded(EMBEDDING, &text()));
    rig.ask(1, waits(7, 1 << 40));
    retried_on_the_card(&mut rig, Duration::from_secs(10));
    let sent = rig.ask(1, call(100, 7, Lane::Search, rows()));
    assert_eq!(sent, [called(on_processor(), 1, EMBEDDING, Lane::Search, rows())]);
    rig.news(on_processor(), answer(1));
    get_stuck(&mut rig, on_card());
    retried_on_the_card(&mut rig, Duration::from_secs(20));
    let landed = rig.news(on_card(), loaded(EMBEDDING, &text()));
    assert!(landed.contains(&order(on_processor(), WorkerOrder::Unload { model: EMBEDDING })), "{landed:?}");
    rig.news(on_processor(), WorkerNews::Unloaded { model: EMBEDDING });
    assert_eq!(standing(&mut rig), [(HostingStands::In, "work waits for it".to_owned())]);
}

#[test]
fn a_model_that_no_other_device_takes_is_told_as_unable_with_the_pause_and_tried_again_when_it_is_asked_for_after_it() {
    let mut rig = sought_on(processor_only());
    for seconds in [10, 20] {
        let reason = format!(
            "the model cannot be loaded on any device of this agent: the processor could not load it: {STUCK}: it is \
             tried there again after {seconds} s"
        );
        let unable = |call: u64| tell(1, AgentTold::Unable { call, model: 7, reason: reason.clone() });
        assert_eq!(get_stuck(&mut rig, on_processor()), [end(on_processor()), unable(0)]);
        assert_eq!(rig.ask(1, call(100, 7, Lane::Search, rows())), [unable(100)]);
        rig.pass(Duration::from_secs(seconds));
        rig.tick();
        let asked = rig.sought(1, &[7]);
        assert!(asked.contains(&start(on_processor())), "{asked:?}");
    }
}

#[test]
fn only_the_load_that_was_under_way_is_put_off_and_the_one_behind_it_is_ordered_again_at_once() {
    let mut rig = sought_on(processor_only());
    rig.uses(1, 8, &ranking());
    rig.sought(1, &[7, 8]);
    assert_eq!(standing(&mut rig).last(), Some(&(HostingStands::Loading, QUEUED.to_owned())));
    let effects = get_stuck(&mut rig, on_processor());
    let again = [(EMBEDDING, text()), (RANKING, ranking())]
        .map(|(model, package)| effects.contains(&load_order(on_processor(), model, &package)));
    assert_eq!(again, [false, true]);
    assert_eq!(standing(&mut rig).first(), Some(&(HostingStands::Loading, ASKED.to_owned())));
}

#[test]
fn of_two_layout_models_that_share_a_lines_model_only_the_one_whose_turn_it_is_begins_with_it() {
    let (first, second, lines) =
        (package(1, ModelKind::Layout), package(2, ModelKind::Layout), package(3, ModelKind::Lines));
    let at = worker(ModelKind::Layout, CPU);
    let mut rig = joined_with(processor_only(), tariff());
    for (number, layout) in [(7, &first), (8, &second)] {
        let beside = Some(lines.clone());
        rig.ask(1, EngineAsk::Uses { model: number, package: layout.clone(), beside });
        rig.sought(1, &[number]);
    }
    busy_for(&mut rig, at, &|| loading_sign(1), LONGEST_LOAD);
    rig.pass(Duration::from_nanos(1));
    let effects = rig.tick();
    let ordered = [(2, &first), (3, &second)].map(|(model, layout)| effects.contains(&load_order(at, model, layout)));
    assert_eq!(ordered, [false, true], "{effects:?}");
}

#[test]
fn a_sign_that_still_names_a_load_that_landed_begins_the_time_of_the_load_it_names_next() {
    let mut rig = sought_on(processor_only());
    rig.uses(1, 8, &ranking());
    rig.sought(1, &[7, 8]);
    rig.news(on_processor(), loaded(EMBEDDING, &text()));
    let loading = [EMBEDDING, RANKING].map(|model| LoadAt { model, step: 1, steps: 3, prepares: false }).to_vec();
    rig.news(on_processor(), WorkerNews::Sign(WorkerSign { loading, running: Vec::new() }));
    busy_for(&mut rig, on_processor(), &|| loading_sign(EMBEDDING), LONGEST_LOAD);
    rig.pass(Duration::from_nanos(1));
    assert!(rig.tick().contains(&end(on_processor())));
}

fn spent(rig: &mut Rig, model: u32) -> Vec<(u32, u64)> {
    sign_loading(rig, on_processor(), model, 10);
    let told = |effect: AgentEffect| {
        if let AgentEffect::Tell { told: AgentTold::Sign(sign), .. } = effect { Some(sign.loading) } else { None }
    };
    let loading = rig.tick().into_iter().filter_map(told).flatten();
    loading.map(|one| (one.model, one.spent_ms)).collect()
}

#[test]
fn a_model_that_waits_behind_a_load_in_its_worker_is_signed_as_not_begun_until_its_turn_comes() {
    let slow = Tariff(Box::new(|package, device| Ok(quoted(package, device, MODEL_BYTES, Duration::from_secs(30)))));
    let mut rig = joined_with(processor_only(), slow);
    rig.uses(1, 7, &text());
    rig.uses(1, 8, &ranking());
    rig.sought(1, &[7, 8]);
    assert_eq!(spent(&mut rig, EMBEDDING), [(7, 10_000), (8, 0)]);
    rig.news(on_processor(), loaded(EMBEDDING, &text()));
    assert_eq!(spent(&mut rig, RANKING), [(8, 10_000)]);
}
