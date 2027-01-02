use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::channel;
use std::time::Duration;

use sift_agent::devices::DeviceReader;
use sift_agent::known::{CardsRead, DeviceRead, DevicesRead, PackageOpening, Pricer, SampleTaken, WorkerKey};
use sift_agent::machine::{AgentEffect, AgentEvent, Machine};
use sift_core::time::Moment;
use sift_model::formula::{Formula, Purpose};
use sift_model::libraries::ModelRoute;
use sift_model::prepared_rows::PreparedRows;
use sift_model::priced::{FormPriced, ModelPriced};
use sift_model::rung::Rung;
use sift_model::unfit::Unfit;
use sift_plan::hosting::ModelId;
use sift_proto::agent::AgentTold;
use sift_proto::asks::{EngineAsk, PackageAt};
use sift_proto::worker::{ModelKind, WorkerOrder};
use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_testkit::clock::until;
use sift_testkit::memory::{Memory, stalled_read};
use sift_testkit::tiny::tokenizer;

use crate::devices::{RECIPE, memory, pricing};
use crate::piped::{Engine, Peer, Served, Setting, served_as, usual};
use crate::rig::{
    CARD, Lane, Rig, answer, call, card_and_processor, load_order, loaded, package, processor_only, rows, start,
    tariff, tell, vectors, worker,
};
use crate::shell::{answered_state, joined_engine};

const UNABLE: &str = "the model cannot be loaded on any device of this agent";
const UNOPENED: &str = "the model's files there could not be read";
const NO_WORDS: &str = "is missing";
const IN_TIME: Duration = Duration::from_secs(5);
const FILES_OF_THE_WORDS: u64 = 2;

struct BothAtOnce;

impl DeviceReader for BothAtOnce {
    fn first(&mut self) -> DevicesRead {
        self.read()
    }

    fn read(&mut self) -> DevicesRead {
        DevicesRead { devices: card_and_processor(), cards: CardsRead::Done, processor: SampleTaken::Fresh }
    }
}

fn packaged(files: &Memory, number: u8) -> Result<PackageAt, Failure> {
    let named = package(number, ModelKind::Embedding);
    let folder = PathBuf::from(named.hash.to_string());
    files.write(&folder.join("package.json"), RECIPE.as_bytes())?;
    files.write(&folder.join("tokenizer.json"), tokenizer().as_bytes())?;
    for graphs in ["graphs.cpu", "graphs.gpu"] {
        files.write(&folder.join(graphs).join("weights.safetensors"), &[0; 100])?;
    }
    Ok(PackageAt { folder: named.hash.to_string(), ..named })
}

fn priced_from(files: &Arc<Memory>) -> Box<dyn Pricer> {
    let files: Arc<dyn Files> = Arc::<Memory>::clone(files);
    Box::new(pricing(files, ModelRoute::Rtx))
}

fn served_from(files: &Arc<Memory>) -> Served {
    served_as(Setting { pricer: priced_from(files), reader: Some(Box::new(BothAtOnce)), ..usual() })
}

fn uses(engine: &mut Engine, model: u32, package: &PackageAt) {
    engine.ask(&EngineAsk::Uses { model, package: package.clone(), beside: None });
}

struct Waited<T, R> {
    held: T,
    found: Option<R>,
}

fn waited<T: Send + 'static, R: Send + 'static>(
    mut held: T,
    find: fn(&mut T) -> Option<R>,
    over: impl FnOnce(),
) -> io::Result<Waited<T, R>> {
    let (out, heard) = channel();
    let waiting = std::thread::spawn(move || {
        out.send(find(&mut held)).ok()?;
        Some(held)
    });
    let found = heard.recv_timeout(IN_TIME).ok().flatten();
    over();
    let after = waiting.join().ok().flatten().ok_or_else(|| io::Error::other("the waiting broke"))?;
    Ok(Waited { held: after, found })
}

fn called(worker: &mut Peer) -> Option<u64> {
    let called = |order| if let WorkerOrder::Call(call) = order { Some(call.head.id) } else { None };
    std::iter::from_fn(|| worker.order()).find_map(called)
}

fn answered(engine: &mut Engine) -> Option<u64> {
    let Some(AgentTold::Answer(answer)) = engine.told() else { return None };
    (answer.work == vectors()).then_some(answer.id)
}

fn both(files: &Memory) -> io::Result<[PackageAt; 2]> {
    let one = packaged(files, 1).map_err(io::Error::other)?;
    Ok([one, packaged(files, 2).map_err(io::Error::other)?])
}

