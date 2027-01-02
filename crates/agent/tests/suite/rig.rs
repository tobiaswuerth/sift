use std::time::Duration;

use sift_agent::driving::take;
use sift_agent::grouping::group_of;
use sift_agent::known::{
    CardsRead, DeviceRead, DevicesRead, DevicesSampled, Pricer, SampleTaken, WorkerKey, takes_turns,
};
use sift_agent::machine::{AgentEffect, AgentEvent, Machine};
use sift_core::hash::ContentHash;
use sift_core::page::DecoderTask;
use sift_core::time::Moment;
use sift_model::priced::{FormPriced, ModelPriced};
use sift_model::unfit::Unfit;
use sift_plan::hosting::DevicePlace;
use sift_proto::agent::{AgentSign, AgentTold};
use sift_proto::asks::{EngineAsk, PackageAt, WorkWaits};
use sift_proto::calls::{AnswerWork, CallHead, CallWork, CropAsked, ModelAnswer, ModelCall};
use sift_proto::lengths::RowLengths;
use sift_proto::page::Picture;
use sift_proto::worker::{
    LoadAt, ModelFacts, ModelForm, ModelKind, ModelLoad, PictureWindow, WorkerNews, WorkerOrder, WorkerSign,
};

pub(crate) const GIB: u64 = 1 << 30;
pub(crate) const HUNDREDTH: u64 = 10_000_000;
pub(crate) const MODEL_BYTES: u64 = 100;
pub(crate) const ROWS_SIZE: u32 = 32;
pub(crate) const SEATS: u32 = 4;
pub(crate) const CALL_SIZE: u64 = 16;
pub(crate) const WINDOW: u64 = 1 << 20;
pub(crate) const LOAD: Duration = Duration::from_millis(1);
pub(crate) const CARD: DevicePlace = DevicePlace::Card(0);
pub(crate) const CPU: DevicePlace = DevicePlace::Processor;

pub(crate) type Quote = dyn Fn(&PackageAt, &DeviceRead) -> Result<ModelPriced, Unfit> + Send;

pub(crate) struct Tariff(pub(crate) Box<Quote>);

impl Pricer for Tariff {
    fn priced(&self, package: &PackageAt, device: &DeviceRead) -> Result<ModelPriced, Unfit> {
        (self.0)(package, device)
    }
}

pub(crate) const fn form_on(place: DevicePlace) -> ModelForm {
    match place {
        DevicePlace::Card(_) => ModelForm::Prepared { folder: String::new(), device: String::new() },
        DevicePlace::Processor => ModelForm::Graph { threads: 1 },
    }
}

pub(crate) const fn size_of(kind: ModelKind) -> u32 {
    if takes_turns(kind) { SEATS } else { ROWS_SIZE }
}

pub(crate) const fn form_priced(form: ModelForm, size: u32) -> FormPriced {
    FormPriced { form, size, bytes: MODEL_BYTES, each: 1e-6, load: LOAD, preparing: Duration::ZERO }
}

pub(crate) fn quoted(package: &PackageAt, device: &DeviceRead, bytes: u64, load: Duration) -> ModelPriced {
    let each = if device.place == CPU { 1e-3 } else { 1e-6 };
    let form = FormPriced {
        form: form_on(device.place),
        size: size_of(package.kind),
        bytes,
        each,
        load,
        preparing: Duration::ZERO,
    };
    ModelPriced { forms: vec![form], withheld: None }
}

pub(crate) fn tariff() -> Tariff {
    Tariff(Box::new(|package, device| Ok(quoted(package, device, MODEL_BYTES, LOAD))))
}

pub(crate) fn device(place: DevicePlace, total: u64, free: u64) -> DeviceRead {
    let (name, driver) = match place {
        DevicePlace::Card(number) => (format!("card {number}"), DRIVER),
        DevicePlace::Processor => ("the processor".to_owned(), ""),
    };
    DeviceRead { place, name, driver: driver.to_owned(), total, free }
}

pub(crate) fn card_and_processor() -> Vec<DeviceRead> {
    vec![device(CARD, 10 * GIB, 10 * GIB), device(CPU, 64 * GIB, 64 * GIB)]
}

pub(crate) fn processor_only() -> Vec<DeviceRead> {
    vec![device(CPU, 64 * GIB, 64 * GIB)]
}

