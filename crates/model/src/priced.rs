use std::path::{Path, PathBuf};
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::num::{at, real};
use sift_core::time::Deadline;
use sift_proto::worker::{ModelForm, ModelKind};
use sift_store::failure::Failure;
use sift_store::files::Files;

use crate::engines::{ENGINE_PLAN, prepared_engines, prepared_place, recorded};
use crate::formula::Purpose;
use crate::libraries::ModelRoute;
use crate::prepared_record::{LoadAsked, preparing_left};
use crate::prepared_rows::PreparedRows;
use crate::prepared_shapes::{row_shapes, shapes_hash};
use crate::rung::{ENGINE_RECORD, Rung};
use crate::supplied::{CPU_SPEED, RTX_SPEED, TENSORRT_SPEED};
use crate::unfit::Unfit;

pub const MOST_FORMS: usize = 16;
pub const PROCESSOR_GRAPHS: &str = "graphs.cpu";
pub const CARD_GRAPHS: &str = "graphs.gpu";
const NO_GRAPH: &str = "holds no graph on this machine, which keeps only what the engine reads of the model";
const FIRST_READ_RATE: u64 = 256 << 20;
const FIRST_PREPARING_RATE: u64 = 16 << 20;
const LEAST_PREPARING: Duration = Duration::from_secs(1);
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
    pub preparing: Duration,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ModelPriced {
    pub forms: Vec<FormPriced>,
    pub withheld: Option<&'static str>,
}

#[derive(Clone, Copy, Debug)]
pub struct DevicePriced<'a> {
    pub card: Option<&'a str>,
    pub number: u32,
    pub libraries: Option<ContentHash>,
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

fn guessed(kind: ModelKind) -> FirstGuess {
    match kind {
        ModelKind::Embedding | ModelKind::Ranking => FirstGuess {
            engine: real(TENSORRT_SPEED).recip(),
            prepared: real(RTX_SPEED).recip(),
            processor: real(CPU_SPEED).recip(),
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

const fn spent(bytes: u64, a_second: u64) -> Duration {
    Duration::from_millis(bytes.saturating_mul(MILLISECONDS_A_SECOND).div_euclid(a_second))
}

fn load_guessed(kind: ModelKind, read: u64) -> Duration {
    guessed(kind).load.saturating_add(spent(read, FIRST_READ_RATE))
}

const fn preparing_guessed(read: u64) -> Duration {
    LEAST_PREPARING.saturating_add(spent(read, FIRST_PREPARING_RATE))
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
        Ok(FormPriced {
            form,
            size: size.rows.max(1),
            bytes,
            each,
            load: load_guessed(self.kind, read),
            preparing: Duration::ZERO,
        })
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
    pub name: ContentHash,
    pub kind: ModelKind,
    pub rows: u32,
    pub longest: u32,
}

fn prepared_size(model: &PricedFor<'_>, engines: &[FormPriced], read: u64) -> PreparedSize {
    let rowed = |purpose: Purpose| {
        let largest = engines.iter().map(|engine| engine.size).max();
        let rows = largest.map_or(model.rows, |most| most.saturating_add(1)).max(1);
        let prepared = PreparedRows::of(purpose, Rung { rows: model.rows, tokens: model.longest });
        PreparedSize { rows, bytes: prepared.needs(purpose, read) }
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
    number: u32,
    libraries: Option<ContentHash>,
    driver: &'a str,
    engines: &'a [FormPriced],
    deadline: Deadline,
}

fn prepared_form(files: &dyn Files, model: &PricedFor<'_>, on: &CardPriced<'_>) -> Result<Option<FormPriced>, Unfit> {
    let read = prepared_from(files, model).map_err(Unfit::Unreadable)?;
    let PreparedSize { rows, bytes } = prepared_size(model, on.engines, read);
    let (engines, device) =
        (prepared_engines(model.package, on.card), format!("{} with the driver {}", on.card, on.driver));
    let place = prepared_place(&engines, at(on.number));
    let most = Rung { rows: model.rows, tokens: model.longest };
    let shapes = purpose(model.kind)
        .map(|purpose| row_shapes(purpose, most))
        .map(|asked| shapes_hash(&asked.parts, &asked.ahead));
    let left = |libraries| {
        let asked = LoadAsked { device: &device, libraries, package: model.name, shapes };
        preparing_left(files, &place, &asked, on.deadline).map_err(Unfit::Unreadable)
    };
    let preparing = on.libraries.map(left).transpose()?.flatten().unwrap_or_else(|| preparing_guessed(read));
    let form = ModelForm::Prepared { folder: place.to_string_lossy().into_owned(), device };
    let (each, load) = (guessed(model.kind).prepared, load_guessed(model.kind, read));
    Ok((read > 0).then_some(FormPriced { form, size: rows, bytes, each, load, preparing }))
}

fn on_processor(files: &dyn Files, model: &PricedFor<'_>, threads: u32) -> Result<FormPriced, Unfit> {
    let PricedFor { package, kind, rows, .. } = *model;
    let size = if purpose(kind).is_some() { rows.clamp(1, PROCESSOR_ROWS) } else { PROCESSOR_SEATS };
    let bytes = weights(files, &package.join(PROCESSOR_GRAPHS)).map_err(Unfit::Unreadable)?;
    if bytes == 0 && purpose(kind).is_some() {
        return Err(Unfit::Part { file: PROCESSOR_GRAPHS.to_owned(), what: NO_GRAPH.to_owned() });
    }
    let (form, each) = (ModelForm::Graph { threads: threads.max(1) }, guessed(kind).processor);
    Ok(FormPriced { form, size, bytes, each, load: load_guessed(kind, bytes), preparing: Duration::ZERO })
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
    let DevicePriced { number, libraries, driver, .. } = device;
    let on = CardPriced { card, number, libraries, driver, engines: &engines.forms, deadline };
    let prepared = prepared_form(files, model, &on)?.into_iter().collect();
    let prepared = offered(ModelRoute::Rtx, device, prepared);
    let mut forms = engines.forms;
    forms.truncate(MOST_FORMS.saturating_sub(prepared.forms.len()));
    forms.extend(prepared.forms);
    Ok(ModelPriced { forms, withheld: engines.withheld.or(prepared.withheld) })
}
