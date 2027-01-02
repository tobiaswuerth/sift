use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use sift_agent::known::DeviceRead;
use sift_agent::machine::{AgentEffect, AgentEvent};
use sift_model::priced::{FormPriced, ModelPriced};
use sift_model::unfit::Unfit;
use sift_proto::asks::{EngineAsk, PackageAt};
use sift_proto::worker::{ModelKind, WorkerNews};

use crate::crowding::{NO_ROOM, out_of_memory, reader, unable};
use crate::folders::{loads, whys};
use crate::nowhere::{by_folder, foldered, in_folder, named_on, one_card, reading};
use crate::rig::{
    CARD, LOAD, Lane, Rig, Tariff, call, called, crops, end, facts_told, joined_with, load_order, loaded, package,
    quoted, rows, signed, start, waits, worker,
};

#[test]
fn a_model_that_was_struck_is_asked_for_again_and_its_refusal_forgotten_once_it_is_named_anew() {
    let (mut rig, _) = foldered(1_000, "whole");
    rig.ask(1, waits(8, 1_000));
    assert_eq!(rig.news(reader(), out_of_memory()), [end(reader()), unable(0, NO_ROOM)]);
    assert_eq!(rig.tick(), signed([]));
    let again = [start(reader()), load_order(reader(), 2, &in_folder("whole"))];
    assert_eq!(rig.uses(1, 8, &in_folder("whole")), again);
    assert_eq!(whys(&mut rig), ["work waits for it"]);
}

#[test]
fn a_layout_model_is_not_loaded_once_another_that_shares_its_lines_model_found_that_unfit() {
    let there = Arc::new(AtomicBool::new(true));
    let lying = Arc::clone(&there);
    let tariff = Tariff(Box::new(move |package, device| {
        if package.kind == ModelKind::Lines && !lying.load(Ordering::SeqCst) {
            return Err(Unfit::Config("no graph".to_owned()));
        }
        Ok(quoted(package, device, 100, LOAD))
    }));
    let mut rig = joined_with(one_card(1_000), tariff);
    rig.ask(1, layout_beside(8, "whole"));
    there.store(false, Ordering::SeqCst);
    rig.ask(1, layout_beside(9, "whole"));
    assert_eq!(rig.ask(1, waits(8, 1_000)), []);
}

#[test]
fn a_load_that_lands_once_its_folder_is_gone_and_another_still_fetched_is_told_and_serves() {
    let there = Arc::new(AtomicBool::new(true));
    let lying = Arc::clone(&there);
    let tariff = Tariff(Box::new(move |package, device| {
        if package.folder == reading().folder && !lying.load(Ordering::SeqCst) {
            return Err(Unfit::Config("no graph".to_owned()));
        }
        Ok(quoted(package, device, 100, LOAD))
    }));
    let (mut rig, _) = named_on(one_card(1_000), tariff);
    assert_eq!(rig.ask(1, waits(8, 1_000)), [start(reader()), load_order(reader(), 2, &reading())]);
    there.store(false, Ordering::SeqCst);
    let coming = in_folder("elsewhere");
    rig.feed(AgentEvent::Fetching { package: coming.hash, folder: coming.folder.clone() });
    assert_eq!(rig.uses(1, 8, &coming), []);
    assert_eq!(rig.news(reader(), loaded(2, &reading())), [facts_told(1, 8, &reading(), 8)]);
    assert_eq!(rig.ask(1, call(100, 8, Lane::Bulk, crops())), [called(reader(), 1, 2, Lane::Bulk, crops())]);
}

fn slow_when_small(package: &PackageAt, device: &DeviceRead) -> ModelPriced {
    let whole = quoted(package, device, 100, LOAD);
    let small = whole.forms.iter().map(|form| FormPriced { size: 2, bytes: 50, each: 1.0, ..form.clone() });
    ModelPriced { forms: small.chain(whole.forms.clone()).collect(), withheld: None }
}

#[test]
fn a_struck_form_that_is_offered_again_while_a_smaller_one_lies_loaded_is_loaded_once_that_one_has_left() {
    let size = |effects: Vec<AgentEffect>| loads(effects).into_iter().map(|load| load.size).collect::<Vec<_>>();
    let (mut rig, _) =
        named_on(one_card(1_000), Tariff(Box::new(|package, device| Ok(slow_when_small(package, device)))));
    assert_eq!(size(rig.ask(1, waits(8, 1_000))), [4]);
    assert_eq!(size(rig.news(reader(), out_of_memory())), [2]);
    rig.news(reader(), loaded(2, &reading()));
    rig.uses(1, 8, &reading());
    rig.ask(1, waits(8, 0));
    rig.tick();
    assert_eq!(rig.news(reader(), WorkerNews::Unloaded { model: 2 }), [end(reader())]);
    rig.ask(1, waits(8, 1_000));
    assert_eq!(size(rig.tick()), [4]);
}

