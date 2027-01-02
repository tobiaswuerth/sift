use std::time::Duration;

use sift_model::priced::{FormPriced, ModelPriced};
use sift_plan::hosting::DevicePlace;
use sift_proto::agent::{AgentSign, AgentTold, ModelLoading};
use sift_proto::asks::EngineAsk;
use sift_proto::worker::{CallAt, LoadAt, MOST_SIGNED, ModelFacts, ModelKind, WorkerNews, WorkerOrder, WorkerSign};

use sift_agent::known::{MOST_DEVICES_KNOWN, WorkerKey};
use sift_agent::machine::{AgentEffect, MOST_WORKERS};
use sift_agent::reading::MOST_DEVICES_READ;
use sift_proto::calls::{CallWork, ModelAnswer};

use crate::rig::{
    CARD, GIB, LOAD, Lane, MODEL_BYTES, Rig, SEATS, Tariff, answer, answered, call, called, card_and_processor, crops,
    device, embedding_in, facts, facts_told, form_on, form_priced, joined_with, load_order, loaded, loaded_seating,
    package, pictures, quoted, rows, signed, start, tariff, tell, vectors, waits, worker,
};

#[test]
fn a_model_that_nothing_waits_for_is_priced_but_not_loaded() {
    let mut rig = joined_with(card_and_processor(), tariff());
    assert_eq!(rig.uses(1, 7, &package(1, ModelKind::Embedding)), []);
    assert_eq!(rig.tick(), signed([]));
}

#[test]
fn waiting_work_loads_the_model_on_the_card_at_once() {
    let text = package(1, ModelKind::Embedding);
    let at = worker(ModelKind::Embedding, CARD);
    let mut rig = joined_with(card_and_processor(), tariff());
    rig.uses(1, 7, &text);
    assert_eq!(rig.ask(1, waits(7, 1_000)), [start(at), load_order(at, 1, &text)]);
}

#[test]
fn a_loaded_model_tells_the_engine_its_facts() {
    let text = package(1, ModelKind::Embedding);
    let at = worker(ModelKind::Embedding, CARD);
    let mut rig = joined_with(card_and_processor(), tariff());
    rig.uses(1, 7, &text);
    rig.ask(1, waits(7, 1_000));
    rig.tick();
    assert_eq!(rig.news(at, loaded(1, &text)), [facts_told(1, 7, &text, 2)]);
}

#[test]
fn a_call_made_before_the_model_is_in_is_sent_as_soon_as_it_is() {
    let text = package(1, ModelKind::Embedding);
    let at = worker(ModelKind::Embedding, CARD);
    let mut rig = joined_with(card_and_processor(), tariff());
    rig.uses(1, 7, &text);
    assert_eq!(rig.ask(1, call(100, 7, Lane::Bulk, rows())), [start(at), load_order(at, 1, &text)]);
    assert_eq!(rig.news(at, loaded(1, &text)), [facts_told(1, 7, &text, 2), called(at, 1, 1, Lane::Bulk, rows())]);
    assert_eq!(rig.news(at, answer(1)), [answered(1, 100)]);
}

#[test]
fn two_models_of_one_group_share_a_worker() {
    let (text, ranking) = (package(1, ModelKind::Embedding), package(2, ModelKind::Ranking));
    let at = worker(ModelKind::Embedding, CARD);
    let mut rig = joined_with(card_and_processor(), tariff());
    rig.uses(1, 7, &text);
    rig.uses(1, 8, &ranking);
    assert_eq!(rig.sought(1, &[7]), [start(at), load_order(at, 1, &text)]);
    assert_eq!(rig.sought(1, &[8]), [load_order(at, 2, &ranking)]);
}

fn paired() -> Rig {
    let mut rig = joined_with(card_and_processor(), tariff());
    let beside = Some(package(2, ModelKind::Lines));
    rig.ask(1, EngineAsk::Uses { model: 7, package: package(1, ModelKind::Layout), beside });
    rig
}

