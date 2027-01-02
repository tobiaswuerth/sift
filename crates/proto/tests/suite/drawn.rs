use sift_core::hash::ContentHash;
use sift_core::page::{DecoderTask, PageEnd};
use sift_proto::agent::{
    AgentHeld, AgentSign, AgentTold, CloseAnswer, DeviceFacts, HostingStands, HostingTold, MachineState, ModelLoading,
};
use sift_proto::asks::{EngineAsk, PackageAt, WorkWaits};
use sift_proto::calls::{AnswerWork, CallHead, CallWork, CropAsked, ModelAnswer, ModelCall, OutlinedRegion};
use sift_proto::lengths::RowLengths;
use sift_proto::page::Picture;
use sift_proto::reading::PageText;
use sift_proto::worker::{
    CallAt, LoadAt, ModelFacts, ModelForm, ModelKind, ModelLoad, PictureWindow, WorkerNews, WorkerOrder, WorkerSign,
};
use sift_testkit::seeded::Seeded;

pub(crate) const ORDERS: u64 = 7;
pub(crate) const NEWS: u64 = 13;
pub(crate) const ASKS: u64 = 12;
pub(crate) const TELLINGS: u64 = 10;
pub(crate) const CLOSINGS: u64 = 10;
pub(crate) const WORKS: u64 = 5;
pub(crate) const ANSWERS: u64 = 4;

pub(crate) const TASKS: [DecoderTask; 5] =
    [DecoderTask::Text, DecoderTask::Table, DecoderTask::Formula, DecoderTask::Chart, DecoderTask::Picture];
const KINDS: [ModelKind; 6] = [
    ModelKind::Embedding,
    ModelKind::Ranking,
    ModelKind::Layout,
    ModelKind::Lines,
    ModelKind::Reading,
    ModelKind::Describing,
];
const STANDS: [HostingStands; 6] = [
    HostingStands::Out,
    HostingStands::Loading,
    HostingStands::In,
    HostingStands::Leaving,
    HostingStands::Fetching,
    HostingStands::Awaited,
];
const ENDS: [PageEnd; 3] = [PageEnd::Whole, PageEnd::AtBound, PageEnd::InLoop];

fn small(seeded: &mut Seeded) -> u32 {
    u32::try_from(seeded.below(1 << 32)).unwrap_or(0)
}

fn few(seeded: &mut Seeded) -> u64 {
    seeded.below(4)
}

fn one_of<T: Copy>(seeded: &mut Seeded, choices: &[T]) -> Option<T> {
    let place = seeded.below(u64::try_from(choices.len()).unwrap_or(1));
    choices.get(usize::try_from(place).unwrap_or(0)).copied()
}

pub(crate) fn text(seeded: &mut Seeded) -> String {
    let count = few(seeded);
    let words = seeded.words(count);
    if seeded.below(2) == 0 { words } else { format!("{words} \u{fc}ber \u{4e2d}\u{6587} \u{1f600}") }
}

fn hashed(seeded: &mut Seeded) -> ContentHash {
    ContentHash::of(&seeded.bytes(8))
}

fn real(seeded: &mut Seeded) -> f32 {
    f32::from(u16::try_from(seeded.below(60_000)).unwrap_or(0)) / 7.0 - 4000.0
}

fn reals(seeded: &mut Seeded) -> Vec<f32> {
    (0..few(seeded)).map(|_| real(seeded)).collect()
}

fn share(seeded: &mut Seeded) -> f64 {
    f64::from(small(seeded)) / 8.0
}

fn card(seeded: &mut Seeded) -> Option<u32> {
    (seeded.below(2) == 1).then(|| small(seeded))
}

fn picture(seeded: &mut Seeded) -> Option<Picture> {
    let side = u32::try_from(seeded.below(3)).unwrap_or(0).saturating_add(1);
    let bytes = usize::try_from(side).unwrap_or(1).saturating_mul(6);
    Picture::new(side, 2, seeded.bytes(bytes)).ok()
}

fn rows(seeded: &mut Seeded) -> Vec<Vec<u32>> {
    (0..few(seeded)).map(|_| (0..few(seeded)).map(|_| small(seeded)).collect()).collect()
}

fn pictures(seeded: &mut Seeded) -> Vec<Picture> {
    (0..few(seeded)).filter_map(|_| picture(seeded)).collect()
}

fn crop(seeded: &mut Seeded) -> Option<CropAsked> {
    let task = one_of(seeded, &TASKS).unwrap_or(DecoderTask::Text);
    picture(seeded).map(|picture| CropAsked { task, picture })
}