fn loaded_with(served: &Served, package: &PackageAt) -> io::Result<(Engine, Peer)> {
    let mut engine = joined_engine(served)?;
    uses(&mut engine, 7, package);
    engine.ask(&EngineAsk::Sought { models: vec![7] });
    let mut worker = served.peers.recv().map_err(io::Error::other)?;
    worker.say(&loaded(1, package));
    assert!(matches!(engine.told(), Some(AgentTold::Facts { .. })));
    Ok((engine, worker))
}

#[test]
fn a_package_is_read_once_for_every_device_and_every_engine() -> io::Result<()> {
    let files = Arc::new(memory());
    let [one, other] = both(&files)?;
    let served = served_from(&files);
    let mut first = joined_engine(&served)?;
    uses(&mut first, 7, &one);
    uses(&mut first, 8, &other);
    first.ask(&EngineAsk::Sought { models: vec![7, 8] });
    let mut worker = served.peers.recv().map_err(io::Error::other)?;
    let loads = std::iter::from_fn(|| worker.order()).filter(|order| matches!(order, WorkerOrder::Load(_)));
    assert_eq!(loads.take(2).count(), 2);
    let by_the_first = files.faults.reads();
    let mut second = joined_engine(&served)?;
    uses(&mut second, 3, &one);
    uses(&mut second, 4, &other);
    answered_state(&mut second);
    assert_eq!([by_the_first, files.faults.reads()], [2 * FILES_OF_THE_WORDS; 2]);
    drop(first);
    served.close(second, Some(worker));
    Ok(())
}

#[test]
fn a_call_in_hand_is_answered_while_a_join_brings_a_model_that_is_still_read() -> io::Result<()> {
    let files = Arc::new(memory());
    let [one, other] = both(&files)?;
    let served = served_from(&files);
    let (mut first, mut worker) = loaded_with(&served, &one)?;
    first.ask(&call(100, 7, Lane::Search, rows()));
    let in_hand = called(&mut worker).unwrap_or(0);
    let stall = stalled_read(&files.faults, &other.folder);
    let mut second = joined_engine(&served)?;
    uses(&mut second, 8, &other);
    until(|| stall.met());
    worker.say(&answer(in_hand));
    let first = waited(first, answered, || stall.end())?;
    assert_eq!(first.found, Some(100));
    drop(first);
    served.close(second, Some(worker));
    Ok(())
}

#[test]
fn a_call_that_an_engine_sends_behind_a_model_that_is_still_read_reaches_its_worker_first() -> io::Result<()> {
    let files = Arc::new(memory());
    let [one, other] = both(&files)?;
    let served = served_from(&files);
    let (mut engine, worker) = loaded_with(&served, &one)?;
    let stall = stalled_read(&files.faults, &other.folder);
    uses(&mut engine, 8, &other);
    engine.ask(&call(100, 7, Lane::Search, rows()));
    until(|| stall.met());
    let worker = waited(worker, called, || stall.end())?;
    assert_eq!(worker.found, Some(1));
    served.close(engine, Some(worker.held));
    Ok(())
}

#[test]
fn a_package_that_no_thread_can_be_started_for_or_whose_reading_breaks_is_told_with_why() -> io::Result<()> {
    let broken = "the work broke off: the fake files broke on reading";
    for (unstarted, why) in [(Some("sift-agent-pricing"), "no thread is free"), (None, broken)] {
        let files = Arc::new(memory());
        let one = packaged(&files, 1).map_err(io::Error::other)?;
        files.faults.unwind_on_read(&one.folder, 0);
        let served = served_as(Setting { pricer: priced_from(&files), unstarted, ..usual() });
        let mut engine = joined_engine(&served)?;
        uses(&mut engine, 7, &one);
        let Some(AgentTold::Unable { call: 0, model: 7, reason }) = engine.told() else {
            return Err(io::Error::other("nothing was told"));
        };
        let begins = format!("{UNABLE}: {}: {UNOPENED}: {why}", one.folder);
        assert_eq!(reason.get(..begins.len()), Some(begins.as_str()), "{reason}");
        served.close(engine, None);
    }
    Ok(())
}

struct Shelved;

impl Pricer for Shelved {
    fn priced(&self, package: &PackageAt, _device: &DeviceRead) -> Result<ModelPriced, Unfit> {
        Err(Unfit::Config(format!("was read at {} by the thread that serves every engine", package.folder)))
    }

    fn opening(&self, _package: &PackageAt) -> Option<PackageOpening> {
        Some(Box::new(|| Ok(Box::new(tariff()))))
    }
}

fn shelved(devices: Vec<DeviceRead>) -> Rig {
    let mut rig = Rig { machine: Machine::new(Box::new(Shelved)), now: Moment::at(0) };
    rig.read(devices);
    rig.join(1);
    rig.join(2);
    rig
}

