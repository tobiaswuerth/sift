use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_agent::grouping::{floats_in, floats_of, group_of};
use sift_agent::known::WorkerKey;
use sift_agent::machine::{AgentEffect, AgentEvent};
use sift_core::held::locked;
use sift_model::priced::{FormPriced, ModelPriced};
use sift_plan::hosting::DevicePlace;
use sift_proto::agent::{AgentTold, HostingStands};
use sift_proto::asks::{EngineAsk, PackageAt};
use sift_proto::worker::{ModelForm, ModelKind, ModelLoad, WorkerNews, WorkerOrder};
use sift_start::FloatsTaken;
use sift_testkit::seeded::Seeded;

use crate::rig::{
    CARD, CPU, LOAD, MODEL_BYTES, Rig, Tariff, card_and_processor, joined_with, loaded, loading_sign, package,
};

const SCRIPTS: u64 = 24;
const STEPS: u32 = 120;
const ENGINE_SIZE: u32 = 8;
const PREPARED_SIZE: u32 = 1;
const EVERY_KIND: [ModelKind; 6] = [
    ModelKind::Embedding,
    ModelKind::Ranking,
    ModelKind::Layout,
    ModelKind::Lines,
    ModelKind::Reading,
    ModelKind::Describing,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Lying {
    Engine,
    Prepared,
    Both,
}

pub(crate) type Shelf = Arc<Mutex<BTreeMap<String, Lying>>>;

fn engine() -> ModelForm {
    ModelForm::Engine { folder: "engine".to_owned() }
}

pub(crate) fn prepared() -> ModelForm {
    ModelForm::Prepared { folder: "prepared".to_owned(), device: "card 0".to_owned() }
}

pub(crate) fn tariff(shelf: &Shelf) -> Tariff {
    let shelf = Arc::clone(shelf);
    Tariff(Box::new(move |package, device| {
        let lying = locked(&shelf).get(&package.folder).copied().unwrap_or(Lying::Prepared);
        let form = |form, size| FormPriced { form, size, bytes: MODEL_BYTES, each: 1e-6, load: LOAD };
        let forms = match (device.place, lying) {
            (DevicePlace::Processor, _) => Vec::new(),
            (DevicePlace::Card(_), Lying::Engine) => vec![form(engine(), ENGINE_SIZE)],
            (DevicePlace::Card(_), Lying::Prepared) => vec![form(prepared(), PREPARED_SIZE)],
            (DevicePlace::Card(_), Lying::Both) => {
                vec![form(engine(), ENGINE_SIZE), form(prepared(), PREPARED_SIZE)]
            }
        };
        Ok(ModelPriced { forms, withheld: None })
    }))
}

pub(crate) fn lay(shelf: &Shelf, package: &PackageAt, lying: Lying) {
    locked(shelf).insert(package.folder.clone(), lying);
}

fn loads(effects: &[AgentEffect]) -> Vec<(WorkerKey, ModelLoad)> {
    let load = |effect: &AgentEffect| match effect {
        AgentEffect::Order { worker, order: WorkerOrder::Load(load) } => Some((*worker, load.clone())),
        AgentEffect::Order { .. }
        | AgentEffect::Open { .. }
        | AgentEffect::Start { .. }
        | AgentEffect::End { .. }
        | AgentEffect::Tell { .. }
        | AgentEffect::Part { .. }
        | AgentEffect::Close => None,
    };
    effects.iter().filter_map(load).collect()
}

fn on_card(kind: ModelKind, form: &ModelForm) -> WorkerKey {
    WorkerKey { group: group_of(kind, form), device: crate::rig::device(CARD, 0, 0).id() }
}

struct Paired {
    rig: Rig,
    shelf: Shelf,
    layout: PackageAt,
    lines: PackageAt,
}

impl Paired {
    fn new(of_layout: Lying, of_lines: Lying) -> Self {
        let (shelf, layout, lines) = (Shelf::default(), package(1, ModelKind::Layout), package(2, ModelKind::Lines));
        lay(&shelf, &layout, of_layout);
        lay(&shelf, &lines, of_lines);
        Self { rig: joined_with(card_and_processor(), tariff(&shelf)), shelf, layout, lines }
    }

    fn named(&mut self) -> Vec<AgentEffect> {
        let (package, beside) = (self.layout.clone(), Some(self.lines.clone()));
        let mut effects = self.rig.ask(1, EngineAsk::Uses { model: 7, package, beside });
        effects.extend(self.rig.sought(1, &[7]));
        effects
    }
}

pub(crate) fn formed(effects: &[AgentEffect]) -> Vec<(WorkerKey, ModelForm)> {
    loads(effects).into_iter().map(|(worker, load)| (worker, load.form)).collect()
}

#[test]
fn a_worker_s_group_tells_the_floats_that_every_model_of_it_needs() {
    for kind in EVERY_KIND {
        for form in [engine(), prepared(), ModelForm::Graph { threads: 1 }] {
            assert_eq!(floats_in(group_of(kind, &form)), floats_of(kind, &form), "{kind:?} {form:?}");
        }
        let paged = !matches!(kind, ModelKind::Embedding | ModelKind::Ranking);
        let whole = if paged { FloatsTaken::Whole } else { FloatsTaken::Inherited };
        assert_eq!(floats_of(kind, &prepared()), whole, "{kind:?}");
        assert_eq!(floats_of(kind, &engine()), FloatsTaken::Inherited, "{kind:?}");
    }
}

#[test]
fn models_share_a_worker_only_where_they_did_before_and_never_over_their_floats() {
    let together = [&[ModelKind::Embedding, ModelKind::Ranking][..], &[ModelKind::Layout, ModelKind::Lines]];
    let keys = |form: ModelForm| EVERY_KIND.map(|kind| (kind, floats_of(kind, &form), group_of(kind, &form)));
    let all = [keys(engine()), keys(prepared())].concat();
    for (kind, floats, group) in &all {
        for (other, others, beside) in &all {
            let kin = kind == other || together.iter().any(|pair| pair.contains(kind) && pair.contains(other));
            assert_eq!(group == beside, kin && floats == others, "{kind:?} {floats:?} and {other:?} {others:?}");
        }
    }
}

#[test]
fn a_model_that_loads_beside_one_of_other_floats_is_no_turn_behind_it() {
    let shelf = Shelf::default();
    let (one, other) = (package(1, ModelKind::Reading), package(2, ModelKind::Reading));
    lay(&shelf, &other, Lying::Engine);
    let mut rig = joined_with(card_and_processor(), tariff(&shelf));
    rig.uses(1, 7, &one);
    rig.uses(1, 9, &other);
    rig.sought(1, &[7, 9]);
    rig.pass(Duration::from_secs(5));
    for (form, model) in [(prepared(), 1), (engine(), 2)] {
        rig.news(on_card(ModelKind::Reading, &form), loading_sign(model));
    }
    rig.pass(Duration::from_secs(5));
    let signed = rig.tick();
    let spent = signed.iter().find_map(|effect| {
        let AgentEffect::Tell { told: AgentTold::Sign(sign), .. } = effect else { return None };
        Some(sign.loading.iter().map(|load| (load.model, load.spent_ms)).collect::<Vec<_>>())
    });
    assert_eq!(spent, Some(vec![(9, 10_000), (7, 10_000)]));
}

#[test]
fn the_largest_form_of_a_lines_model_that_runs_with_its_layout_model_is_loaded() {
    let tariff = Tariff(Box::new(|package, _device| {
        let form = |form, size| FormPriced { form, size, bytes: MODEL_BYTES, each: 1e-6, load: LOAD };
        let engines = [form(engine(), 8), form(engine(), 16)];
        let lines = package.kind == ModelKind::Lines;
        let forms = engines.into_iter().take(if lines { 2 } else { 1 }).chain([form(prepared(), 32)]).collect();
        Ok(ModelPriced { forms, withheld: None })
    }));
    let mut rig = joined_with(vec![crate::rig::device(CARD, 10 << 30, 10 << 30)], tariff);
    let (layout, lines) = (package(1, ModelKind::Layout), package(2, ModelKind::Lines));
    let mut effects = rig.ask(1, EngineAsk::Uses { model: 7, package: layout, beside: Some(lines) });
    effects.extend(rig.sought(1, &[7]));
    let sizes: Vec<_> = loads(&effects).into_iter().map(|(_, load)| (load.kind, load.form, load.size)).collect();
    assert_eq!(sizes, [(ModelKind::Lines, engine(), 16), (ModelKind::Layout, engine(), 8)]);
}

#[test]
fn a_layout_model_and_its_lines_model_run_on_engines_together_or_are_both_prepared() {
    let cases = [
        (Lying::Both, Lying::Both, Some(engine())),
        (Lying::Engine, Lying::Both, Some(engine())),
        (Lying::Prepared, Lying::Both, Some(prepared())),
        (Lying::Both, Lying::Prepared, Some(prepared())),
        (Lying::Prepared, Lying::Prepared, Some(prepared())),
        (Lying::Prepared, Lying::Engine, None),
        (Lying::Engine, Lying::Prepared, None),
    ];
    for (of_layout, of_lines, wanted) in cases {
        let ordered = formed(&Paired::new(of_layout, of_lines).named());
        let both = |form: ModelForm| vec![(on_card(ModelKind::Layout, &form), form); 2];
        assert_eq!(ordered, wanted.map_or_else(Vec::new, both), "{of_layout:?} beside {of_lines:?}");
    }
}

#[test]
fn a_layout_model_that_shares_no_form_with_its_lines_model_is_told_so_and_not_as_awaited() {
    let mut paired = Paired::new(Lying::Prepared, Lying::Engine);
    assert_eq!(formed(&paired.named()), []);
    let told = paired.rig.ask(1, EngineAsk::Status);
    let state = told.iter().find_map(|effect| {
        if let AgentEffect::Tell { told: AgentTold::State(state), .. } = effect { Some(state) } else { None }
    });
    let layout = state.and_then(|state| state.hostings.iter().find(|one| one.package == paired.layout.hash));
    let said = layout.map(|one| (one.stands, one.why.as_str()));
    let why = "card 0 has no forms of it and of its lines model that run together; there is no form of it for the \
               processor";
    assert_eq!(said, Some((HostingStands::Out, why)));
}

#[test]
fn an_engine_pair_that_is_refused_alone_is_prepared_by_the_provider_in_a_worker_of_its_own() {
    let mut paired = Paired::new(Lying::Both, Lying::Both);
    assert_eq!(formed(&paired.named()).len(), 2);
    let on_engines = on_card(ModelKind::Layout, &engine());
    let refused = WorkerNews::Failed { call: 0, model: 2, reason: "the library is not there".to_owned() };
    let effects = paired.rig.news(on_engines, refused);
    assert!(effects.contains(&AgentEffect::End { worker: on_engines }), "{effects:?}");
    assert_eq!(formed(&effects), vec![(on_card(ModelKind::Layout, &prepared()), prepared()); 2]);
}

#[test]
fn an_engine_that_is_refused_takes_no_prepared_form_of_its_size_with_it() {
    let tariff = Tariff(Box::new(|_package, _device| {
        let form = |form| FormPriced { form, size: 8, bytes: MODEL_BYTES, each: 1e-6, load: LOAD };
        Ok(ModelPriced { forms: vec![form(engine()), form(prepared())], withheld: None })
    }));
    let mut rig = joined_with(vec![crate::rig::device(CARD, 10 << 30, 10 << 30)], tariff);
    rig.uses(1, 7, &package(1, ModelKind::Reading));
    let on_engine = on_card(ModelKind::Reading, &engine());
    assert_eq!(formed(&rig.sought(1, &[7])), [(on_engine, engine())]);
    let refused = WorkerNews::Failed { call: 0, model: 1, reason: "the library is not there".to_owned() };
    let effects = rig.news(on_engine, refused);
    assert_eq!(formed(&effects), [(on_card(ModelKind::Reading, &prepared()), prepared())]);
}

fn read_by_two(first: Lying, second: Lying) -> [Vec<AgentEffect>; 2] {
    let shelf = Shelf::default();
    let (one, other) = (package(1, ModelKind::Reading), package(2, ModelKind::Reading));
    lay(&shelf, &one, first);
    lay(&shelf, &other, second);
    let mut rig = joined_with(card_and_processor(), tariff(&shelf));
    rig.uses(1, 7, &one);
    let begun = rig.sought(1, &[7]);
    let at = loads(&begun).first().map(|(worker, _)| *worker);
    at.map(|worker| rig.news(worker, loaded(1, &one)));
    rig.join(2);
    rig.uses(2, 9, &other);
    [begun, rig.sought(2, &[9])]
}

#[test]
fn an_engine_that_comes_after_a_prepared_model_gets_a_worker_of_its_own_and_so_does_the_reverse() {
    for (first, second, forms) in [
        (Lying::Prepared, Lying::Engine, [prepared(), engine()]),
        (Lying::Engine, Lying::Prepared, [engine(), prepared()]),
    ] {
        let told = read_by_two(first, second);
        for (effects, form) in told.iter().zip(forms) {
            let worker = on_card(ModelKind::Reading, &form);
            assert!(effects.contains(&AgentEffect::Start { worker }), "{form:?}: {effects:?}");
            assert_eq!(formed(effects), [(worker, form)]);
        }
        assert!(!told.iter().flatten().any(|effect| matches!(effect, AgentEffect::End { .. })), "{told:?}");
    }
}

#[test]
fn a_model_whose_engine_is_built_while_it_lies_prepared_is_loaded_next_in_a_worker_for_engines() {
    let mut paired = Paired::new(Lying::Prepared, Lying::Prepared);
    let before = on_card(ModelKind::Layout, &prepared());
    for (worker, load) in loads(&paired.named()) {
        let of = if load.kind == ModelKind::Lines { paired.lines.clone() } else { paired.layout.clone() };
        paired.rig.news(worker, loaded(load.model, &of));
    }
    lay(&paired.shelf, &paired.layout, Lying::Both);
    lay(&paired.shelf, &paired.lines, Lying::Both);
    assert_eq!(formed(&paired.named()), [], "a model that serves is not loaded beside itself");
    paired.rig.feed(AgentEvent::Ended { worker: before, why: "gone".to_owned() });
    paired.rig.sought(1, &[]);
    let effects = paired.rig.sought(1, &[7]);
    let on_engines = on_card(ModelKind::Layout, &engine());
    assert_eq!(formed(&effects), vec![(on_engines, engine()); 2]);
}

struct Drawn {
    rig: Rig,
    shelf: Shelf,
    seeded: Seeded,
    packages: Vec<PackageAt>,
    lodged: BTreeMap<u32, WorkerKey>,
    orders: u32,
}

impl Drawn {
    fn new(seed: u64) -> Self {
        let kinds = [
            ModelKind::Layout,
            ModelKind::Lines,
            ModelKind::Layout,
            ModelKind::Lines,
            ModelKind::Reading,
            ModelKind::Reading,
            ModelKind::Embedding,
        ];
        let shelf = Shelf::default();
        let packages = (1_u8..).zip(kinds).map(|(number, kind)| package(number, kind)).collect();
        let rig = joined_with(card_and_processor(), tariff(&shelf));
        Self { rig, shelf, seeded: Seeded::new(seed), packages, lodged: BTreeMap::new(), orders: 0 }
    }

    fn picked(&mut self, count: usize) -> usize {
        usize::try_from(self.seeded.below(u64::try_from(count).unwrap_or(1))).unwrap_or(0)
    }

    fn take(&mut self, effects: &[AgentEffect]) {
        for (worker, load) in loads(effects) {
            assert_eq!(floats_in(worker.group), floats_of(load.kind, &load.form), "{worker:?} was given {load:?}");
            self.lodged.insert(load.model, worker);
            self.orders = self.orders.saturating_add(1);
        }
        let workers: Vec<WorkerKey> = effects.iter().filter_map(ended).collect();
        self.lodged.retain(|_, at| !workers.contains(at));
    }

    fn named(&mut self) -> Vec<AgentEffect> {
        let at = self.picked(self.packages.len());
        let Some(package) = self.packages.get(at).cloned() else { return Vec::new() };
        let lying = [Lying::Engine, Lying::Prepared, Lying::Both];
        let drawn = self.picked(lying.len());
        lay(&self.shelf, &package, lying.get(drawn).copied().unwrap_or(Lying::Both));
        let beside = (package.kind == ModelKind::Layout).then(|| self.packages.get(at.saturating_add(1)).cloned());
        let model = u32::try_from(at).unwrap_or(0);
        let mut effects = self.rig.ask(1, EngineAsk::Uses { model, package, beside: beside.flatten() });
        effects.extend(self.rig.sought(1, &[model]));
        effects
    }

    fn told(&mut self) -> Vec<AgentEffect> {
        let at = self.picked(self.lodged.len().max(1));
        let Some((model, worker)) = self.lodged.iter().nth(at).map(|(model, worker)| (*model, *worker)) else {
            return Vec::new();
        };
        let news = match self.seeded.below(4) {
            0 | 1 => loaded(model, &package(1, ModelKind::Reading)),
            2 => WorkerNews::Failed { call: 0, model, reason: "refused".to_owned() },
            _ => WorkerNews::Unloaded { model },
        };
        self.rig.news(worker, news)
    }

    fn step(&mut self) {
        let effects = match self.seeded.below(4) {
            0 => self.named(),
            1 | 2 => self.told(),
            _ => {
                self.rig.pass(Duration::from_secs(7));
                self.rig.tick()
            }
        };
        self.take(&effects);
    }
}

const fn ended(effect: &AgentEffect) -> Option<WorkerKey> {
    if let AgentEffect::End { worker } = effect { Some(*worker) } else { None }
}

#[test]
fn whatever_comes_and_goes_no_load_is_ordered_from_a_worker_of_other_floats() {
    for seed in 0..SCRIPTS {
        let mut drawn = Drawn::new(seed);
        for _ in 0..STEPS {
            drawn.step();
        }
        assert!(drawn.orders > 10, "the script {seed} ordered {} loads", drawn.orders);
    }
}

#[test]
fn a_model_on_the_processor_lies_in_a_worker_of_inherited_floats() {
    for kind in EVERY_KIND {
        assert_eq!(floats_in(crate::rig::worker(kind, CPU).group), FloatsTaken::Inherited, "{kind:?}");
    }
}