pub(crate) fn work(seeded: &mut Seeded, kind: u64) -> CallWork {
    match kind {
        0 => CallWork::Encode { rows: rows(seeded) },
        1 => CallWork::Rank { pairs: rows(seeded) },
        2 => CallWork::Outline { pages: pictures(seeded), lines: card(seeded) },
        3 => CallWork::Read { crops: (0..few(seeded)).filter_map(|_| crop(seeded)).collect() },
        _ => CallWork::Describe { crops: pictures(seeded) },
    }
}

pub(crate) fn call(seeded: &mut Seeded) -> ModelCall {
    let head = CallHead { id: seeded.draw(), model: small(seeded), search: seeded.below(2) == 1 };
    let kind = seeded.below(WORKS);
    ModelCall { head, work: work(seeded, kind) }
}

pub(crate) fn region(seeded: &mut Seeded) -> OutlinedRegion {
    let mut corners = [0.0; 8];
    for corner in &mut corners {
        *corner = real(seeded);
    }
    let owed = (seeded.below(2) == 1).then(|| one_of(seeded, &TASKS).unwrap_or(DecoderTask::Text));
    OutlinedRegion { label: seeded.word().to_owned(), corners, text: text(seeded), owed }
}

fn written(seeded: &mut Seeded) -> PageText {
    let end = one_of(seeded, &ENDS).unwrap_or(PageEnd::Whole);
    PageText { text: text(seeded), end }
}

pub(crate) fn answered(seeded: &mut Seeded, kind: u64) -> AnswerWork {
    match kind {
        0 => AnswerWork::Vectors { width: small(seeded), values: reals(seeded) },
        1 => AnswerWork::Scores { values: reals(seeded) },
        2 => AnswerWork::Outlined {
            pages: (0..few(seeded)).map(|_| (0..few(seeded)).map(|_| region(seeded)).collect()).collect(),
        },
        _ => AnswerWork::Written { texts: (0..few(seeded)).map(|_| written(seeded)).collect() },
    }
}

pub(crate) fn answer(seeded: &mut Seeded) -> ModelAnswer {
    let (id, micros, kind) = (seeded.draw(), seeded.draw(), seeded.below(ANSWERS));
    ModelAnswer { id, micros, work: answered(seeded, kind) }
}

fn form(seeded: &mut Seeded) -> ModelForm {
    match seeded.below(3) {
        0 => ModelForm::Engine { folder: text(seeded) },
        1 => ModelForm::Prepared { folder: text(seeded), device: text(seeded) },
        _ => ModelForm::Graph { threads: small(seeded) },
    }
}

fn load(seeded: &mut Seeded) -> ModelLoad {
    let (model, size) = (small(seeded), small(seeded));
    let kind = one_of(seeded, &KINDS).unwrap_or(ModelKind::Embedding);
    ModelLoad { model, kind, package: text(seeded), form: form(seeded), size }
}

pub(crate) fn order(seeded: &mut Seeded, kind: u64) -> WorkerOrder {
    match kind {
        0 => WorkerOrder::Hello { version: small(seeded) },
        1 => WorkerOrder::Load(load(seeded)),
        2 => WorkerOrder::Unload { model: small(seeded) },
        3 => WorkerOrder::Call(call(seeded)),
        4 => WorkerOrder::Turn { model: small(seeded) },
        _ => WorkerOrder::Bye,
    }
}

fn lengths(seeded: &mut Seeded) -> RowLengths {
    RowLengths { most: small(seeded), step: 1 << (small(seeded) % 32), parts: 1 << (small(seeded) % 32) }
}

fn facts(seeded: &mut Seeded) -> ModelFacts {
    ModelFacts {
        package: hashed(seeded),
        width: small(seeded),
        lengths: lengths(seeded),
        most_rows: small(seeded),
        sizes: (0..few(seeded)).map(|_| seeded.draw()).collect(),
        window: PictureWindow { calls: small(seeded), bytes: seeded.draw() },
        apart: seeded.below(2) == 0,
    }
}

fn load_at(seeded: &mut Seeded) -> LoadAt {
    let (model, step, steps) = (small(seeded), small(seeded), small(seeded));
    LoadAt { model, step, steps, prepares: seeded.below(2) == 0 }
}

fn calls_at(seeded: &mut Seeded) -> Vec<CallAt> {
    (0..few(seeded)).map(|_| CallAt { id: seeded.draw(), done: small(seeded) }).collect()
}

fn sign(seeded: &mut Seeded) -> WorkerSign {
    let loading = (0..few(seeded)).map(|_| load_at(seeded)).collect();
    WorkerSign { loading, running: calls_at(seeded) }
}