fn text() -> PackageAt {
    package(1, ModelKind::Embedding)
}

fn at(folder: &str) -> PackageAt {
    PackageAt { folder: folder.to_owned(), ..text() }
}

fn open(package: &PackageAt) -> AgentEffect {
    AgentEffect::Open { model: ModelId(1), package: package.clone() }
}

fn opened(rig: &mut Rig, package: &PackageAt) -> Vec<AgentEffect> {
    let pricer: Box<dyn Pricer> = Box::new(tariff());
    rig.feed(AgentEvent::Opened { model: ModelId(1), package: package.clone(), pricer: Ok(pricer) })
}

fn unopened(rig: &mut Rig, package: &PackageAt) -> Vec<AgentEffect> {
    let unfit = Err(Unfit::Config(NO_WORDS.to_owned()));
    rig.feed(AgentEvent::Opened { model: ModelId(1), package: package.clone(), pricer: unfit })
}

fn unable(call: u64) -> AgentEffect {
    let reason = format!("{UNABLE}: {}", Unfit::Config(NO_WORDS.to_owned()));
    tell(1, AgentTold::Unable { call, model: 7, reason })
}

fn embedder() -> WorkerKey {
    worker(ModelKind::Embedding, CARD)
}

fn loads(package: &PackageAt) -> [AgentEffect; 2] {
    [start(embedder()), load_order(embedder(), 1, package)]
}

#[test]
fn a_call_of_a_package_that_is_still_read_waits_and_is_loaded_for_once_it_is_open() {
    for lane in [Lane::Bulk, Lane::Search] {
        let mut rig = shelved(card_and_processor());
        assert_eq!(rig.uses(1, 7, &text()), [open(&text())]);
        assert_eq!(rig.ask(1, call(100, 7, lane, rows())), []);
        assert_eq!(opened(&mut rig, &text()), loads(&text()));
    }
}

#[test]
fn a_package_is_opened_once_however_many_engines_join_and_devices_come() {
    let mut rig = shelved(processor_only());
    assert_eq!(rig.uses(1, 7, &text()), [open(&text())]);
    assert_eq!(rig.uses(2, 3, &text()), []);
    assert_eq!(opened(&mut rig, &text()), []);
    rig.join(3);
    assert_eq!(rig.uses(3, 5, &text()), []);
    assert_eq!(rig.read(card_and_processor()), []);
    assert_eq!(rig.sought(3, &[5]), loads(&text()));
}

#[test]
fn a_device_that_comes_and_a_folder_that_is_not_here_leave_a_package_that_is_still_read_alone() {
    let mut rig = shelved(processor_only());
    assert_eq!(rig.uses(1, 7, &text()), [open(&text())]);
    assert_eq!(rig.read(card_and_processor()), []);
    assert_eq!(rig.uses(2, 3, &at("")), []);
    assert_eq!(rig.ask(1, call(100, 7, Lane::Bulk, rows())), []);
    assert_eq!(opened(&mut rig, &text()), loads(&text()));
}

#[test]
fn a_package_that_cannot_be_opened_is_told_with_why_and_opened_anew_for_the_next_engine() {
    let mut rig = shelved(card_and_processor());
    rig.uses(1, 7, &text());
    rig.ask(1, call(100, 7, Lane::Bulk, rows()));
    assert_eq!(unopened(&mut rig, &text()), [unable(100), unable(0)]);
    assert_eq!(rig.ask(1, call(101, 7, Lane::Bulk, rows())), [unable(101)]);
    assert_eq!(rig.uses(2, 3, &text()), [open(&text())]);
    assert_eq!(rig.ask(1, call(102, 7, Lane::Bulk, rows())), []);
    assert_eq!(opened(&mut rig, &text()), loads(&text()));
}

#[test]
fn a_device_that_comes_while_a_package_is_opened_anew_does_not_tell_the_last_failure_again() {
    let mut rig = shelved(processor_only());
    rig.uses(1, 7, &text());
    assert_eq!(unopened(&mut rig, &text()), [unable(0)]);
    assert_eq!(rig.uses(1, 7, &text()), [open(&text())]);
    let mut card_alone = card_and_processor();
    card_alone.retain(|device| device.place == CARD);
    assert_eq!(rig.read(card_alone), []);
    assert_eq!(rig.ask(1, call(100, 7, Lane::Bulk, rows())), []);
}