pub(crate) fn package(number: u8, kind: ModelKind) -> PackageAt {
    PackageAt { hash: ContentHash::of(&[number]), kind, folder: format!("models/{number}") }
}

pub(crate) const MOST_ROWS: u32 = 16;
pub(crate) const DRIVER: &str = "610.5";

pub(crate) const fn ahead(calls: u32) -> PictureWindow {
    PictureWindow { calls, bytes: WINDOW }
}

pub(crate) fn facts(package: &PackageAt) -> ModelFacts {
    match package.kind {
        ModelKind::Layout => ModelFacts { window: ahead(2 * SEATS), ..seating(package, 1) },
        ModelKind::Reading | ModelKind::Describing => seating(package, SEATS),
        ModelKind::Embedding | ModelKind::Ranking | ModelKind::Lines => seating(package, MOST_ROWS),
    }
}

pub(crate) fn seating(package: &PackageAt, most_rows: u32) -> ModelFacts {
    let window = ahead(most_rows.saturating_mul(2));
    ModelFacts {
        package: package.hash,
        width: 4,
        lengths: RowLengths::every(8),
        most_rows,
        sizes: vec![CALL_SIZE],
        window,
        apart: false,
    }
}

pub(crate) fn loaded(model: u32, package: &PackageAt) -> WorkerNews {
    WorkerNews::Loaded { model, facts: facts(package), micros: 5 }
}

pub(crate) fn loaded_seating(model: u32, package: &PackageAt, seats: u32) -> WorkerNews {
    WorkerNews::Loaded { model, facts: seating(package, seats), micros: 5 }
}

pub(crate) fn loading_sign(model: u32) -> WorkerNews {
    let step = LoadAt { model, step: 1, steps: 3, prepares: false };
    WorkerNews::Sign(WorkerSign { loading: vec![step], running: Vec::new() })
}

pub(crate) fn worker(kind: ModelKind, place: DevicePlace) -> WorkerKey {
    WorkerKey { group: group_of(kind, &form_on(place)), device: device(place, 0, 0).id() }
}

pub(crate) fn load_order(at: WorkerKey, model: u32, package: &PackageAt) -> AgentEffect {
    let load = ModelLoad {
        model,
        kind: package.kind,
        package: package.folder.clone(),
        form: form_on(at.device.place),
        size: size_of(package.kind),
    };
    order(at, WorkerOrder::Load(load))
}

pub(crate) const fn order(worker: WorkerKey, order: WorkerOrder) -> AgentEffect {
    AgentEffect::Order { worker, order }
}

pub(crate) const fn start(worker: WorkerKey) -> AgentEffect {
    AgentEffect::Start { worker }
}

pub(crate) const fn end(worker: WorkerKey) -> AgentEffect {
    AgentEffect::End { worker }
}

pub(crate) const fn tell(engine: u32, told: AgentTold) -> AgentEffect {
    AgentEffect::Tell { engine, told }
}

pub(crate) fn facts_told(engine: u32, number: u32, package: &PackageAt, ahead: u32) -> AgentEffect {
    tell(engine, AgentTold::Facts { model: number, facts: facts(package), size: CALL_SIZE, ahead })
}

pub(crate) fn failed(engine: u32, call: u64, model: u32, reason: &str) -> AgentEffect {
    tell(engine, AgentTold::Failed { call, model, reason: reason.to_owned() })
}

pub(crate) fn rows() -> CallWork {
    CallWork::Encode { rows: vec![vec![1, 2]] }
}

pub(crate) fn pictures() -> Vec<Picture> {
    Picture::new(1, 1, vec![0; 3]).into_iter().collect()
}

