use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::channel;
use std::time::Duration;

use sift_core::page::DecoderTask;
use sift_core::time::{Clock, Deadline};
use sift_infer::work::held::MOST_MODELS_HELD;
use sift_model::onnx::{
    GRAPH_INITIALIZER, GRAPH_NODE, GRAPH_OUTPUT, NODE_INPUT, NODE_NAME, NODE_OPERATOR, NODE_OUTPUT,
};
use sift_model::package::Device;
use sift_model::protobuf::Emitter;
use sift_model::reading_package::ReadingPackage;
use sift_proto::calls::{CallWork, CropAsked};
use sift_proto::stream::send;
use sift_proto::worker::{CallAt, ModelKind, WorkerNews, WorkerOrder, WorkerSign};
use sift_store::disk::Disk;
use sift_testkit::clock::Still;
use sift_testkit::tiny::TinyModel;

use crate::Tested;
use crate::decoder::{brief, crop};
use crate::reading_decoder::{bench, opened_reader};
use crate::rig::{model, model_folder};
use crate::signs::{LOADER_THREAD, Paced0, WAIT, WORKER_THREAD};
use crate::talk::{HELD, called, graph_form, greeted, hello, loading};

const ROWS_HELD: u32 = 2;
const TRAPPED_ROWS: i64 = 3;
const SEATS_TRAPPED: u32 = 3;
const MOST_TURNS: u64 = 600;
const GRAPH_OF_MODEL: u32 = 7;
const TENSOR_KIND: u32 = 2;
const TENSOR_LABEL: u32 = 8;
const TENSOR_BYTES: u32 = 9;
const VALUE_LABEL: u32 = 1;
const VALUE_TYPE: u32 = 2;
const TYPE_OF_TENSOR: u32 = 1;
const TENSOR_ELEMENT: u32 = 1;
const TENSOR_SHAPE: u32 = 2;
const WHOLE: u64 = 7;

fn read_of(seed: u64) -> Result<CallWork, Box<dyn std::error::Error>> {
    Ok(CallWork::Read { crops: vec![CropAsked { task: DecoderTask::Text, picture: crop(seed, [24, 24])? }] })
}

fn assert_loads_the_second(second: ModelKind, folder: &Path, size: u32) -> Result<Paced0, Box<dyn std::error::Error>> {
    let (source, package, _loaded) = model(TinyModel::Qwen3)?;
    let mut worker = Paced0::begun()?;
    worker.hold(LOADER_THREAD, 1);
    let first = model_folder(&source, &package);
    send(&mut worker.to, &loading(HELD, ModelKind::Embedding, &first, graph_form(), 0))?;
    worker.reached.recv_timeout(WAIT)?;
    send(&mut worker.to, &WorkerOrder::Unload { model: HELD })?;
    assert_eq!(worker.hear()?, WorkerNews::Unloaded { model: HELD });
    send(&mut worker.to, &loading(HELD, second, folder, graph_form(), size))?;
    send(&mut worker.to, &hello())?;
    assert!(matches!(worker.hear()?, WorkerNews::Greeted { .. }));
    worker.clock.release.release();
    let loaded = worker.hear()?;
    let WorkerNews::Loaded { model: HELD, facts, .. } = loaded else {
        return Err(format!("not loaded: {loaded:?}").into());
    };
    assert_ne!(facts.package, package.name(), "the first load was told");
    send(&mut worker.to, &hello())?;
    assert!(matches!(worker.hear()?, WorkerNews::Greeted { .. }));
    Ok(worker)
}

#[test]
fn a_model_loaded_unloaded_and_loaded_again_keeps_the_second_load_alone_and_says_one() -> Tested {
    let (source, package, _loaded) = model(TinyModel::Ranker)?;
    let mut worker = assert_loads_the_second(ModelKind::Ranking, &model_folder(&source, &package), 0)?;
    send(&mut worker.to, &called(5, HELD, CallWork::Rank { pairs: vec![vec![1, 2]] }))?;
    let answered = worker.hear()?;
    assert!(matches!(&answered, WorkerNews::Answer(answer) if answer.id == 5), "{answered:?}");
    worker.ended()
}

#[test]
fn a_load_that_was_unloaded_while_it_ran_is_dropped_without_a_word() -> Tested {
    let (source, package, _loaded) = model(TinyModel::Qwen3)?;
    let mut worker = Paced0::begun()?;
    worker.hold(LOADER_THREAD, 1);
    let folder = model_folder(&source, &package);
    send(&mut worker.to, &loading(HELD, ModelKind::Embedding, &folder, graph_form(), 0))?;
    worker.reached.recv_timeout(WAIT)?;
    send(&mut worker.to, &WorkerOrder::Unload { model: HELD })?;
    assert_eq!(worker.hear()?, WorkerNews::Unloaded { model: HELD });
    worker.clock.release.release();
    send(&mut worker.to, &loading(2, ModelKind::Embedding, &folder, graph_form(), 0))?;
    let next = worker.hear()?;
    assert!(matches!(next, WorkerNews::Loaded { model: 2, .. }), "{next:?}");
    send(&mut worker.to, &called(5, HELD, CallWork::Encode { rows: vec![vec![1]] }))?;
    let reason = "the worker does not hold that model".to_owned();
    assert_eq!(worker.hear()?, WorkerNews::Refused { call: 5, reason });
    worker.ended()
}

