use std::time::Duration;

use sift_agent::known::{DeviceRead, WorkerKey};
use sift_agent::machine::AgentEffect;
use sift_proto::agent::HostingStands;
use sift_proto::asks::{EngineAsk, PackageAt};
use sift_proto::worker::{ModelKind, WorkerNews, WorkerOrder};

use crate::crowding::nowhere_and_why;
use crate::rig::{
    CARD, LOAD, Lane, Rig, Tariff, answer, answered, call, called, crops, device, end, joined_with, load_order, loaded,
    order, package, quoted, rows, start, waits, worker,
};

const TOTAL: u64 = 1_000;
const SMALL: u64 = 300;
const LARGE: u64 = 500;
const BOTH_SMALL_IN: u64 = TOTAL - 2 * SMALL;
const KEPT_OUT: &str = "it waits while a model of search keeps the memory for the searches that come";
const TURN: &str = "it is loaded as soon as its turn comes";

fn card_with(free: u64) -> Vec<DeviceRead> {
    vec![device(CARD, TOTAL, free)]
}

fn embedding() -> PackageAt {
    package(1, ModelKind::Embedding)
}

fn reading() -> PackageAt {
    package(2, ModelKind::Reading)
}

fn describing() -> PackageAt {
    package(3, ModelKind::Describing)
}

fn embedder() -> WorkerKey {
    worker(ModelKind::Embedding, CARD)
}

fn reader() -> WorkerKey {
    worker(ModelKind::Reading, CARD)
}

fn describer() -> WorkerKey {
    worker(ModelKind::Describing, CARD)
}

fn assert_answered_without_a_load(rig: &mut Rig, id: u64, agent: u64) {
    rig.pass(Duration::from_secs(10));
    assert_eq!(rig.sought(1, &[7]), []);
    assert_eq!(rig.ask(1, call(id, 7, Lane::Search, rows())), [called(embedder(), agent, 1, Lane::Search, rows())]);
    assert!(rig.news(embedder(), answer(agent)).contains(&answered(1, id)));
}

fn pages_read_beside_a_model_of_search() -> Rig {
    let sized = |package: &PackageAt, device: &DeviceRead| {
        let bytes = if package.kind == ModelKind::Describing { LARGE } else { SMALL };
        Ok(quoted(package, device, bytes, LOAD))
    };
    let mut rig = joined_with(card_with(TOTAL), Tariff(Box::new(sized)));
    rig.ask(1, EngineAsk::Works { busy: true });
    for (number, package) in (7..).zip([embedding(), reading(), describing()]) {
        rig.uses(1, number, &package);
    }
    rig.sought(1, &[7]);
    rig.news(embedder(), loaded(1, &embedding()));
    rig.read(card_with(TOTAL - SMALL));
    assert_answered_without_a_load(&mut rig, 100, 1);
    assert_eq!(rig.ask(1, waits(8, 1)), [start(reader()), load_order(reader(), 2, &reading())]);
    rig.news(reader(), loaded(2, &reading()));
    rig.read(card_with(BOTH_SMALL_IN));
    rig
}

fn ordered(effects: Vec<AgentEffect>) -> Vec<AgentEffect> {
    effects.into_iter().filter(|effect| !matches!(effect, AgentEffect::Tell { .. })).collect()
}

const fn unload(worker: WorkerKey, model: u32) -> AgentEffect {
    order(worker, WorkerOrder::Unload { model })
}

