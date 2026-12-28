use std::path::{Path, PathBuf};
use std::time::Duration;

use sift_core::time::Deadline;
use sift_proto::worker::{ModelForm, ModelKind};
use sift_store::failure::Failure;
use sift_store::files::Files;

use crate::engines::{ENGINE_PLAN, recorded};
use crate::formula::Purpose;
use crate::rung::{ENGINE_RECORD, Rung};
use crate::unfit::Unfit;

pub const MOST_FORMS: usize = 16;
pub const PROCESSOR_GRAPHS: &str = "graphs.cpu";
pub const CARD_GRAPHS: &str = "graphs.gpu";
const NO_GRAPH: &str = "holds no graph on this machine, which keeps only what the engine reads of the model";
const FIRST_READ_RATE: u64 = 256 << 20;
const PROCESSOR_SEATS: u32 = 8;
const PROCESSOR_ROWS: u32 = 8;

#[derive(Clone, Debug, PartialEq)]
pub struct FormPriced {
    pub form: ModelForm,
    pub size: u32,
    pub bytes: u64,
    pub each: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ModelPriced {
    pub forms: Vec<FormPriced>,
    pub load: Duration,
}

#[derive(Clone, Copy, Debug)]
pub struct DevicePriced<'a> {
    pub card: Option<&'a str>,
    pub prepared: bool,
    pub threads: u32,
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
            FirstGuess { engine: 1.0 / 535.0, prepared: 1.0, processor: 1.0, load: Duration::from_secs(6) }
        }
        ModelKind::Lines => {
            FirstGuess { engine: 1.0 / 127.0, prepared: 2.0, processor: 2.0, load: Duration::from_secs(6) }
        }
        ModelKind::Reading => {
            FirstGuess { engine: 0.02, prepared: 20.0, processor: 20.0, load: Duration::from_secs(10) }
        }
        ModelKind::Describing => {
            FirstGuess { engine: 1.0, prepared: 90.0, processor: 90.0, load: Duration::from_secs(15) }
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

fn weights(files: &dyn Files, graphs: &Path) -> Result<u64, Failure> {
    let mut held = 0_u64;
    for folder in with_parts(files, graphs)? {
        for name in files.list(&folder)?.into_iter().filter(|name| name.contains('.')) {
            match files.length(&folder.join(&name)) {
                Err(Failure::Missing(_)) => {}
                length => held = held.saturating_add(length?),
            }
        }
    }
    Ok(held)
}

struct Pricing<'a> {
    files: &'a dyn Files,
    kind: ModelKind,
    deadline: Deadline,
}

impl Pricing<'_> {
    fn engine(&self, rung: &Path) -> Result<FormPriced, Unfit> {
        let record = rung.join(ENGINE_RECORD);
        let size = Rung::beside(self.files, &record, self.deadline)?;
        let reckoned = purpose(self.kind).map_or_else(|| planned(self.files, rung), |kind| Ok(size.needs(kind)));
        let bytes = reckoned.map_err(Unfit::Unreadable)?;
        let each = guessed(self.kind).engine;
        let folder = rung.to_string_lossy().into_owned();
        Ok(FormPriced { form: ModelForm::Engine { folder }, size: size.rows.max(1), bytes, each })
    }

    fn engines(&self, package: &Path, card: &str) -> Result<Vec<FormPriced>, Unfit> {
        let rungs = recorded(self.files, package, card).map_err(Unfit::Unreadable)?;
        rungs.iter().map(|rung| self.engine(rung)).collect()
    }
}

pub struct PricedFor<'a> {
    pub package: &'a Path,
    pub kind: ModelKind,
    pub rows: u32,
    pub longest: u32,
}

fn prepared_form(files: &dyn Files, model: &PricedFor<'_>, built: &[FormPriced]) -> Result<Option<FormPriced>, Unfit> {
    let Some(rowed) = purpose(model.kind) else { return Ok(None) };
    if weights(files, &model.package.join(CARD_GRAPHS)).map_err(Unfit::Unreadable)? == 0 {
        return Ok(None);
    }
    let above = |most: u32| most.saturating_add(1);
    let size = built.iter().map(|form| form.size).max().map_or(model.rows, above).max(1);
    let bytes = Rung { rows: size, tokens: model.longest }.needs(rowed);
    Ok(Some(FormPriced { form: ModelForm::Prepared, size, bytes, each: guessed(model.kind).prepared }))
}

pub fn priced(
    files: &dyn Files,
    model: &PricedFor<'_>,
    device: DevicePriced<'_>,
    deadline: Deadline,
) -> Result<ModelPriced, Unfit> {
    let PricedFor { package, kind, rows, .. } = *model;
    let guess = guessed(kind);
    let pricing = Pricing { files, kind, deadline };
    let mut forms = if let Some(card) = device.card {
        pricing.engines(package, card)?
    } else {
        let size = if purpose(kind).is_some() { rows.clamp(1, PROCESSOR_ROWS) } else { PROCESSOR_SEATS };
        let bytes = weights(files, &package.join(PROCESSOR_GRAPHS)).map_err(Unfit::Unreadable)?;
        if bytes == 0 && purpose(kind).is_some() {
            return Err(Unfit::Part { file: PROCESSOR_GRAPHS.to_owned(), what: NO_GRAPH.to_owned() });
        }
        let form = ModelForm::Graph { threads: device.threads.max(1) };
        vec![FormPriced { form, size, bytes, each: guess.processor }]
    };
    if device.card.is_some() && device.prepared {
        forms.extend(prepared_form(files, model, &forms)?);
    }
    forms.sort_by_key(|form| form.size);
    forms.dedup_by_key(|form| form.size);
    let prepared = forms.iter().position(|form| form.form == ModelForm::Prepared).map(|place| forms.remove(place));
    forms.truncate(MOST_FORMS.saturating_sub(usize::from(prepared.is_some())));
    forms.extend(prepared);
    let largest = forms.iter().map(|form| form.bytes).max().unwrap_or(0);
    let reading = Duration::from_secs(largest.div_euclid(FIRST_READ_RATE));
    Ok(ModelPriced { forms, load: guess.load.saturating_add(reading) })
}