#[test]
fn crops_admitted_after_the_second_load_are_answered() -> Tested {
    let reading = bench()?;
    let folder = brief(&reading.folder(), ReadingPackage::identity)?;
    let mut worker = assert_loads_the_second(ModelKind::Reading, &folder, 1)?;
    send(&mut worker.to, &called(5, HELD, read_of(1)?))?;
    assert_eq!(worker.hear()?, WorkerNews::Waits { model: HELD });
    for _ in 0..MOST_TURNS {
        send(&mut worker.to, &WorkerOrder::Turn { model: HELD })?;
        let said = worker.hear()?;
        if let WorkerNews::Answer(answer) = said {
            assert_eq!(answer.id, 5);
            assert!(matches!(worker.hear()?, WorkerNews::Turned { waits: false, .. }));
            return worker.ended();
        }
        assert!(matches!(said, WorkerNews::Turned { waits: true, .. }), "{said:?}");
    }
    Err("the crop was never read".into())
}

fn loaded_reader(worker: &mut Paced0, folder: &Path) -> Tested {
    send(&mut worker.to, &loading(HELD, ModelKind::Reading, folder, graph_form(), ROWS_HELD))?;
    let said = worker.hear()?;
    let WorkerNews::Loaded { .. } = said else { return Err(format!("not loaded: {said:?}").into()) };
    send(&mut worker.to, &called(1, HELD, read_of(1)?))?;
    assert_eq!(worker.hear()?, WorkerNews::Waits { model: HELD });
    Ok(send(&mut worker.to, &called(2, HELD, read_of(2)?))?)
}

fn turned_until_a_sign(worker: &mut Paced0, wanted: &WorkerSign) -> Result<bool, Box<dyn std::error::Error>> {
    send(&mut worker.to, &WorkerOrder::Turn { model: HELD })?;
    let mut signed = false;
    loop {
        let said = worker.hear()?;
        if let WorkerNews::Turned { waits, .. } = said {
            return if waits { Ok(signed) } else { Err("the crops ran out before a sign named them".into()) };
        }
        signed |= said == WorkerNews::Sign(wanted.clone());
    }
}

#[test]
fn a_turn_is_signed_with_the_calls_its_desk_holds() -> Tested {
    let reading = bench()?;
    let mut worker = Paced0::begun()?;
    loaded_reader(&mut worker, &reading.folder())?;
    drop(std::mem::replace(&mut worker.ticks, channel().0));
    let running = vec![CallAt { id: 1, done: 0 }, CallAt { id: 2, done: 0 }];
    let wanted = WorkerSign { loading: Vec::new(), running };
    let mut signed = false;
    for _ in 0..MOST_TURNS {
        signed = turned_until_a_sign(&mut worker, &wanted)?;
        if signed {
            break;
        }
    }
    assert!(signed, "no sign named the calls of a turn");
    worker.ended()
}

#[test]
fn after_a_turn_the_calls_its_desk_still_holds_are_signed_no_more() -> Tested {
    let reading = bench()?;
    let (source, package, _loaded) = model(TinyModel::Qwen3)?;
    let mut worker = Paced0::begun()?;
    loaded_reader(&mut worker, &reading.folder())?;
    send(&mut worker.to, &loading(3, ModelKind::Embedding, &model_folder(&source, &package), graph_form(), 0))?;
    assert!(matches!(worker.hear()?, WorkerNews::Loaded { model: 3, .. }));
    send(&mut worker.to, &WorkerOrder::Turn { model: HELD })?;
    let turned = worker.hear()?;
    assert!(matches!(turned, WorkerNews::Turned { waits: true, .. }), "{turned:?}");
    worker.hold(WORKER_THREAD, 1);
    send(&mut worker.to, &called(9, 3, CallWork::Encode { rows: vec![vec![1]] }))?;
    worker.reached.recv_timeout(WAIT)?;
    worker.ticks.send(())?;
    let running = vec![CallAt { id: 9, done: 0 }];
    assert_eq!(worker.hear()?, WorkerNews::Sign(WorkerSign { loading: Vec::new(), running }));
    worker.clock.release.release();
    assert!(matches!(worker.hear()?, WorkerNews::Answer(answer) if answer.id == 9));
    worker.ended()
}

fn step(operator: &str, takes: &[&str], gives: &str) -> Emitter {
    let mut node = Emitter::default();
    for name in takes {
        node.text(NODE_INPUT, name);
    }
    node.text(NODE_OUTPUT, gives);
    node.text(NODE_NAME, &format!("{gives}_step"));
    node.text(NODE_OPERATOR, operator);
    node
}