#[test]
fn a_package_without_a_folder_here_is_not_opened() {
    let mut rig = shelved(card_and_processor());
    let told = rig.uses(1, 7, &at(""));
    let unable = |effect: &AgentEffect| matches!(effect, AgentEffect::Tell { told: AgentTold::Unable { .. }, .. });
    assert_eq!(told.iter().map(unable).collect::<Vec<_>>(), [true]);
}

#[test]
fn a_folder_told_while_another_is_still_read_is_opened_where_that_one_fails() {
    let (first, other) = (at("models/first"), at("models/other"));
    let mut rig = shelved(card_and_processor());
    assert_eq!(rig.uses(1, 7, &first), [open(&first)]);
    assert_eq!(rig.uses(2, 3, &other), []);
    assert_eq!(unopened(&mut rig, &first), [open(&other)]);
    assert_eq!(rig.ask(1, call(100, 7, Lane::Bulk, rows())), []);
    assert_eq!(opened(&mut rig, &other), loads(&other));
}

#[test]
fn a_folder_told_while_another_is_still_read_is_taken_without_reading_it_once_that_one_is_open() {
    let (first, other) = (at("models/first"), at("models/other"));
    let mut rig = shelved(card_and_processor());
    rig.uses(1, 7, &first);
    rig.uses(2, 3, &other);
    assert_eq!(opened(&mut rig, &first), []);
    assert_eq!(rig.sought(1, &[7]), loads(&other));
}

#[test]
fn a_package_that_could_not_be_opened_is_opened_once_its_files_are_fetched() {
    let mut rig = shelved(card_and_processor());
    rig.uses(1, 7, &text());
    unopened(&mut rig, &text());
    rig.feed(AgentEvent::Fetching { package: text().hash, folder: text().folder });
    assert_eq!(rig.uses(1, 7, &text()), []);
    assert_eq!(rig.ask(1, call(100, 7, Lane::Bulk, rows())), []);
    assert_eq!(rig.feed(AgentEvent::Fetched { package: text().hash, failed: None }), [open(&text())]);
    assert_eq!(opened(&mut rig, &text()), loads(&text()));
}

#[test]
fn an_opened_package_is_priced_without_a_read_wherever_its_words_lie_and_nowhere_else() -> Result<(), Failure> {
    let files = Arc::new(memory());
    let one = packaged(&files, 1)?;
    let pricer = priced_from(&files);
    let opened = pricer.opening(&one).map(|opening| opening());
    let Some(Ok(opened)) = opened else { return Err(Failure::Missing(PathBuf::from(one.folder))) };
    let reads = files.faults.reads();
    let forms = |at: &PackageAt| {
        let on = |device: &DeviceRead| opened.priced(at, device).map(|list| list.forms);
        card_and_processor().iter().map(on).collect::<Result<Vec<_>, _>>()
    };
    let formula = Formula::read(RECIPE.as_bytes()).map_err(|_unfit| Failure::Damaged(PathBuf::from("package.json")))?;
    let largest = Rung { rows: formula.most_rows(), tokens: formula.longest_row() };
    let sizes = |lists: Vec<Vec<FormPriced>>| lists.concat().iter().map(|form| (form.size, form.bytes)).collect();
    let expected =
        vec![(largest.rows, PreparedRows::of(Purpose::Embedding, largest).needs(Purpose::Embedding, 100)), (8, 100)];
    assert_eq!(forms(&one).map(sizes), Ok(expected));
    for missing in ["package.json", "tokenizer.json"] {
        let elsewhere = PathBuf::from("elsewhere").join(missing);
        for file in ["package.json", "tokenizer.json", "graphs.cpu/weights.safetensors"] {
            if file != missing {
                files.write(&elsewhere.join(file), &[0; 100])?;
            }
        }
        let there = PackageAt { folder: elsewhere.to_string_lossy().into_owned(), ..one.clone() };
        assert_eq!(forms(&there), Err(Unfit::Unreadable(Failure::Missing(elsewhere.join(missing)))));
    }
    assert_eq!(files.faults.reads(), reads);
    Ok(())
}

#[test]
fn a_package_is_opened_before_it_is_priced_where_its_words_or_the_libraries_that_prepare_it_have_to_be_read() {
    let files = Arc::new(memory());
    let kinds = [ModelKind::Embedding, ModelKind::Ranking, ModelKind::Layout, ModelKind::Lines, ModelKind::Reading];
    for (route, wanted) in [(ModelRoute::TensorRt, [true, true, false, false, false]), (ModelRoute::Rtx, [true; 5])] {
        let pricer = pricing(Arc::<Memory>::clone(&files), route);
        let opens = |kind: &ModelKind| pricer.opening(&package(1, *kind)).is_some();
        assert_eq!(kinds.each_ref().map(opens), wanted, "{route:?}");
    }
}