#[test]
fn a_layout_model_is_loaded_with_its_lines_model_and_told_once_both_are_in() {
    let (layout, lines) = (package(1, ModelKind::Layout), package(2, ModelKind::Lines));
    let at = worker(ModelKind::Layout, CARD);
    let mut rig = paired();
    assert_eq!(rig.sought(1, &[7]), [start(at), load_order(at, 1, &lines), load_order(at, 2, &layout)]);
    assert_eq!(rig.news(at, loaded(2, &layout)), []);
    assert_eq!(rig.news(at, loaded(1, &lines)), [facts_told(1, 7, &layout, 2 * SEATS)]);
}

#[test]
fn an_outline_call_is_sent_with_the_number_of_the_lines_model() {
    use sift_proto::calls::CallWork;
    let (layout, lines) = (package(1, ModelKind::Layout), package(2, ModelKind::Lines));
    let at = worker(ModelKind::Layout, CARD);
    let mut rig = paired();
    rig.sought(1, &[7]);
    rig.news(at, loaded(1, &lines));
    rig.news(at, loaded(2, &layout));
    let asked = CallWork::Outline { pages: pictures(), lines: None };
    let sent = CallWork::Outline { pages: pictures(), lines: Some(1) };
    assert_eq!(rig.ask(1, call(100, 7, Lane::Bulk, asked)), [called(at, 1, 2, Lane::Bulk, sent)]);
}

fn slow_tariff() -> Tariff {
    Tariff(Box::new(|package, device| Ok(quoted(package, device, MODEL_BYTES, Duration::from_mins(1)))))
}

#[test]
fn an_engine_that_waits_is_signed_the_step_of_a_load_and_how_long_it_has_run_beside_its_usual_time() {
    let text = package(1, ModelKind::Embedding);
    let at = worker(ModelKind::Embedding, CARD);
    let mut rig = joined_with(card_and_processor(), slow_tariff());
    rig.uses(1, 7, &text);
    rig.sought(1, &[7]);
    rig.pass(Duration::from_secs(4));
    let sign = |step, steps, spent_ms| {
        let loading = vec![ModelLoading { model: 7, step, steps, spent_ms, usual_ms: 60_000 }];
        tell(1, AgentTold::Sign(AgentSign { calls: Vec::new(), loading }))
    };
    assert_eq!(rig.tick(), [sign(0, 0, 4_000)]);
    let step = LoadAt { model: 1, step: 2, steps: 5, prepares: false };
    rig.news(at, WorkerNews::Sign(WorkerSign { loading: vec![step], running: Vec::new() }));
    rig.pass(Duration::from_secs(1));
    assert_eq!(rig.tick(), [sign(2, 5, 5_000)]);
}

#[test]
fn a_call_in_hand_is_signed_to_its_engine_each_tick() {
    use sift_proto::worker::CallAt;
    let mut rig = embedding_in(card_and_processor(), CARD);
    rig.ask(1, call(100, 7, Lane::Bulk, rows()));
    let sign = AgentSign { calls: vec![CallAt { id: 100, done: 0 }], loading: Vec::new() };
    assert_eq!(rig.tick(), [tell(1, AgentTold::Sign(sign))]);
}

fn sized(bytes_of: [u64; 2]) -> Tariff {
    Tariff(Box::new(move |package, device| {
        let load = LOAD.saturating_mul(u32::from(package.kind.tag()) + 1);
        let form = |size, bytes, each| FormPriced {
            form: form_on(device.place),
            size,
            bytes,
            each,
            load,
            preparing: Duration::ZERO,
        };
        let forms = vec![form(16, bytes_of[0], 2e-3), form(64, bytes_of[1], 1e-6)];
        Ok(ModelPriced { forms, withheld: None })
    }))
}

fn loaded_size(free: u64) -> Vec<u32> {
    use sift_proto::worker::WorkerOrder;
    let mut rig = joined_with(vec![device(CARD, 1_000, free)], sized([400, 800]));
    rig.uses(1, 7, &package(1, ModelKind::Embedding));
    let effects = rig.ask(1, waits(7, 1_000_000));
    let sizes = effects.iter().filter_map(|effect| {
        if let sift_agent::machine::AgentEffect::Order { order: WorkerOrder::Load(load), .. } = effect {
            Some(load.size)
        } else {
            None
        }
    });
    sizes.collect()
}

