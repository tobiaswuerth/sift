use sift_model::priced::FormPriced;
use sift_model::unfit::Unfit;
use sift_proto::agent::{AgentTold, DeviceFacts, HostingStands, HostingTold, MachineState};
use sift_proto::asks::EngineAsk;
use sift_proto::worker::{ModelKind, WorkerNews};

use sift_agent::machine::AgentEffect;

use crate::rig::{
    CARD, CPU, GIB, LOAD, MODEL_BYTES, ROWS_SIZE, Rig, Tariff, card_and_processor, device, embedding_in, joined_with,
    loaded, package, processor_only, quoted, tariff, tell, waits, worker,
};

fn devices() -> Vec<DeviceFacts> {
    let told =
        |card: Option<u32>, name: &str, total: u64| DeviceFacts { card, name: name.to_owned(), total, free: total };
    vec![told(Some(0), "card 0", 10 * GIB), told(None, "the processor", 64 * GIB)]
}

fn hosting(stands: HostingStands, why: &str) -> HostingTold {
    let package = package(1, ModelKind::Embedding).hash;
    HostingTold { package, card: Some(0), stands, size: ROWS_SIZE, bytes: MODEL_BYTES, why: why.to_owned() }
}

fn state(hostings: Vec<HostingTold>) -> sift_agent::machine::AgentEffect {
    tell(1, AgentTold::State(MachineState { devices: devices(), hostings }))
}

#[test]
fn status_tells_the_devices_and_nothing_hosted_at_first() {
    let mut rig = joined_with(card_and_processor(), tariff());
    assert_eq!(rig.ask(1, EngineAsk::Status), [state(Vec::new())]);
}

#[test]
fn status_tells_a_hosting_that_loads_then_stands_in_with_why() {
    let mut rig = joined_with(card_and_processor(), tariff());
    rig.uses(1, 7, &package(1, ModelKind::Embedding));
    rig.sought(1, &[7]);
    let asked = "a search asks for it";
    assert_eq!(rig.ask(1, EngineAsk::Status), [state(vec![hosting(HostingStands::Loading, asked)])]);
    rig.news(worker(ModelKind::Embedding, CARD), loaded(1, &package(1, ModelKind::Embedding)));
    assert_eq!(rig.ask(1, EngineAsk::Status), [state(vec![hosting(HostingStands::In, asked)])]);
}

#[test]
fn status_tells_that_work_waits_for_a_model_loaded_for_it() {
    let mut rig = joined_with(card_and_processor(), tariff());
    rig.uses(1, 7, &package(1, ModelKind::Embedding));
    rig.ask(1, waits(7, 1_000));
    rig.tick();
    let expected = hosting(HostingStands::Loading, "work waits for it");
    assert_eq!(rig.ask(1, EngineAsk::Status), [state(vec![expected])]);
}

#[test]
fn status_says_that_nothing_waits_for_a_model_once_the_work_it_was_loaded_for_is_done() {
    let mut rig = joined_with(card_and_processor(), tariff());
    rig.uses(1, 7, &package(1, ModelKind::Embedding));
    rig.ask(1, waits(7, 1_000));
    rig.tick();
    rig.news(worker(ModelKind::Embedding, CARD), loaded(1, &package(1, ModelKind::Embedding)));
    assert_eq!(rig.ask(1, EngineAsk::Status), [state(vec![hosting(HostingStands::In, "work waits for it")])]);
    rig.ask(1, waits(7, 0));
    assert_eq!(rig.ask(1, EngineAsk::Status), [state(vec![hosting(HostingStands::In, "nothing waits for it")])]);
}

#[test]
fn status_tells_a_model_that_leaves_and_why() {
    let mut rig = embedding_in(card_and_processor(), CARD);
    rig.pass(std::time::Duration::from_mins(6));
    rig.ask(1, EngineAsk::Works { busy: false });
    rig.tick();
    let expected = hosting(HostingStands::Leaving, "nothing waits for it");
    assert_eq!(rig.ask(1, EngineAsk::Status), [state(vec![expected])]);
}

#[test]
fn status_tells_how_much_memory_another_program_left_short() {
    let card = |free| vec![device(CARD, 1_000, free)];
    let mut rig = embedding_in(card(1_000), CARD);
    rig.read(card(1_000 - MODEL_BYTES));
    rig.read(card(40));
    let why = "the device was short of memory: 0.1 GB were missing of the tenth kept free".to_owned();
    let told = HostingTold { why, ..hosting(HostingStands::Leaving, "") };
    let devices = vec![DeviceFacts { card: Some(0), name: "card 0".to_owned(), total: 1_000, free: 40 }];
    let expected = tell(1, AgentTold::State(MachineState { devices, hostings: vec![told] }));
    assert_eq!(rig.ask(1, EngineAsk::Status), [expected]);
}

#[test]
fn status_tells_a_model_that_could_not_be_priced_with_its_reason() {
    let unfit = || Unfit::Config("no hidden size".to_owned());
    let tariff = Tariff(Box::new(move |_, _| Err(unfit())));
    let mut rig = joined_with(card_and_processor(), tariff);
    rig.uses(1, 7, &package(1, ModelKind::Embedding));
    let out = HostingTold {
        package: package(1, ModelKind::Embedding).hash,
        card: None,
        stands: HostingStands::Out,
        size: 0,
        bytes: 0,
        why: unfit().to_string(),
    };
    assert_eq!(rig.ask(1, EngineAsk::Status), [state(vec![out])]);
}

