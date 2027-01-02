use sift_model::priced::FormPriced;
use sift_plan::hosting::{DeviceId, Hosting, ModelId};
use sift_plan::prices::{Price, Prices};
use sift_proto::worker::{ModelKind, ModelLoad};
use sift_start::FloatsTaken;

use crate::grouping::{floats_of, group_with};
use crate::known::{ModelKnown, Registry, WorkerKey};

const TRIED_IN_TURN: [FloatsTaken; 2] = [FloatsTaken::Inherited, FloatsTaken::Whole];

#[derive(Clone, Copy)]
struct LinesKnown<'a> {
    model: ModelId,
    known: &'a ModelKnown,
}

struct PairKnown<'a> {
    own: &'a ModelKnown,
    beside: Option<LinesKnown<'a>>,
    device: DeviceId,
}

struct LinesForm<'a> {
    of: LinesKnown<'a>,
    form: &'a FormPriced,
}

fn forms_in(known: &ModelKnown, device: DeviceId, floats: FloatsTaken) -> impl Iterator<Item = &FormPriced> {
    let kind = known.package.kind;
    let forms = known.list(device).into_iter().flat_map(|list| &list.forms);
    forms.filter(move |form| floats_of(kind, &form.form) == floats)
}

impl<'a> PairKnown<'a> {
    fn of(registry: &'a Registry, hosting: Hosting) -> Option<Self> {
        let own = registry.model(hosting.model)?;
        let beside = match own.beside {
            Some(model) => Some(LinesKnown { model, known: registry.model(model)? }),
            None => None,
        };
        Some(Self { own, beside, device: hosting.device })
    }

    fn shared(&self) -> Option<FloatsTaken> {
        let runs = |known: &ModelKnown, floats| forms_in(known, self.device, floats).next().is_some();
        let both = |floats: &FloatsTaken| {
            runs(self.own, *floats) && self.beside.is_none_or(|lines| runs(lines.known, *floats))
        };
        TRIED_IN_TURN.into_iter().find(both)
    }

    fn lines_form(&self, floats: FloatsTaken) -> Option<LinesForm<'a>> {
        let of = self.beside?;
        let form = forms_in(of.known, self.device, floats).max_by_key(|form| form.size)?;
        Some(LinesForm { of, form })
    }
}

pub(crate) fn apart(registry: &Registry, hosting: Hosting) -> bool {
    PairKnown::of(registry, hosting).is_some_and(|pair| pair.shared().is_none())
}

pub(crate) fn prices(registry: &Registry, hosting: Hosting) -> Option<Prices> {
    let pair = PairKnown::of(registry, hosting)?;
    let floats = pair.shared()?;
    let companion = pair.lines_form(floats).map(|lines| lines.form);
    let (more, slower) = companion.map_or((0, 0.0), |form| (form.bytes, form.each));
    let (later, beside) = companion.map_or_default(|form| (form.load, form.preparing));
    let price = |form: &FormPriced| Price {
        size: form.size,
        bytes: form.bytes.saturating_add(more),
        each: form.each + slower,
        built: form.preparing.saturating_add(beside).is_zero(),
    };
    let forms = || forms_in(pair.own, hosting.device, floats);
    let kind = pair.own.package.kind;
    Some(Prices {
        group: group_with(kind, floats),
        searched: matches!(kind, ModelKind::Embedding | ModelKind::Ranking),
        sizes: forms().map(price).collect(),
        load: forms().map(|form| form.load).max().unwrap_or_default().saturating_add(later),
        build: forms().map(|form| form.preparing).max().unwrap_or_default().saturating_add(beside),
    })
}

pub(crate) struct LoadOrdered {
    pub(crate) worker: WorkerKey,
    pub(crate) own: ModelLoad,
    pub(crate) beside: Option<ModelLoad>,
    pub(crate) each: f64,
}

fn load_of(model: ModelId, known: &ModelKnown, form: &FormPriced) -> ModelLoad {
    ModelLoad {
        model: model.0,
        kind: known.package.kind,
        package: known.package.folder.clone(),
        form: form.form.clone(),
        size: form.size,
    }
}

pub(crate) fn ordered(registry: &Registry, at: Hosting, size: u32) -> Option<LoadOrdered> {
    let pair = PairKnown::of(registry, at)?;
    let floats = pair.shared()?;
    let form = forms_in(pair.own, at.device, floats).find(|form| form.size == size)?;
    let beside = pair.lines_form(floats).map(|lines| load_of(lines.of.model, lines.of.known, lines.form));
    Some(LoadOrdered {
        worker: WorkerKey { group: group_with(pair.own.package.kind, floats), device: at.device },
        own: load_of(at.model, pair.own, form),
        beside,
        each: form.each,
    })
}