#[test]
fn the_larger_form_is_loaded_when_it_fits_and_the_smaller_when_it_does_not() {
    assert_eq!(loaded_size(1_000), [64]);
    assert_eq!(loaded_size(600), [16]);
}

#[test]
fn a_load_ladder_of_two_sizes_is_tried_beside_the_present_one_and_moves_up_when_the_larger_is_faster() {
    let at = worker(ModelKind::Embedding, CARD);
    let mut rig = laddered();
    let script = [8, 8, 16, 8, 8, 16, 8, 16, 8];
    let told: Vec<_> = script.iter().zip(1..).map(|(units, turn)| facts_after(&mut rig, at, *units, turn)).collect();
    let expected = [None, Some(16), Some(8), None, Some(16), Some(8), Some(16), Some(8), Some(16)];
    assert_eq!(told, expected);
}

#[test]
fn a_call_that_stood_aside_moves_no_size_and_the_pair_it_was_tried_in_waits_for_another() {
    let at = worker(ModelKind::Embedding, CARD);
    let ran = |calls: &[(usize, bool)]| -> Vec<Option<u64>> {
        let mut rig = laddered();
        let sizes = calls.iter().zip(1..).map(|((units, aside), turn)| {
            rig.ask(1, call(turn, 7, Lane::Bulk, CallWork::Encode { rows: vec![vec![1; *units]] }));
            let compiling = [WorkerNews::Aside { model: 1 }, WorkerNews::Back];
            compiling.into_iter().filter(|_| *aside).for_each(|news| drop(rig.news(at, news)));
            let answer = ModelAnswer { id: turn, micros: 80, work: vectors() };
            sizes_told(&rig.news(at, WorkerNews::Answer(answer))).first().copied()
        });
        sizes.collect()
    };
    let units = [8, 8, 16, 8, 16, 8, 8, 16, 16, 8, 16, 8];
    let calls: Vec<(usize, bool)> =
        units.into_iter().zip(0..).map(|(units, turn)| (units, [2, 5, 7].contains(&turn))).collect();
    let (stood, steady): (Vec<_>, Vec<_>) = calls.iter().zip(ran(&calls)).partition(|((_, aside), _)| *aside);
    assert!(stood.iter().all(|(_, told)| told.is_none()), "{stood:?}");
    let without: Vec<(usize, bool)> = calls.iter().filter(|(_, aside)| !aside).copied().collect();
    let told: Vec<Option<u64>> = steady.iter().map(|(_, told)| *told).collect();
    assert!(told.contains(&Some(16)) && told.contains(&Some(8)), "{told:?}");
    assert_eq!(told, ran(&without));
}

#[test]
fn a_call_that_waited_behind_one_that_stood_aside_is_timed_as_any_other() {
    let at = worker(ModelKind::Embedding, CARD);
    let mut rig = in_sizes(&ModelFacts { apart: true, ..facts(&package(1, ModelKind::Embedding)) });
    let one = |turn| call(turn, 7, Lane::Bulk, CallWork::Encode { rows: vec![vec![1; 8]] });
    (1..=4).for_each(|turn| drop(rig.ask(1, one(turn))));
    for news in [WorkerNews::Aside { model: 1 }, WorkerNews::Back] {
        rig.news(at, news);
    }
    let told = (1..=3).map(|id| {
        let timed = ModelAnswer { id, micros: 80, work: vectors() };
        sizes_told(&rig.news(at, WorkerNews::Answer(timed)))
    });
    assert_eq!(told.collect::<Vec<_>>(), [vec![], vec![], vec![16]]);
}

fn laddered() -> Rig {
    in_sizes(&facts(&package(1, ModelKind::Embedding)))
}

