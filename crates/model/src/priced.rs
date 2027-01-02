use std::path::{Path, PathBuf};
use std::time::Duration;

use sift_core::time::Deadline;
use sift_proto::worker::{ModelForm, ModelKind};
use sift_store::failure::Failure;
use sift_store::files::Files;

use crate::engines::{ENGINE_PLAN, prepared_engines, recorded};
use crate::formula::Purpose;
use crate::libraries::ModelRoute;
use crate::rung::{ENGINE_RECORD, Rung};
use crate::unfit::Unfit;

pub const MOST_FORMS: usize = 16;
pub const PROCESSOR_GRAPHS: &str = "graphs.cpu";
pub const CARD_GRAPHS: &str = "graphs.gpu";
const NO_GRAPH: &str = "holds no graph on this machine, which keeps only what the engine reads of the model";
const FIRST_READ_RATE: u64 = 256 << 20;
const MILLISECONDS_A_SECOND: u64 = 1_000;
const PROCESSOR_SEATS: u32 = 8;
const PROCESSOR_ROWS: u32 = 8;
const GRAPH_ENDING: &str = ".onnx";
const PREPARED_LAYOUT: PreparedSize = PreparedSize { rows: 1, bytes: 800 << 20 };
const PREPARED_LINES: PreparedSize = PreparedSize { rows: 16, bytes: 1_200 << 20 };
const PREPARED_READING: PreparedSize = PreparedSize { rows: 8, bytes: 3_400 << 20 };
const PREPARED_DESCRIBING: PreparedSize = PreparedSize { rows: 2, bytes: 8_000 << 20 };

#[derive(Clone, Debug, PartialEq)]
pub struct FormPriced {
    pub form: ModelForm,
    pub size: u32,
    pub bytes: u64,
    pub each: f64,
    pub load: Duration,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ModelPriced {
    pub forms: Vec<FormPriced>,
    pub withheld: Option<&'static str>,
}

#[derive(Clone, Copy, Debug)]
pub struct DevicePriced<'a> {
    pub card: Option<&'a str>,
    pub driver: &'a str,
    pub routes: &'a [ModelRoute],
    pub threads: u32,
}

#[derive(Clone, Copy)]
struct PreparedSize {
    rows: u32,
    bytes: u64,
}

struct FirstGuess {
    engine: f64,
    prepared: f64,
    processor: f64,
    load: Duration,
}

const fn guessed(kind: ModelKind) -> FirstGuess {
    match kind {
        ModelKind::Embedding | ModelKind::Ranking => FirstGuess {
            engine: 1.0 / 377_695.0,
            prepared: 1.0 / 284_454.0,
            processor: 1.0 / 1_119.0,
            load: Duration::from_secs(4),
        },
        ModelKind::Layout => {
            FirstGuess { engine: 1.0 / 535.0, prepared: 1.0 / 48.0, processor: 1.0, load: Duration::from_secs(6) }
        }
        ModelKind::Lines => {
            FirstGuess { engine: 1.0 / 127.0, prepared: 1.0 / 95.0, processor: 2.0, load: Duration::from_secs(6) }
        }
        ModelKind::Reading => {
            FirstGuess { engine: 0.02, prepared: 0.02, processor: 20.0, load: Duration::from_secs(10) }
        }
        ModelKind::Describing => {
            FirstGuess { engine: 1.0, prepared: 1.0, processor: 90.0, load: Duration::from_secs(15) }
        }
    }
}

const fn purpose(kind: ModelKind) -> Option<Purpose> {
    match kind {
        ModelKind::Embedding => Some(Purpose::Embedding),
        ModelKind::Ranking => Some(Purpose::Ranking),
        ModelKind::Layout | ModelKind::Lines | ModelKind::Reading | ModelKind::Describing => None,
    }
}

fn with_parts(files: &dyn Files, folder: &Path) -> Result<Vec<PathBuf>, Failure> {
    let listed = files.list(folder)?;
    let parts = listed.into_iter().filter(|name| !name.contains('.')).map(|part| folder.join(part));
    Ok(std::iter::once(folder.to_owned()).chain(parts).collect())
}

fn planned(files: &dyn Files, rung: &Path) -> Result<u64, Failure> {
    let mut planned = 0_u64;
    for folder in with_parts(files, rung)? {
        match files.length(&folder.join(ENGINE_PLAN)) {
            Err(Failure::Missing(_)) => {}
            length => planned = planned.saturating_add(length?),
        }
    }
    Ok(planned)
}

fn lengths(files: &dyn Files, folder: &Path, counted: impl Fn(&String) -> bool) -> Result<u64, Failure> {
    let mut held = 0_u64;
    for name in files.list(folder)?.into_iter().filter(counted) {
        match files.length(&folder.join(&name)) {
            Err(Failure::Missing(_)) => {}
            length => held = held.saturating_add(length?),
        }
    }
    Ok(held)
}

fn weights(files: &dyn Files, graphs: &Path) -> Result<u64, Failure> {
    let named = |folder: &PathBuf| lengths(files, folder, |name| name.contains('.'));
    with_parts(files, graphs)?.iter().try_fold(0_u64, |held, folder| Ok(held.saturating_add(named(folder)?)))
}

fn bare_graphs(files: &dyn Files, package: &Path) -> Result<u64, Failure> {
    lengths(files, package, |name| name.ends_with(GRAPH_ENDING))
}

struct Pricing<'a> {
    files: &'a dyn Files,
    kind: ModelKind,
    deadline: Deadline,
}

const fn load_guessed(kind: ModelKind, read: u64) -> Duration {
    let reading = Duration::from_millis(read.saturating_mul(MILLISECONDS_A_SECOND).div_euclid(FIRST_READ_RATE));
    guessed(kind).load.saturating_add(reading)
}

