use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::num::wide;
use sift_core::wire::{Damaged, Reader, Writer, flag};

use crate::block::read_listed;
use crate::calls::{ModelAnswer, ModelCall, read_answer, read_call, write_answer, write_call};
use crate::lengths::{RowLengths, read_lengths, write_lengths};
use crate::readout::{brief, hash, short};
use crate::wired::TalkMessage;

pub const VERSION: u32 = 18;
pub const SIGN_EVERY: Duration = Duration::from_secs(1);
pub const MOST_PATH: usize = 4 << 10;
pub const MOST_LADDER: u64 = 16;
pub const MOST_SIGNED: u64 = 64;

const KINDS: [ModelKind; 6] = [
    ModelKind::Embedding,
    ModelKind::Ranking,
    ModelKind::Layout,
    ModelKind::Lines,
    ModelKind::Reading,
    ModelKind::Describing,
];

const FORM_ENGINE: u8 = 0;
const FORM_PREPARED: u8 = 1;
const FORM_GRAPH: u8 = 2;

const ORDER_HELLO: u8 = 41;
const ORDER_LOAD: u8 = 42;
const ORDER_UNLOAD: u8 = 43;
const ORDER_CALL: u8 = 44;
const ORDER_BYE: u8 = 46;
const ORDER_TURN: u8 = 47;

const NEWS_GREETED: u8 = 61;
const NEWS_LOADED: u8 = 62;
const NEWS_UNLOADED: u8 = 63;
const NEWS_ANSWER: u8 = 64;
const NEWS_SIGN: u8 = 65;
const NEWS_FAILED: u8 = 67;
const NEWS_REFUSED: u8 = 68;
const NEWS_WAITS: u8 = 69;
const NEWS_TURNED: u8 = 70;
const NEWS_UNRECORDED: u8 = 71;
const NEWS_NOTED: u8 = 72;
const NEWS_ASIDE: u8 = 73;
const NEWS_BACK: u8 = 74;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ModelKind {
    Embedding,
    Ranking,
    Layout,
    Lines,
    Reading,
    Describing,
}

impl ModelKind {
    #[must_use]
    pub fn tag(self) -> u8 {
        KINDS.iter().position(|kind| *kind == self).and_then(|place| u8::try_from(place).ok()).unwrap_or(u8::MAX)
    }