fn lost_beside_a_call(rig: &mut Rig, id: u64) -> Vec<String> {
    let rowed = worker(ModelKind::Embedding, CARD);
    rig.news(rowed, loaded(1, &package(1, ModelKind::Embedding)));
    rig.ask(1, call(id, 9, Lane::Bulk, rows()));
    let effects = rig.feed(AgentEvent::Ended { worker: rowed, why: "it crashed".to_owned() });
    loads(effects).into_iter().filter(|load| load.model == 2).map(|load| load.package).collect()
}

fn ranking_in(folder: &str) -> PackageAt {
    PackageAt { folder: folder.to_owned(), ..package(2, ModelKind::Ranking) }
}

fn ranking_lost_once() -> Rig {
    let mut rig = joined_with(one_card(1_000), Tariff(Box::new(by_folder)));
    rig.uses(1, 9, &package(1, ModelKind::Embedding));
    rig.uses(1, 8, &ranking_in("whole"));
    rig.sought(1, &[9]);
    rig.sought(1, &[8]);
    assert_eq!(lost_beside_a_call(&mut rig, 100), Vec::<String>::new());
    rig
}

fn sought_ranking(rig: &mut Rig) -> Vec<String> {
    let mut effects = rig.sought(1, &[8]);
    effects.extend(rig.tick());
    loads(effects).into_iter().filter(|load| load.model == 2).map(|load| load.package).collect()
}

#[test]
fn a_pause_after_a_worker_was_lost_does_not_hold_for_another_folder_of_the_model() {
    let mut rig = ranking_lost_once();
    let mut named = rig.uses(1, 8, &ranking_in("elsewhere"));
    named.extend(rig.sought(1, &[8]));
    let folders: Vec<String> = loads(named).into_iter().map(|load| load.package).collect();
    assert_eq!(folders, ["elsewhere"]);
}

#[test]
fn a_pause_after_a_worker_was_lost_goes_on_though_the_model_is_named_anew_in_the_same_folder() {
    let mut rig = ranking_lost_once();
    rig.uses(1, 8, &ranking_in("whole"));
    assert_eq!(sought_ranking(&mut rig), Vec::<String>::new());
    rig.pass(Duration::from_secs(10));
    rig.tick();
    assert_eq!(sought_ranking(&mut rig), ["whole"]);
}

fn layout_beside(model: u32, folder: &str) -> EngineAsk {
    let beside = Some(PackageAt { folder: folder.to_owned(), ..package(3, ModelKind::Lines) });
    let number = if model == 8 { 2 } else { 4 };
    EngineAsk::Uses { model, package: package(number, ModelKind::Layout), beside }
}

#[test]
fn a_layout_model_that_was_struck_is_tried_anew_once_another_names_their_lines_model_in_another_folder() {
    let pages = worker(ModelKind::Layout, CARD);
    let mut rig = joined_with(one_card(1_000), Tariff(Box::new(by_folder)));
    rig.ask(1, layout_beside(8, "whole"));
    rig.ask(1, waits(8, 1_000));
    assert_eq!(rig.news(pages, out_of_memory()), [end(pages), unable(0, NO_ROOM)]);
    let folders: Vec<String> =
        loads(rig.ask(1, layout_beside(9, "elsewhere"))).into_iter().map(|load| load.package).collect();
    assert_eq!(folders, ["elsewhere", "models/2"]);
}

#[test]
fn a_size_that_only_the_old_folder_had_is_not_told_as_a_load_that_failed() {
    let (mut rig, _) = foldered(1_000, "whole");
    rig.ask(1, waits(8, 1_000));
    rig.news(reader(), loaded(2, &reading()));
    rig.uses(1, 8, &in_folder("small"));
    let sizes: Vec<u32> =
        loads(rig.news(reader(), WorkerNews::Unloaded { model: 2 })).into_iter().map(|load| load.size).collect();
    assert_eq!((sizes, whys(&mut rig)), (vec![2], vec!["work waits for it".to_owned()]));
}
