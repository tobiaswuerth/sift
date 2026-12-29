use sift_agent::known::WorkerKey;
use sift_agent::machine::{AgentEffect, AgentEvent, FilesArrived};
use sift_model::unfit::Unfit;
use sift_proto::agent::{AgentTold, HostingStands};
use sift_proto::asks::EngineAsk;
use sift_proto::worker::ModelKind;

use crate::rig::{
    CARD, Lane, Rig, Tariff, call, card_and_processor, joined_with, load_order, package, rows, signed, start, tariff,
    tell, worker,
};

const FETCHING: &str =
    "the model's files are being fetched to the agent's machine: its meaning joins the search once they are there";
const COMING: &str = "its files are being fetched to the agent's machine";
const UNABLE: &str = "the model cannot be loaded on any device of this agent";
const UNFETCHED: &str = "the model's files could not be fetched to the agent's machine";
const FETCHED_ANEW: &str = "end the engine with `sift stop`, and its next call has them fetched anew";

fn rowed() -> WorkerKey {
    worker(ModelKind::Embedding, CARD)
}

fn coming_at(priced: Tariff) -> Rig {
    let text = package(1, ModelKind::Embedding);
    let mut rig = joined_with(card_and_processor(), priced);
    assert_eq!(rig.feed(AgentEvent::Fetching { package: text.hash, folder: text.folder.clone() }), []);
    assert_eq!(rig.uses(1, 7, &text), []);
    rig
}

fn coming() -> Rig {
    coming_at(tariff())
}

fn nothing_there() -> Tariff {
    Tariff(Box::new(|_package, _device| Err(Unfit::Config("no graph".to_owned()))))
}

fn brought(rig: &mut Rig, failed: Option<&str>) -> Vec<AgentEffect> {
    let package = package(1, ModelKind::Embedding).hash;
    rig.feed(AgentEvent::Fetched { package, failed: failed.map(str::to_owned) })
}

fn told_hostings(rig: &mut Rig) -> Vec<(HostingStands, Option<u32>, String)> {
    let told = rig.ask(1, EngineAsk::Status);
    told.iter()
        .filter_map(|effect| {
            if let AgentEffect::Tell { told: AgentTold::State(state), .. } = effect {
                Some(state.hostings.iter().map(|one| (one.stands, one.card, one.why.clone())).collect::<Vec<_>>())
            } else {
                None
            }
        })
        .flatten()
        .collect()
}

#[test]
fn a_model_whose_files_are_on_the_way_is_told_as_fetching_and_nothing_is_loaded() {
    let mut rig = coming();
    assert_eq!(told_hostings(&mut rig), [(HostingStands::Fetching, None, COMING.to_owned())]);
    assert_eq!(rig.tick(), signed([]));
}

#[test]
fn a_bulk_call_waits_while_the_files_are_fetched_and_is_loaded_for_once_they_are_here() {
    let text = package(1, ModelKind::Embedding);
    let mut rig = coming();
    assert_eq!(rig.ask(1, call(100, 7, Lane::Bulk, rows())), []);
    assert_eq!(brought(&mut rig, None), [start(rowed()), load_order(rowed(), 1, &text)]);
}

#[test]
fn a_searchs_call_is_put_off_while_the_files_are_fetched() {
    let mut rig = coming();
    let refused = tell(1, AgentTold::NotNow { call: 100, reason: FETCHING.to_owned() });
    assert_eq!(rig.ask(1, call(100, 7, Lane::Search, rows())), [refused]);
}

#[test]
fn a_fetch_that_fails_answers_the_waiting_calls_unable_with_why() {
    let mut rig = coming_at(nothing_there());
    rig.ask(1, call(100, 7, Lane::Bulk, rows()));
    let reason = format!("{UNABLE}: {UNFETCHED}: the server is down; {FETCHED_ANEW}");
    let unable = |call| tell(1, AgentTold::Unable { call, model: 7, reason: reason.clone() });
    assert_eq!(brought(&mut rig, Some("the server is down")), [unable(100), unable(0)]);
}

#[test]
fn one_fetch_serves_every_engine_that_waits_for_the_package() {
    let text = package(1, ModelKind::Embedding);
    let mut rig = coming();
    rig.join(2);
    rig.feed(AgentEvent::Fetching { package: text.hash, folder: text.folder.clone() });
    rig.uses(2, 3, &text);
    rig.ask(1, call(100, 7, Lane::Bulk, rows()));
    rig.ask(2, call(200, 3, Lane::Bulk, rows()));
    assert_eq!(brought(&mut rig, None), [start(rowed()), load_order(rowed(), 1, &text)]);
}

#[test]
fn a_model_whose_files_arrive_is_told_with_the_share_that_is_here() {
    let hash = package(1, ModelKind::Embedding).hash;
    let mut rig = coming();
    for (held, length, said) in [(860_000_000, 2_000_000_000, "43 % of 2.0 GB"), (0, 0, "0 % of 0.0 GB")] {
        rig.feed(AgentEvent::Arriving { package: hash, arrived: FilesArrived { held, length } });
        let told = [(HostingStands::Fetching, None, format!("{COMING}: {said} are here"))];
        assert_eq!(told_hostings(&mut rig), told);
    }
    brought(&mut rig, None);
    rig.feed(AgentEvent::Arriving { package: hash, arrived: FilesArrived { held: 1, length: 2 } });
    assert_eq!(told_hostings(&mut rig), []);
}