#[test]
fn a_search_is_answered_without_a_load_while_page_models_that_do_not_fit_together_take_turns_beside_its_model() {
    let mut rig = pages_read_beside_a_model_of_search();
    assert_eq!(rig.ask(1, call(200, 8, Lane::Bulk, crops())), [called(reader(), 2, 2, Lane::Bulk, crops())]);
    rig.ask(1, waits(8, 1_000_000));
    rig.ask(1, waits(9, 1_000));
    assert_eq!(ordered(rig.tick()), []);
    assert_answered_without_a_load(&mut rig, 101, 3);
    rig.ask(1, waits(8, 0));
    assert_eq!(ordered(rig.tick()), []);
    assert_eq!(rig.news(reader(), answer(2)), [answered(1, 200), unload(reader(), 2)]);
    assert_eq!(rig.news(reader(), WorkerNews::Unloaded { model: 2 }), [end(reader())]);
    assert_answered_without_a_load(&mut rig, 102, 4);
    rig.read(card_with(TOTAL - SMALL));
    assert_eq!(ordered(rig.tick()), [start(describer()), load_order(describer(), 3, &describing())]);
    rig.news(describer(), loaded(3, &describing()));
    assert_answered_without_a_load(&mut rig, 103, 5);
}

fn describing_waits_for_a_model_of_search() -> Rig {
    let sized = |package: &PackageAt, device: &DeviceRead| Ok(quoted(package, device, LARGE, LOAD));
    let mut rig = joined_with(card_with(TOTAL), Tariff(Box::new(sized)));
    rig.ask(1, EngineAsk::Works { busy: true });
    for (number, package) in [(7, embedding()), (8, reading()), (9, describing())] {
        rig.uses(1, number, &package);
    }
    rig.sought(1, &[7]);
    rig.news(embedder(), loaded(1, &embedding()));
    rig.read(card_with(TOTAL - LARGE));
    assert_answered_without_a_load(&mut rig, 100, 1);
    assert_eq!(rig.ask(1, waits(9, 1_000)), []);
    rig
}

#[test]
fn a_page_model_that_cannot_lie_beside_a_model_of_search_waits_and_status_says_so_until_the_stay_is_over() {
    let mut rig = describing_waits_for_a_model_of_search();
    for (id, agent) in [(101, 2), (102, 3)] {
        assert_eq!(ordered(rig.tick()), []);
        assert_eq!(nowhere_and_why(&mut rig), [(HostingStands::Awaited, KEPT_OUT.to_owned())]);
        assert_answered_without_a_load(&mut rig, id, agent);
    }
    rig.pass(Duration::from_secs(299));
    assert_eq!(ordered(rig.tick()), []);
    rig.pass(Duration::from_secs(2));
    assert_eq!(ordered(rig.tick()), [unload(embedder(), 1)]);
    assert_eq!(nowhere_and_why(&mut rig), [(HostingStands::Awaited, TURN.to_owned())]);
    rig.news(embedder(), WorkerNews::Unloaded { model: 1 });
    rig.read(card_with(TOTAL));
    assert_eq!(ordered(rig.tick()), [start(describer()), load_order(describer(), 3, &describing())]);
    assert_eq!(nowhere_and_why(&mut rig), []);
}

#[test]
fn a_page_model_put_out_for_lack_of_memory_comes_back_beside_a_model_of_search_while_searches_go_on() {
    let mut rig = pages_read_beside_a_model_of_search();
    assert_eq!(rig.ask(1, call(200, 8, Lane::Bulk, crops())), [called(reader(), 2, 2, Lane::Bulk, crops())]);
    rig.news(reader(), answer(2));
    rig.ask(1, waits(8, 1_000));
    assert_eq!(rig.read(card_with(TOTAL / 20)), [unload(reader(), 2)]);
    rig.news(reader(), WorkerNews::Unloaded { model: 2 });
    rig.read(card_with(TOTAL / 20 + SMALL));
    for (id, agent) in [(101, 3), (102, 4)] {
        assert_answered_without_a_load(&mut rig, id, agent);
        assert_eq!(ordered(rig.tick()), []);
    }
    rig.read(card_with(TOTAL - SMALL));
    assert_eq!(ordered(rig.tick()), [start(reader()), load_order(reader(), 2, &reading())]);
    assert_answered_without_a_load(&mut rig, 103, 5);
}
