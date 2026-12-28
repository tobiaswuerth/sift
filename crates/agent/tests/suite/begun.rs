use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use sift_agent::known::{CardsRead, DevicesRead, DevicesSampled, SampleTaken};
use sift_agent::machine::{AgentEffect, AgentEvent};
use sift_model::unfit::Unfit;
use sift_proto::asks::{EngineAsk, PackageAt};
use sift_proto::worker::ModelKind;

use crate::crowding::reader;
use crate::folders::{loads, whys};
use crate::nowhere::{asked, reader_at, reading, until_gone, weighing};
use crate::rig::{CARD, CPU, HUNDREDTH, LOAD, Rig, Tariff, device, load_order, package, quoted, sampled, start};
use crate::unread::{DAMAGED, TOTAL, graphless};

fn begin(rig: &mut Rig, total: u64) -> Vec<AgentEffect> {
    let devices = vec![device(CPU, total, total)];
    let read = DevicesRead { devices, cards: CardsRead::Awaited, processor: SampleTaken::Missed };
    let at = rig.now;
    rig.feed(AgentEvent::Read(DevicesSampled { read, at }))
}

#[test]
fn a_model_whose_files_the_agent_lacks_is_told_so_before_the_driver_answered() {
    let mut rig = Rig::new(weighing(100));
    begin(&mut rig, 1_000);
    rig.join(1);
    let missing = PackageAt { folder: String::new(), ..reading() };
    let told = rig.uses(1, 8, &missing);
    let said = |effect: &AgentEffect| format!("{effect:?}").contains("the agent holds no files of that model");
    assert_eq!(told.iter().map(said).collect::<Vec<_>>(), [true]);
    assert!(whys(&mut rig).iter().any(|why| why.starts_with("the agent holds no files of that model")));
    assert_eq!(asked(&mut rig, 100).iter().map(said).collect::<Vec<_>>(), [true]);
}

fn asked_before_the_driver_answered(first: &PackageAt) -> Rig {
    let mut rig = Rig::new(Tariff(Box::new(|package, device| match package.folder.as_str() {
        DAMAGED => Err(Unfit::Config("no graph".to_owned())),
        _ if device.place == CPU => Err(graphless()),
        _ => Ok(quoted(package, device, 100, LOAD)),
    })));
    begin(&mut rig, 1_000);
    rig.join(1);
    rig.uses(1, 8, first);
    rig
}

#[test]
fn a_model_that_the_processor_cannot_run_waits_before_the_driver_answered() {
    let mut rig = asked_before_the_driver_answered(&reading());
    assert_eq!(asked(&mut rig, 100), []);
}

#[test]
fn a_model_whose_files_came_before_the_driver_answered_waits_and_is_then_loaded() {
    let come = Arc::new(AtomicBool::new(false));
    let mut rig = Rig::new(until_gone(&come));
    begin(&mut rig, 1_000);
    rig.join(1);
    rig.feed(AgentEvent::Fetching { package: reading().hash, folder: reading().folder });
    rig.uses(1, 8, &reading());
    come.store(true, Ordering::SeqCst);
    rig.feed(AgentEvent::Fetched { package: reading().hash, failed: None });
    assert_eq!(asked(&mut rig, 100), []);
    let told = rig.read(vec![device(CARD, TOTAL, TOTAL)]);
    assert!(told.contains(&load_order(reader(), 1, &reading())), "{told:?}");
}

#[test]
fn a_model_named_without_files_before_the_driver_answered_is_loaded_once_it_is_named_with_them() {
    let mut rig = asked_before_the_driver_answered(&PackageAt { folder: String::new(), ..reading() });
    rig.read(vec![device(CARD, TOTAL, TOTAL)]);
    rig.uses(1, 8, &reading());
    assert!(asked(&mut rig, 100).contains(&load_order(reader(), 1, &reading())));
}

#[test]
fn a_model_whose_lines_model_has_no_files_is_told_so_before_the_driver_answered() {
    let mut rig = Rig::new(weighing(100));
    begin(&mut rig, 1_000);
    rig.join(1);
    let missing = PackageAt { folder: String::new(), ..package(9, ModelKind::Lines) };
    let told = rig.ask(1, EngineAsk::Uses { model: 7, package: package(3, ModelKind::Layout), beside: Some(missing) });
    let said = |effect: &AgentEffect| format!("{effect:?}").contains("the agent holds no files of that model");
    assert_eq!(told.iter().map(said).collect::<Vec<_>>(), [true]);
}

fn asked_at_the_first_reading() -> Rig {
    let mut rig = Rig::new(weighing(500 * HUNDREDTH));
    assert_eq!(begin(&mut rig, TOTAL), []);
    rig.join(1);
    rig.uses(1, 8, &reading());
    assert_eq!(asked(&mut rig, 100), []);
    assert_eq!(loads(rig.tick()).len(), 0);
    rig
}

#[test]
fn a_model_that_a_card_and_the_processor_can_run_is_loaded_on_the_card_alone_once_the_driver_answered() {
    let mut rig = asked_at_the_first_reading();
    let told = rig.read(vec![device(CARD, TOTAL, TOTAL), device(CPU, TOTAL, TOTAL)]);
    assert_eq!(told, [start(reader()), load_order(reader(), 1, &reading())]);
}

#[test]
fn a_model_that_the_processor_can_run_is_loaded_there_as_soon_as_the_driver_was_asked_once_without_an_answer() {
    let mut rig = asked_at_the_first_reading();
    let at = rig.now;
    let told = rig.feed(sampled(vec![device(CPU, TOTAL, TOTAL)], CardsRead::Awaited, at));
    assert_eq!(told, [start(reader_at(CPU)), load_order(reader_at(CPU), 1, &reading())]);
}