    pub fn of(tag: u8) -> Result<Self, Damaged> {
        KINDS.get(usize::from(tag)).copied().ok_or(Damaged)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModelForm {
    Engine { folder: String },
    Prepared { folder: String, device: String },
    Graph { threads: u32 },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelLoad {
    pub model: u32,
    pub kind: ModelKind,
    pub package: String,
    pub form: ModelForm,
    pub size: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PictureWindow {
    pub calls: u32,
    pub bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelFacts {
    pub package: ContentHash,
    pub width: u32,
    pub lengths: RowLengths,
    pub most_rows: u32,
    pub sizes: Vec<u64>,
    pub window: PictureWindow,
    pub apart: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LoadAt {
    pub model: u32,
    pub step: u32,
    pub steps: u32,
    pub prepares: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CallAt {
    pub id: u64,
    pub done: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorkerSign {
    pub loading: Vec<LoadAt>,
    pub running: Vec<CallAt>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorkerOrder {
    Hello { version: u32 },
    Load(ModelLoad),
    Unload { model: u32 },
    Call(ModelCall),
    Turn { model: u32 },
    Bye,
}

#[derive(Clone, Debug, PartialEq)]
pub enum WorkerNews {
    Greeted { version: u32 },
    Loaded { model: u32, facts: ModelFacts, micros: u64 },
    Unloaded { model: u32 },
    Answer(ModelAnswer),
    Sign(WorkerSign),
    Failed { call: u64, model: u32, reason: String },
    Refused { call: u64, reason: String },
    Waits { model: u32 },
    Turned { model: u32, micros: u64, waits: bool },
    Aside { model: u32 },
    Back,
    Unrecorded { package: String, reason: String },
    Noted { model: u32, note: String },
}

fn path(reader: &mut Reader<'_>) -> Result<String, Damaged> {
    let text = reader.text()?;
    if text.len() > MOST_PATH { Err(Damaged) } else { Ok(text.to_owned()) }
}

fn write_load(writer: &mut Writer, load: &ModelLoad) {
    writer.number(u64::from(load.model));
    writer.byte(load.kind.tag());
    writer.text(&load.package);
    match &load.form {
        ModelForm::Engine { folder } => {
            writer.byte(FORM_ENGINE);
            writer.text(folder);
        }
        ModelForm::Prepared { folder, device } => {
            writer.byte(FORM_PREPARED);
            writer.text(folder);
            writer.text(device);
        }
        ModelForm::Graph { threads } => {
            writer.byte(FORM_GRAPH);
            writer.number(u64::from(*threads));
        }
    }
    writer.number(u64::from(load.size));
}

fn read_load(reader: &mut Reader<'_>) -> Result<ModelLoad, Damaged> {
    let (model, kind, package) = (reader.small()?, ModelKind::of(reader.byte()?)?, path(reader)?);
    let form = match reader.byte()? {
        FORM_ENGINE => ModelForm::Engine { folder: path(reader)? },
        FORM_PREPARED => ModelForm::Prepared { folder: path(reader)?, device: path(reader)? },
        FORM_GRAPH => ModelForm::Graph { threads: reader.small()? },
        _ => return Err(Damaged),
    };
    Ok(ModelLoad { model, kind, package, form, size: reader.small()? })
}

pub(crate) fn write_facts(writer: &mut Writer, facts: &ModelFacts) {
    writer.raw(facts.package.bytes());
    write_lengths(writer, facts.lengths);
    for number in [facts.width, facts.most_rows] {
        writer.number(u64::from(number));
    }
    writer.number(wide(facts.sizes.len()));
    for size in &facts.sizes {
        writer.number(*size);
    }
    writer.number(u64::from(facts.window.calls));
    writer.number(facts.window.bytes);
    writer.byte(u8::from(facts.apart));
}

pub(crate) fn read_facts(reader: &mut Reader<'_>) -> Result<ModelFacts, Damaged> {
    let (package, lengths) = (hash(reader)?, read_lengths(reader)?);
    let (width, most_rows) = (reader.small()?, reader.small()?);
    let sizes = read_listed(reader, MOST_LADDER, Reader::number)?;
    let window = PictureWindow { calls: reader.small()?, bytes: reader.number()? };
    Ok(ModelFacts { package, width, lengths, most_rows, sizes, window, apart: flag(reader)? })
}

pub(crate) fn write_calls_at(writer: &mut Writer, running: &[CallAt]) {
    writer.number(wide(running.len()));
    for call in running {
        writer.number(call.id);
        writer.number(u64::from(call.done));
    }
}

pub(crate) fn read_call_at(reader: &mut Reader<'_>) -> Result<CallAt, Damaged> {
    Ok(CallAt { id: reader.number()?, done: reader.small()? })
}

fn write_sign(writer: &mut Writer, sign: &WorkerSign) {
    writer.number(wide(sign.loading.len()));
    for load in &sign.loading {
        for number in [load.model, load.step, load.steps] {
            writer.number(u64::from(number));
        }
        writer.byte(u8::from(load.prepares));
    }
    write_calls_at(writer, &sign.running);
}

fn read_load_at(reader: &mut Reader<'_>) -> Result<LoadAt, Damaged> {
    let (model, step, steps) = (reader.small()?, reader.small()?, reader.small()?);
    Ok(LoadAt { model, step, steps, prepares: flag(reader)? })
}

fn read_sign(reader: &mut Reader<'_>) -> Result<WorkerSign, Damaged> {
    let loading = read_listed(reader, MOST_SIGNED, read_load_at)?;
    Ok(WorkerSign { loading, running: read_listed(reader, MOST_SIGNED, read_call_at)? })
}

impl TalkMessage for WorkerOrder {
    fn write(&self, writer: &mut Writer) {
        match self {
            Self::Hello { version } => {
                writer.byte(ORDER_HELLO);
                writer.number(u64::from(*version));
            }
            Self::Load(load) => {
                writer.byte(ORDER_LOAD);
                write_load(writer, load);
            }
            Self::Unload { model } => {
                writer.byte(ORDER_UNLOAD);
                writer.number(u64::from(*model));
            }
            Self::Call(call) => {
                writer.byte(ORDER_CALL);
                write_call(writer, call);
            }
            Self::Turn { model } => {
                writer.byte(ORDER_TURN);
                writer.number(u64::from(*model));
            }
            Self::Bye => writer.byte(ORDER_BYE),
        }
    }

    fn read(reader: &mut Reader<'_>) -> Result<Self, Damaged> {
        Ok(match reader.byte()? {
            ORDER_HELLO => Self::Hello { version: reader.small()? },
            ORDER_LOAD => Self::Load(read_load(reader)?),
            ORDER_UNLOAD => Self::Unload { model: reader.small()? },
            ORDER_CALL => Self::Call(read_call(reader)?),
            ORDER_TURN => Self::Turn { model: reader.small()? },
            ORDER_BYE => Self::Bye,
            _ => return Err(Damaged),
        })
    }
}

fn write_trouble(writer: &mut Writer, news: &WorkerNews) {
    if let WorkerNews::Failed { call, model, reason } = news {
        writer.byte(NEWS_FAILED);
        writer.number(*call);
        writer.number(u64::from(*model));
        return writer.text(brief(reason));
    }
    if let WorkerNews::Refused { call, reason } = news {
        writer.byte(NEWS_REFUSED);
        writer.number(*call);
        return writer.text(brief(reason));
    }
    if let WorkerNews::Noted { model, note } = news {
        writer.byte(NEWS_NOTED);
        writer.number(u64::from(*model));
        return writer.text(brief(note));
    }
    let WorkerNews::Unrecorded { package, reason } = news else { return };
    writer.byte(NEWS_UNRECORDED);
    writer.text(package);
    writer.text(brief(reason));
}

fn write_news(writer: &mut Writer, news: &WorkerNews) {
    match news {
        WorkerNews::Greeted { version } => {
            writer.byte(NEWS_GREETED);
            writer.number(u64::from(*version));
        }
        WorkerNews::Loaded { model, facts, micros } => {
            writer.byte(NEWS_LOADED);
            writer.number(u64::from(*model));
            write_facts(writer, facts);
            writer.number(*micros);
        }
        WorkerNews::Unloaded { model } => {
            writer.byte(NEWS_UNLOADED);
            writer.number(u64::from(*model));
        }
        WorkerNews::Answer(answer) => {
            writer.byte(NEWS_ANSWER);
            write_answer(writer, answer);
        }
        WorkerNews::Sign(sign) => {
            writer.byte(NEWS_SIGN);
            write_sign(writer, sign);
        }
        WorkerNews::Waits { model } => {
            writer.byte(NEWS_WAITS);
            writer.number(u64::from(*model));
        }
        WorkerNews::Turned { model, micros, waits } => {
            writer.byte(NEWS_TURNED);
            writer.number(u64::from(*model));
            writer.number(*micros);
            writer.byte(u8::from(*waits));
        }
        WorkerNews::Aside { model } => {
            writer.byte(NEWS_ASIDE);
            writer.number(u64::from(*model));
        }
        WorkerNews::Back => writer.byte(NEWS_BACK),
        trouble @ (WorkerNews::Failed { .. }
        | WorkerNews::Refused { .. }
        | WorkerNews::Unrecorded { .. }
        | WorkerNews::Noted { .. }) => write_trouble(writer, trouble),
    }
}

fn read_news(reader: &mut Reader<'_>) -> Result<WorkerNews, Damaged> {
    Ok(match reader.byte()? {
        NEWS_GREETED => WorkerNews::Greeted { version: reader.small()? },
        NEWS_LOADED => {
            WorkerNews::Loaded { model: reader.small()?, facts: read_facts(reader)?, micros: reader.number()? }
        }
        NEWS_UNLOADED => WorkerNews::Unloaded { model: reader.small()? },
        NEWS_ANSWER => WorkerNews::Answer(read_answer(reader)?),
        NEWS_SIGN => WorkerNews::Sign(read_sign(reader)?),
        NEWS_FAILED => WorkerNews::Failed { call: reader.number()?, model: reader.small()?, reason: short(reader)? },
        NEWS_REFUSED => WorkerNews::Refused { call: reader.number()?, reason: short(reader)? },
        turning => return read_turning(turning, reader),
    })
}

fn read_turning(tag: u8, reader: &mut Reader<'_>) -> Result<WorkerNews, Damaged> {
    match tag {
        NEWS_WAITS => Ok(WorkerNews::Waits { model: reader.small()? }),
        NEWS_TURNED => {
            Ok(WorkerNews::Turned { model: reader.small()?, micros: reader.number()?, waits: flag(reader)? })
        }
        NEWS_ASIDE => Ok(WorkerNews::Aside { model: reader.small()? }),
        NEWS_BACK => Ok(WorkerNews::Back),
        NEWS_UNRECORDED => Ok(WorkerNews::Unrecorded { package: path(reader)?, reason: short(reader)? }),
        NEWS_NOTED => Ok(WorkerNews::Noted { model: reader.small()?, note: short(reader)? }),
        _ => Err(Damaged),
    }
}

impl TalkMessage for WorkerNews {
    fn write(&self, writer: &mut Writer) {
        write_news(writer, self);
    }

    fn read(reader: &mut Reader<'_>) -> Result<Self, Damaged> {
        read_news(reader)
    }
}