impl Pricing<'_> {
    fn engine(&self, rung: &Path) -> Result<FormPriced, Unfit> {
        let record = rung.join(ENGINE_RECORD);
        let size = Rung::beside(self.files, &record, self.deadline)?;
        let read = planned(self.files, rung).map_err(Unfit::Unreadable)?;
        let bytes = purpose(self.kind).map_or(read, |kind| size.needs(kind));
        let each = guessed(self.kind).engine;
        let folder = rung.to_string_lossy().into_owned();
        let form = ModelForm::Engine { folder };
        Ok(FormPriced { form, size: size.rows.max(1), bytes, each, load: load_guessed(self.kind, read) })
    }

    fn engines(&self, package: &Path, card: &str) -> Result<Vec<FormPriced>, Unfit> {
        let rungs = recorded(self.files, package, card).map_err(Unfit::Unreadable)?;
        let mut engines = rungs.iter().map(|rung| self.engine(rung)).collect::<Result<Vec<_>, Unfit>>()?;
        engines.sort_by_key(|engine| engine.size);
        engines.dedup_by_key(|engine| engine.size);
        Ok(engines)
    }
}

pub struct PricedFor<'a> {
    pub package: &'a Path,
    pub kind: ModelKind,
    pub rows: u32,
    pub longest: u32,
}

fn prepared_size(model: &PricedFor<'_>, engines: &[FormPriced]) -> PreparedSize {
    let rowed = |purpose: Purpose| {
        let largest = engines.iter().map(|engine| engine.size).max();
        let rows = largest.map_or(model.rows, |most| most.saturating_add(1)).max(1);
        PreparedSize { rows, bytes: Rung { rows, tokens: model.longest }.needs(purpose) }
    };
    match model.kind {
        ModelKind::Embedding => rowed(Purpose::Embedding),
        ModelKind::Ranking => rowed(Purpose::Ranking),
        ModelKind::Layout => PREPARED_LAYOUT,
        ModelKind::Lines => PREPARED_LINES,
        ModelKind::Reading => PREPARED_READING,
        ModelKind::Describing => PREPARED_DESCRIBING,
    }
}

fn prepared_from(files: &dyn Files, model: &PricedFor<'_>) -> Result<u64, Failure> {
    match model.kind {
        ModelKind::Layout => weights(files, &model.package.join(PROCESSOR_GRAPHS)),
        ModelKind::Lines => bare_graphs(files, model.package),
        ModelKind::Embedding | ModelKind::Ranking | ModelKind::Reading | ModelKind::Describing => {
            weights(files, &model.package.join(CARD_GRAPHS))
        }
    }
}

struct CardPriced<'a> {
    card: &'a str,
    driver: &'a str,
    engines: &'a [FormPriced],
}

fn prepared_form(files: &dyn Files, model: &PricedFor<'_>, on: &CardPriced<'_>) -> Result<Option<FormPriced>, Unfit> {
    let PreparedSize { rows, bytes } = prepared_size(model, on.engines);
    let read = prepared_from(files, model).map_err(Unfit::Unreadable)?;
    let folder = prepared_engines(model.package, on.card).to_string_lossy().into_owned();
    let form = ModelForm::Prepared { folder, device: format!("{} with the driver {}", on.card, on.driver) };
    let (each, load) = (guessed(model.kind).prepared, load_guessed(model.kind, read));
    Ok((read > 0).then_some(FormPriced { form, size: rows, bytes, each, load }))
}

fn on_processor(files: &dyn Files, model: &PricedFor<'_>, threads: u32) -> Result<FormPriced, Unfit> {
    let PricedFor { package, kind, rows, .. } = *model;
    let size = if purpose(kind).is_some() { rows.clamp(1, PROCESSOR_ROWS) } else { PROCESSOR_SEATS };
    let bytes = weights(files, &package.join(PROCESSOR_GRAPHS)).map_err(Unfit::Unreadable)?;
    if bytes == 0 && purpose(kind).is_some() {
        return Err(Unfit::Part { file: PROCESSOR_GRAPHS.to_owned(), what: NO_GRAPH.to_owned() });
    }
    let (form, each) = (ModelForm::Graph { threads: threads.max(1) }, guessed(kind).processor);
    Ok(FormPriced { form, size, bytes, each, load: load_guessed(kind, bytes) })
}

fn offered(route: ModelRoute, device: DevicePriced<'_>, forms: Vec<FormPriced>) -> ModelPriced {
    let withheld = route.provider().filter(|_| !forms.is_empty() && !device.routes.contains(&route));
    ModelPriced { forms: if withheld.is_some() { Vec::new() } else { forms }, withheld }
}

pub fn priced(
    files: &dyn Files,
    model: &PricedFor<'_>,
    device: DevicePriced<'_>,
    deadline: Deadline,
) -> Result<ModelPriced, Unfit> {
    let Some(card) = device.card else {
        return Ok(ModelPriced { forms: vec![on_processor(files, model, device.threads)?], withheld: None });
    };
    let engines = Pricing { files, kind: model.kind, deadline }.engines(model.package, card)?;
    let engines = offered(ModelRoute::TensorRt, device, engines);
    let on = CardPriced { card, driver: device.driver, engines: &engines.forms };
    let prepared = prepared_form(files, model, &on)?.into_iter().collect();
    let prepared = offered(ModelRoute::Rtx, device, prepared);
    let mut forms = engines.forms;
    forms.truncate(MOST_FORMS.saturating_sub(prepared.forms.len()));
    forms.extend(prepared.forms);
    Ok(ModelPriced { forms, withheld: engines.withheld.or(prepared.withheld) })
}