pub(crate) fn crops() -> CallWork {
    let crop = |picture| CropAsked { task: DecoderTask::Text, picture };
    CallWork::Read { crops: pictures().into_iter().map(crop).collect() }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Lane {
    Bulk,
    Search,
}

pub(crate) fn call(id: u64, model: u32, lane: Lane, work: CallWork) -> EngineAsk {
    EngineAsk::Call(ModelCall { head: CallHead { id, model, search: lane == Lane::Search }, work })
}

pub(crate) fn called(worker: WorkerKey, agent: u64, model: u32, lane: Lane, work: CallWork) -> AgentEffect {
    let head = CallHead { id: agent, model, search: lane == Lane::Search };
    order(worker, WorkerOrder::Call(ModelCall { head, work }))
}

pub(crate) fn vectors() -> AnswerWork {
    AnswerWork::Vectors { width: 1, values: vec![1.0] }
}

pub(crate) fn answer(id: u64) -> WorkerNews {
    WorkerNews::Answer(ModelAnswer { id, micros: 10, work: vectors() })
}

pub(crate) fn answered(engine: u32, id: u64) -> AgentEffect {
    tell(engine, AgentTold::Answer(ModelAnswer { id, micros: 10, work: vectors() }))
}

pub(crate) fn waits(model: u32, units: u64) -> EngineAsk {
    let worth = f64::from(u32::try_from(units).unwrap_or(u32::MAX));
    EngineAsk::Waits(WorkWaits { model, units, worth, head: 1.0, waited_ms: 0 })
}

pub(crate) struct Rig {
    pub(crate) machine: Machine,
    pub(crate) now: Moment,
}

impl Rig {
    pub(crate) fn new(tariff: Tariff) -> Self {
        Self { machine: Machine::new(Box::new(tariff)), now: Moment::at(0) }
    }

    pub(crate) fn pass(&mut self, span: Duration) {
        self.now = self.now.after(span);
    }

    pub(crate) fn feed(&mut self, event: AgentEvent) -> Vec<AgentEffect> {
        take(&mut self.machine, self.now, event)
    }

    pub(crate) fn read(&mut self, devices: Vec<DeviceRead>) -> Vec<AgentEffect> {
        self.feed(sampled(devices, CardsRead::Done, self.now))
    }

    pub(crate) fn join(&mut self, engine: u32) -> Vec<AgentEffect> {
        self.feed(AgentEvent::Joined { engine })
    }

    pub(crate) fn ask(&mut self, engine: u32, ask: EngineAsk) -> Vec<AgentEffect> {
        self.feed(AgentEvent::Asked { engine, ask })
    }

    pub(crate) fn news(&mut self, worker: WorkerKey, news: WorkerNews) -> Vec<AgentEffect> {
        self.feed(AgentEvent::News { worker, news })
    }

    pub(crate) fn tick(&mut self) -> Vec<AgentEffect> {
        self.feed(AgentEvent::Tick)
    }

    pub(crate) fn uses(&mut self, engine: u32, number: u32, package: &PackageAt) -> Vec<AgentEffect> {
        self.ask(engine, EngineAsk::Uses { model: number, package: package.clone(), beside: None })
    }

    pub(crate) fn sought(&mut self, engine: u32, models: &[u32]) -> Vec<AgentEffect> {
        self.ask(engine, EngineAsk::Sought { models: models.to_vec() })
    }
}

pub(crate) fn sign_loading(rig: &mut Rig, worker: WorkerKey, model: u32, seconds: u32) {
    for _ in 0..seconds {
        rig.news(worker, loading_sign(model));
        rig.pass(Duration::from_secs(1));
    }
    rig.news(worker, loading_sign(model));
}

pub(crate) const fn sampled(devices: Vec<DeviceRead>, cards: CardsRead, at: Moment) -> AgentEvent {
    AgentEvent::Read(DevicesSampled { read: DevicesRead { devices, cards, processor: SampleTaken::Fresh }, at })
}

pub(crate) fn joined_with(devices: Vec<DeviceRead>, tariff: Tariff) -> Rig {
    let mut rig = Rig::new(tariff);
    rig.read(devices);
    rig.join(1);
    rig
}

pub(crate) fn embedding_in(devices: Vec<DeviceRead>, place: DevicePlace) -> Rig {
    let text = package(1, ModelKind::Embedding);
    let mut rig = joined_with(devices, tariff());
    rig.uses(1, 7, &text);
    rig.sought(1, &[7]);
    rig.news(worker(ModelKind::Embedding, place), loaded(1, &text));
    rig
}

pub(crate) fn quiet_sign(engine: u32) -> AgentEffect {
    tell(engine, AgentTold::Sign(AgentSign::default()))
}

pub(crate) fn signed<const MANY: usize>(after: [AgentEffect; MANY]) -> Vec<AgentEffect> {
    std::iter::once(quiet_sign(1)).chain(after).collect()
}