fn number(name: &str, value: i64) -> Emitter {
    let mut tensor = Emitter::default();
    tensor.natural(TENSOR_KIND, WHOLE);
    tensor.text(TENSOR_LABEL, name);
    tensor.bytes(TENSOR_BYTES, &value.to_le_bytes());
    tensor
}

fn told_as(name: &str) -> Emitter {
    let (mut tensor, mut kind, mut value) = (Emitter::default(), Emitter::default(), Emitter::default());
    tensor.natural(TENSOR_ELEMENT, WHOLE);
    tensor.message(TENSOR_SHAPE, &Emitter::default());
    kind.message(TYPE_OF_TENSOR, &tensor);
    value.text(VALUE_LABEL, name);
    value.message(VALUE_TYPE, &kind);
    value
}

fn trapped_rows() -> Vec<u8> {
    let (mut graph, mut whole) = (Emitter::default(), Emitter::default());
    for node in [
        step("Shape", &["real"], "trap_sides"),
        step("Gather", &["trap_sides", "trap_zero"], "trap_rows"),
        step("Div", &["trap_rows", "trap_too_many"], "trap_more"),
        step("Mul", &["trap_more", "trap_two"], "trap_place"),
        step("Gather", &["trap_sides", "trap_place"], "trap_end"),
    ] {
        graph.message(GRAPH_NODE, &node);
    }
    for (name, value) in [("trap_zero", 0), ("trap_two", 2), ("trap_too_many", TRAPPED_ROWS)] {
        graph.message(GRAPH_INITIALIZER, &number(name, value));
    }
    graph.message(GRAPH_OUTPUT, &told_as("trap_end"));
    whole.message(GRAPH_OF_MODEL, &graph);
    whole.finish()
}

fn breaking_beside() -> Result<(PathBuf, tempfile::TempDir), Box<dyn std::error::Error>> {
    let reading = bench()?;
    let folder = reading.folder();
    let decoder = reading.package.files(Device::Cpu).decoder;
    let mut bytes = fs::read(&decoder)?;
    bytes.extend(trapped_rows());
    let kept = tempfile::tempdir()?;
    let moved = kept.path().join(folder.file_name().ok_or("a name")?);
    fs::rename(&folder, &moved)?;
    let graph = moved.join(decoder.strip_prefix(&folder)?);
    fs::write(graph, bytes)?;
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(30));
    let renamed = moved.with_file_name(ReadingPackage::identity(&Disk::from(clock), &moved, deadline)?.to_string());
    fs::rename(&moved, &renamed)?;
    opened_reader(&renamed)?;
    Ok((renamed, kept))
}

#[test]
fn a_turn_that_breaks_down_fails_its_model_and_refuses_none_of_the_crops() -> Tested {
    let (folder, _kept) = breaking_beside()?;
    let mut talk = greeted()?;
    let loaded = talk.asked(&loading(HELD, ModelKind::Reading, &folder, graph_form(), SEATS_TRAPPED))?;
    assert!(matches!(loaded, WorkerNews::Loaded { .. }), "{loaded:?}");
    assert_eq!(talk.call(1, HELD, read_of(1)?)?, WorkerNews::Waits { model: HELD });
    for call in 2..=3 {
        talk.tell(&called(call, HELD, read_of(call)?))?;
    }
    let failed = talk.asked(&WorkerOrder::Turn { model: HELD })?;
    let WorkerNews::Failed { call: 0, model: HELD, reason } = failed else {
        return Err(format!("not failed: {failed:?}").into());
    };
    assert!(reason.starts_with("the runtime failed: ") && reason.contains("trap_end_step"), "{reason}");
    let next = talk.asked(&hello())?;
    assert!(matches!(next, WorkerNews::Greeted { .. }), "{next:?}");
    let gone = "the worker does not hold that model".to_owned();
    assert_eq!(talk.call(4, HELD, read_of(4)?)?, WorkerNews::Refused { call: 4, reason: gone });
    Ok(())
}

#[test]
fn a_load_of_one_model_more_than_may_wait_is_refused_at_once() -> Tested {
    let mut worker = Paced0::begun()?;
    worker.hold(LOADER_THREAD, 1);
    let nowhere = Path::new("no such package");
    let asked = |model| loading(model, ModelKind::Lines, nowhere, graph_form(), 0);
    send(&mut worker.to, &asked(1))?;
    worker.reached.recv_timeout(WAIT)?;
    let most = u32::try_from(MOST_MODELS_HELD)?;
    let past = most.saturating_add(1);
    for model in 2..=past {
        send(&mut worker.to, &asked(model))?;
    }
    let reason = "too many models wait to be loaded".to_owned();
    assert_eq!(worker.hear()?, WorkerNews::Failed { call: 0, model: past, reason });
    worker.clock.release.release();
    let mut failed = Vec::new();
    for _ in 0..most {
        let said = worker.hear()?;
        let WorkerNews::Failed { call: 0, model, .. } = said else { return Err(format!("{said:?}").into()) };
        failed.push(model);
    }
    assert_eq!(failed, (1..=most).collect::<Vec<u32>>());
    worker.ended()
}