pub(crate) fn news(seeded: &mut Seeded, kind: u64) -> WorkerNews {
    match kind {
        0 => WorkerNews::Greeted { version: small(seeded) },
        1 => WorkerNews::Loaded { model: small(seeded), facts: facts(seeded), micros: seeded.draw() },
        2 => WorkerNews::Unloaded { model: small(seeded) },
        3 => WorkerNews::Answer(answer(seeded)),
        4 => WorkerNews::Sign(sign(seeded)),
        5 => WorkerNews::Failed { call: seeded.draw(), model: small(seeded), reason: text(seeded) },
        6 => WorkerNews::Refused { call: seeded.draw(), reason: text(seeded) },
        7 => WorkerNews::Waits { model: small(seeded) },
        8 => WorkerNews::Unrecorded { package: text(seeded), reason: text(seeded) },
        9 => WorkerNews::Noted { model: small(seeded), note: text(seeded) },
        10 => WorkerNews::Aside { model: small(seeded) },
        11 => WorkerNews::Back,
        _ => WorkerNews::Turned { model: small(seeded), micros: seeded.draw(), waits: seeded.below(2) == 1 },
    }
}

fn package(seeded: &mut Seeded) -> PackageAt {
    let kind = one_of(seeded, &KINDS).unwrap_or(ModelKind::Embedding);
    PackageAt { hash: hashed(seeded), kind, folder: text(seeded) }
}

fn waits(seeded: &mut Seeded) -> WorkWaits {
    WorkWaits {
        model: small(seeded),
        units: seeded.draw(),
        worth: share(seeded),
        head: share(seeded),
        waited_ms: seeded.draw(),
    }
}

pub(crate) fn ask(seeded: &mut Seeded, kind: u64) -> EngineAsk {
    match kind {
        0 => EngineAsk::Join { version: small(seeded), token: text(seeded), engine: text(seeded) },
        1 => {
            let beside = (seeded.below(2) == 1).then(|| package(seeded));
            EngineAsk::Uses { model: small(seeded), package: package(seeded), beside }
        }
        2 => EngineAsk::Waits(waits(seeded)),
        3 => EngineAsk::Works { busy: seeded.below(2) == 1 },
        4 => EngineAsk::Sought { models: (0..few(seeded)).map(|_| small(seeded)).collect() },
        5 => EngineAsk::Call(call(seeded)),
        6 => EngineAsk::Withdraw { id: seeded.draw() },
        7 => EngineAsk::Status,
        8 => EngineAsk::Bye,
        9 => EngineAsk::End,
        10 => EngineAsk::Close { token: text(seeded) },
        _ => EngineAsk::Renew { model: small(seeded) },
    }
}

fn devices(seeded: &mut Seeded) -> Vec<DeviceFacts> {
    (0..few(seeded))
        .map(|_| DeviceFacts {
            card: card(seeded),
            name: text(seeded),
            total: seeded.draw(),
            free: (seeded.below(2) == 1).then(|| seeded.draw()),
        })
        .collect()
}

fn hosting(seeded: &mut Seeded) -> HostingTold {
    HostingTold {
        package: hashed(seeded),
        card: card(seeded),
        stands: one_of(seeded, &STANDS).unwrap_or(HostingStands::Out),
        size: small(seeded),
        bytes: seeded.draw(),
        why: text(seeded),
    }
}

fn agent_sign(seeded: &mut Seeded) -> AgentSign {
    let loading = (0..few(seeded))
        .map(|_| ModelLoading {
            model: small(seeded),
            step: small(seeded),
            steps: small(seeded),
            spent_ms: seeded.draw(),
            usual_ms: seeded.draw(),
        })
        .collect();
    AgentSign { calls: calls_at(seeded), loading }
}

fn machine_state(seeded: &mut Seeded) -> MachineState {
    MachineState { devices: devices(seeded), hostings: (0..few(seeded)).map(|_| hosting(seeded)).collect() }
}

pub(crate) fn telling(seeded: &mut Seeded, kind: u64) -> AgentTold {
    match kind {
        0 => AgentTold::Joined { version: small(seeded), devices: devices(seeded) },
        1 => AgentTold::Facts { model: small(seeded), facts: facts(seeded), size: seeded.draw(), ahead: small(seeded) },
        2 => AgentTold::Answer(answer(seeded)),
        3 => AgentTold::Refused { call: seeded.draw(), reason: text(seeded) },
        4 => AgentTold::Failed { call: seeded.draw(), model: small(seeded), reason: text(seeded) },
        5 => AgentTold::Sign(agent_sign(seeded)),
        6 => AgentTold::Crowded { call: seeded.draw() },
        7 => AgentTold::Unable { call: seeded.draw(), model: small(seeded), reason: text(seeded) },
        8 => AgentTold::NotNow { call: seeded.draw(), reason: text(seeded) },
        _ => AgentTold::State(machine_state(seeded)),
    }
}

pub(crate) fn close_answer(seeded: &mut Seeded, kind: u64) -> CloseAnswer {
    if kind < TELLINGS {
        return CloseAnswer::Told(telling(seeded, kind));
    }
    CloseAnswer::Held(AgentHeld { state: machine_state(seeded), engines: seeded.draw(), calls: seeded.draw() })
}