fn in_sizes(told: &ModelFacts) -> Rig {
    let embedding = package(1, ModelKind::Embedding);
    let at = worker(ModelKind::Embedding, CARD);
    let mut rig = joined_with(card_and_processor(), tariff());
    rig.uses(1, 7, &embedding);
    rig.sought(1, &[7]);
    let facts = ModelFacts { sizes: vec![8, 16], ..told.clone() };
    let loaded = rig.news(at, WorkerNews::Loaded { model: 1, facts, micros: 5 });
    assert_eq!(sizes_told(&loaded), [8]);
    rig
}

fn sizes_told(effects: &[AgentEffect]) -> Vec<u64> {
    effects
        .iter()
        .filter_map(|effect| {
            if let AgentEffect::Tell { told: AgentTold::Facts { size, .. }, .. } = effect { Some(*size) } else { None }
        })
        .collect()
}

fn facts_after(rig: &mut Rig, at: WorkerKey, units: usize, turn: u64) -> Option<u64> {
    let work = CallWork::Encode { rows: vec![vec![1; units]] };
    rig.ask(1, call(turn, 7, Lane::Bulk, work));
    let answer = ModelAnswer { id: turn, micros: 80, work: vectors() };
    sizes_told(&rig.news(at, WorkerNews::Answer(answer))).first().copied()
}

fn slow_seats(seats: u32) -> Tariff {
    Tariff(Box::new(move |_package, device| {
        Ok(ModelPriced { forms: vec![form_priced(form_on(device.place), seats)], withheld: None })
    }))
}

#[test]
fn an_engine_with_more_calls_in_hand_than_a_sign_holds_is_signed_the_oldest_of_them() {
    let reading = package(1, ModelKind::Reading);
    let mut rig = joined_with(card_and_processor(), slow_seats(40));
    rig.uses(1, 7, &reading);
    rig.sought(1, &[7]);
    rig.news(worker(ModelKind::Reading, CARD), loaded_seating(1, &reading, 40));
    for id in 100..170 {
        rig.ask(1, call(id, 7, Lane::Bulk, crops()));
    }
    let calls = (100..100 + MOST_SIGNED).map(|id| CallAt { id, done: 0 }).collect();
    let sign = AgentSign { calls, loading: Vec::new() };
    assert_eq!(rig.tick(), [tell(1, AgentTold::Sign(sign))]);
}

fn loads_signed(effects: &[AgentEffect]) -> Vec<usize> {
    let mut found = Vec::new();
    for effect in effects {
        if let AgentEffect::Tell { told: AgentTold::Sign(sign), .. } = effect {
            found.push(sign.loading.len());
        }
    }
    found
}

fn loads_ordered(effects: &[AgentEffect]) -> usize {
    let load = |effect: &&AgentEffect| matches!(effect, AgentEffect::Order { order: WorkerOrder::Load(_), .. });
    effects.iter().filter(load).count()
}

#[test]
fn an_engine_with_more_models_loading_than_a_sign_holds_is_signed_as_many_as_it_reads() {
    let cards = (0..5).map(|number| device(DevicePlace::Card(number), 10 * GIB, 10 * GIB)).collect();
    let mut rig = joined_with(cards, tariff());
    let mut ordered = 0;
    for number in 1..=13 {
        let model = u32::from(number);
        rig.uses(1, model, &package(number, ModelKind::Embedding));
        ordered += loads_ordered(&rig.ask(1, waits(model, 1 << 40)));
        rig.ask(1, waits(model, 0));
    }
    let most = usize::try_from(MOST_SIGNED).unwrap_or(0);
    assert_eq!((ordered, loads_signed(&rig.tick())), (most + 1, vec![most]));
}

#[test]
fn a_model_remembers_a_lost_worker_on_every_device_that_is_read() {
    assert_eq!(MOST_DEVICES_KNOWN, MOST_DEVICES_READ);
}

#[test]
fn the_bound_on_workers_is_every_group_on_every_device_that_is_read() {
    assert_eq!(MOST_WORKERS, MOST_DEVICES_READ.saturating_mul(4));
}