#[test]
fn status_forgets_a_model_that_was_unloaded() {
    let mut rig = embedding_in(card_and_processor(), CARD);
    rig.pass(std::time::Duration::from_mins(6));
    rig.ask(1, EngineAsk::Works { busy: false });
    rig.tick();
    rig.news(worker(ModelKind::Embedding, CARD), WorkerNews::Unloaded { model: 1 });
    assert_eq!(rig.ask(1, EngineAsk::Status), [state(Vec::new())]);
}

#[test]
fn status_tells_no_hosting_of_a_device_that_left() {
    let mut rig = embedding_in(card_and_processor(), CARD);
    rig.read(processor_only());
    let told = rig.ask(1, EngineAsk::Status);
    let cards: Vec<_> = told
        .iter()
        .filter_map(|effect| {
            if let AgentEffect::Tell { told: AgentTold::State(state), .. } = effect {
                Some(state.hostings.iter().map(|hosting| hosting.card).collect::<Vec<_>>())
            } else {
                None
            }
        })
        .collect();
    assert_eq!(cards, [vec![None]]);
}

fn hostings_told(effects: &[AgentEffect]) -> Vec<usize> {
    effects
        .iter()
        .filter_map(|effect| {
            if let AgentEffect::Tell { told: AgentTold::State(state), .. } = effect {
                Some(state.hostings.len())
            } else {
                None
            }
        })
        .collect()
}

#[test]
fn status_tells_a_model_that_could_not_be_priced_once_however_many_devices_refused_it() {
    let tariff = Tariff(Box::new(|_, _| Err(Unfit::Config("no hidden size".to_owned()))));
    let mut rig = joined_with(card_and_processor(), tariff);
    rig.uses(1, 7, &package(1, ModelKind::Embedding));
    assert_eq!(hostings_told(&rig.ask(1, EngineAsk::Status)), [1]);
}

const REFUSED: &str = "card 0 could not load it: out of memory";

fn refused_on_the_card(tariff: Tariff) -> Rig {
    let mut rig = joined_with(card_and_processor(), tariff);
    rig.uses(1, 7, &package(1, ModelKind::Embedding));
    rig.sought(1, &[7]);
    let failed = WorkerNews::Failed { call: 0, model: 1, reason: "out of memory".to_owned() };
    rig.news(worker(ModelKind::Embedding, CARD), failed);
    rig
}

fn on_processor(stands: HostingStands, why: &str) -> HostingTold {
    HostingTold { card: None, ..hosting(stands, why) }
}

#[test]
fn status_tells_which_device_could_not_load_a_model_that_is_hosted_elsewhere() {
    let mut rig = refused_on_the_card(tariff());
    let loading = on_processor(HostingStands::Loading, REFUSED);
    assert_eq!(rig.ask(1, EngineAsk::Status), [state(vec![loading])]);
    rig.news(worker(ModelKind::Embedding, CPU), loaded(1, &package(1, ModelKind::Embedding)));
    let standing = on_processor(HostingStands::In, REFUSED);
    assert_eq!(rig.ask(1, EngineAsk::Status), [state(vec![standing])]);
}

#[test]
fn status_tells_the_planners_reason_again_once_the_device_that_refused_has_left() {
    let mut rig = refused_on_the_card(tariff());
    rig.read(processor_only());
    let devices = devices().into_iter().filter(|device| device.card.is_none()).collect();
    let hostings = vec![on_processor(HostingStands::Loading, "a search asks for it")];
    let expected = tell(1, AgentTold::State(MachineState { devices, hostings }));
    assert_eq!(rig.ask(1, EngineAsk::Status), [expected]);
}

fn two_forms() -> Tariff {
    Tariff(Box::new(|package, device| {
        let mut priced = quoted(package, device, MODEL_BYTES, LOAD);
        let narrow =
            priced.forms.iter().map(|form| FormPriced { size: form.size / 2, ..form.clone() }).collect::<Vec<_>>();
        if device.place == CARD {
            priced.forms.extend(narrow);
        }
        Ok(priced)
    }))
}

#[test]
fn status_tells_the_planners_reason_again_once_the_model_loads_on_the_device_that_refused_it() {
    let mut rig = refused_on_the_card(two_forms());
    let narrow = |stands, why| HostingTold { size: ROWS_SIZE / 2, ..hosting(stands, why) };
    assert_eq!(rig.ask(1, EngineAsk::Status), [state(vec![narrow(HostingStands::Loading, REFUSED)])]);
    rig.news(worker(ModelKind::Embedding, CARD), loaded(1, &package(1, ModelKind::Embedding)));
    let admitted = narrow(HostingStands::In, "a search asks for it");
    assert_eq!(rig.ask(1, EngineAsk::Status), [state(vec![admitted])]);
}

#[test]
fn status_tells_a_model_by_the_memory_it_was_seen_to_take_and_not_by_its_price_list() {
    let card = |free| vec![device(CARD, 1_000, free)];
    let mut rig = embedding_in(card(1_000), CARD);
    rig.read(card(400));
    let told = HostingTold { bytes: 600, ..hosting(HostingStands::In, "a search asks for it") };
    let devices = vec![DeviceFacts { card: Some(0), name: "card 0".to_owned(), total: 1_000, free: 400 }];
    let expected = tell(1, AgentTold::State(MachineState { devices, hostings: vec![told] }));
    assert_eq!(rig.ask(1, EngineAsk::Status), [expected]);
}
