use sift_agent::machine::AgentEvent;
use sift_proto::asks::PackageAt;
use sift_proto::worker::{ModelKind, WorkerNews};

use crate::crowding::{assert_asked_alone, loading_beside_a_small_one, out_of_memory, reader};
use crate::folders::{ELSEWHERE, WHOLE, by_folder, loads, paged, text, whys};
use crate::rig::{CPU, Rig, end, joined_with, load_order, package, processor_only, start, waits, worker};

fn assert_tried_anew_from_the_new_folder(rig: &mut Rig) {
    let processor = worker(ModelKind::Embedding, CPU);
    assert_eq!(rig.uses(2, 3, &text(ELSEWHERE)), []);
    let failed = WorkerNews::Failed { call: 0, model: 1, reason: "the file is damaged".to_owned() };
    let again = [end(processor), start(processor), load_order(processor, 1, &text(ELSEWHERE))];
    assert_eq!(rig.news(processor, failed), again);
    assert_eq!(whys(rig).last(), Some(&"a search asks for it".to_owned()));
}

fn loading_on_the_processor() -> Rig {
    let mut rig = joined_with(processor_only(), by_folder());
    rig.join(2);
    rig.uses(1, 7, &text(WHOLE));
    rig.uses(1, 8, &package(5, ModelKind::Reading));
    assert_eq!(loads(rig.sought(1, &[7])).len(), 1);
    rig
}

#[test]
fn a_load_that_fails_alone_from_a_folder_that_gave_way_does_not_strike_the_form_of_the_new_folder() {
    assert_tried_anew_from_the_new_folder(&mut loading_on_the_processor());
}

#[test]
fn a_load_that_fails_beside_another_from_a_folder_that_gave_way_does_not_wait_for_room() {
    let mut rig = loading_on_the_processor();
    assert_eq!(loads(rig.sought(1, &[8])).len(), 1);
    assert_tried_anew_from_the_new_folder(&mut rig);
}

#[test]
fn a_load_that_fails_from_a_folder_that_was_taken_again_strikes_its_form() {
    let mut rig = loading_on_the_processor();
    rig.uses(2, 3, &text(ELSEWHERE));
    rig.uses(1, 7, &text(WHOLE));
    let processor = worker(ModelKind::Embedding, CPU);
    let failed = WorkerNews::Failed { call: 0, model: 1, reason: "the file is damaged".to_owned() };
    assert_eq!(loads(rig.news(processor, failed)), []);
    assert_eq!(whys(&mut rig), ["the processor could not load it: the file is damaged"]);
}

#[test]
fn a_layout_model_whose_lines_model_gave_way_to_another_folder_is_tried_anew_when_its_load_fails() {
    let mut rig = joined_with(processor_only(), by_folder());
    rig.ask(1, paged(WHOLE, WHOLE));
    let folders = |effects| loads(effects).into_iter().map(|load| load.package).collect::<Vec<String>>();
    assert_eq!(folders(rig.sought(1, &[7])), [WHOLE, WHOLE]);
    assert_eq!(rig.ask(1, paged(WHOLE, ELSEWHERE)), []);
    let failed = WorkerNews::Failed { call: 0, model: 1, reason: "the file is damaged".to_owned() };
    assert_eq!(folders(rig.news(worker(ModelKind::Layout, CPU), failed)), [ELSEWHERE, WHOLE]);
}

#[test]
fn a_worker_that_ends_while_it_loads_from_a_folder_that_gave_way_does_not_strike_the_form_of_the_new_folder() {
    let mut rig = loading_on_the_processor();
    rig.uses(2, 3, &text(ELSEWHERE));
    let worker = worker(ModelKind::Embedding, CPU);
    let again = [end(worker), start(worker), load_order(worker, 1, &text(ELSEWHERE))];
    assert_eq!(rig.feed(AgentEvent::Ended { worker, why: "it crashed".to_owned() }), again);
}

#[test]
fn a_model_that_found_no_room_from_the_old_folder_is_tried_beside_another_again_from_the_new_one() {
    let mut rig = loading_beside_a_small_one();
    rig.news(reader(), out_of_memory());
    assert_asked_alone(&mut rig);
    let elsewhere = PackageAt { folder: ELSEWHERE.to_owned(), ..package(2, ModelKind::Reading) };
    assert_eq!(rig.uses(1, 8, &elsewhere), []);
    assert_eq!(rig.ask(1, waits(7, 1_000)), []);
    let mut found = loads(rig.news(reader(), out_of_memory()));
    found.sort_by_key(|load| load.model);
    let folders: Vec<String> = found.into_iter().map(|load| load.package).collect();
    assert_eq!(folders, ["models/1", ELSEWHERE]);
}
