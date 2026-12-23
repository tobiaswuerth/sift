use std::cmp::Reverse;
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::num::{far, wide};
use sift_core::wire::{Damaged, Reader, Writer};

use crate::readout::{Readout, read_readouts, write_readouts};

pub const VERSION: u32 = 3;

const KIND_HELLO: u8 = 1;
const KIND_READY: u8 = 2;
const KIND_ENCODE: u8 = 3;
const KIND_VECTORS: u8 = 4;
const KIND_RANK: u8 = 5;
const KIND_SCORES: u8 = 6;
const KIND_FAILED: u8 = 7;
const KIND_BYE: u8 = 8;
const KIND_CONVERT: u8 = 9;
const KIND_READOUTS: u8 = 10;
const KIND_REFUSED: u8 = 11;
const SENT_BYTES: u8 = 0;
const SENT_PATH: u8 = 1;

const FLAG_CLEAR: u8 = 0;
const FLAG_SET: u8 = 1;
const HASH_BYTES: usize = 32;
const FLOAT_BYTES: usize = 4;
const MOST_ROWS: u64 = 1 << 20;
pub const MOST_TIMING_SHAPES: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimingShape {
    pub rows: u32,
    pub tokens: u32,
    pub micros: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Timing {
    pub shapes: Vec<TimingShape>,
}

#[derive(Clone, Copy)]
struct TimingPoint {
    area: u64,
    micros: u32,
}

impl Timing {
    #[must_use]
    pub fn estimate(&self, rows: u32, tokens: u32) -> Option<Duration> {
        if rows == 0 || tokens == 0 {
            return None;
        }
        let area = u64::from(rows).checked_mul(u64::from(tokens))?;
        let lower = self.lower(area);
        let upper = self.upper(area);
        let micros: u128 = match (lower, upper) {
            (Some(low), Some(high)) if low.area == high.area => u128::from(low.micros.max(high.micros)),
            (Some(low), Some(high)) => {
                let base = u128::from(low.micros);
                let peak = u128::from(high.micros.max(low.micros));
                let rise = peak.checked_sub(base)?;
                let span = u128::from(high.area.checked_sub(low.area)?);
                let offset = u128::from(area.checked_sub(low.area)?);
                base.checked_add(rise.checked_mul(offset)?.checked_div(span)?)?
            }
            (Some(low), None) => {
                let total = u128::from(low.micros).checked_mul(u128::from(area))?;
                total.checked_div(u128::from(low.area))?
            }
            (None, Some(high)) => u128::from(high.micros),
            (None, None) => return None,
        };
        u64::try_from(micros).map_or(None, |found| Some(Duration::from_micros(found)))
    }

    fn lower(&self, area: u64) -> Option<TimingPoint> {
        self.points().filter(|point| point.area <= area).max_by_key(|point| point.area)
    }

    fn upper(&self, area: u64) -> Option<TimingPoint> {
        self.points().filter(|point| point.area >= area).min_by_key(|point| (point.area, Reverse(point.micros)))
    }

    fn points(&self) -> impl Iterator<Item = TimingPoint> + '_ {
        self.shapes.iter().take(MOST_TIMING_SHAPES).filter_map(|shape| {
            if shape.rows == 0 || shape.tokens == 0 || shape.micros == 0 {
                return None;
            }
            let area = u64::from(shape.rows).checked_mul(u64::from(shape.tokens))?;
            Some(TimingPoint { area, micros: shape.micros })
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Model {
    pub front: ContentHash,
    pub weights: ContentHash,
    pub width: u32,
    pub most_tokens: u32,
    pub most_rows: u32,
    pub ranks: bool,
    pub device: String,
    pub timing: Timing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ticket {
    pub id: u64,
    pub urgent: bool,
    pub budget_ms: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sent {
    Bytes(Vec<u8>),
    Path { path: String, size: u64 },
}

#[derive(Clone, Debug, PartialEq)]
pub enum Message {
    Hello { version: u32, token: String },
    Ready(Model),
    Encode { call: Ticket, rows: Vec<Vec<u32>> },
    Vectors { id: u64, width: u32, values: Vec<f32> },
    Rank { call: Ticket, pairs: Vec<Vec<u32>> },
    Scores { id: u64, values: Vec<f32> },
    Failed { id: u64, reason: String },
    Refused { id: u64, reason: String },
    Convert { call: Ticket, name: String, sent: Sent },
    Readouts { id: u64, readouts: Vec<Readout> },
    Bye,
}

impl Message {
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut writer = Writer::default();
        match self {
            Self::Hello { version, token } => {
                writer.byte(KIND_HELLO);
                writer.number(u64::from(*version));
                writer.text(token);
            }
            Self::Ready(model) => write_ready(&mut writer, model),
            Self::Encode { call, rows } => write_call(&mut writer, KIND_ENCODE, *call, rows),
            Self::Vectors { id, width, values } => {
                writer.byte(KIND_VECTORS);
                writer.number(*id);
                writer.number(u64::from(*width));
                write_floats(&mut writer, values);
            }
            Self::Rank { call, pairs } => write_call(&mut writer, KIND_RANK, *call, pairs),
            Self::Scores { id, values } => {
                writer.byte(KIND_SCORES);
                writer.number(*id);
                write_floats(&mut writer, values);
            }
            Self::Failed { id, reason } | Self::Refused { id, reason } => {
                writer.byte(self.declining());
                writer.number(*id);
                writer.text(reason);
            }
            Self::Convert { call, name, sent } => write_convert(&mut writer, *call, name, sent),
            Self::Readouts { id, readouts } => {
                writer.byte(KIND_READOUTS);
                writer.number(*id);
                write_readouts(&mut writer, readouts);
            }
            Self::Bye => writer.byte(KIND_BYE),
        }
        writer.finish()
    }

    const fn declining(&self) -> u8 {
        if matches!(self, Self::Refused { .. }) { KIND_REFUSED } else { KIND_FAILED }
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, Damaged> {
        let mut reader = Reader::new(bytes);
        let message = read_message(&mut reader)?;
        if reader.is_empty() { Ok(message) } else { Err(Damaged) }
    }
}

fn write_ready(writer: &mut Writer, model: &Model) {
    writer.byte(KIND_READY);
    writer.raw(model.front.bytes());
    writer.raw(model.weights.bytes());
    writer.number(u64::from(model.width));
    writer.number(u64::from(model.most_tokens));
    writer.number(u64::from(model.most_rows));
    writer.byte(if model.ranks { FLAG_SET } else { FLAG_CLEAR });
    writer.text(&model.device);
    if !model.timing.shapes.is_empty() {
        writer.number(wide(model.timing.shapes.len()));
        for shape in &model.timing.shapes {
            writer.number(u64::from(shape.rows));
            writer.number(u64::from(shape.tokens));
            writer.number(u64::from(shape.micros));
        }
    }
}

fn write_convert(writer: &mut Writer, call: Ticket, name: &str, sent: &Sent) {
    writer.byte(KIND_CONVERT);
    write_ticket(writer, call);
    writer.text(name);
    match sent {
        Sent::Bytes(bytes) => {
            writer.byte(SENT_BYTES);
            writer.bytes(bytes);
        }
        Sent::Path { path, size } => {
            writer.byte(SENT_PATH);
            writer.text(path);
            writer.number(*size);
        }
    }
}

fn read_sent(reader: &mut Reader<'_>) -> Result<Sent, Damaged> {
    match reader.byte()? {
        SENT_BYTES => Ok(Sent::Bytes(reader.bytes()?.to_vec())),
        SENT_PATH => Ok(Sent::Path { path: reader.text()?.to_owned(), size: reader.number()? }),
        _ => Err(Damaged),
    }
}

fn read_message(reader: &mut Reader<'_>) -> Result<Message, Damaged> {
    match reader.byte()? {
        kind @ KIND_HELLO..=KIND_FAILED => read_model(reader, kind),
        kind @ KIND_CONVERT..=KIND_READOUTS => read_converted(reader, kind),
        KIND_REFUSED => Ok(Message::Refused { id: reader.number()?, reason: reader.text()?.to_owned() }),
        KIND_BYE => Ok(Message::Bye),
        _ => Err(Damaged),
    }
}

fn read_model(reader: &mut Reader<'_>, kind: u8) -> Result<Message, Damaged> {
    match kind {
        KIND_HELLO => Ok(Message::Hello { version: reader.small()?, token: reader.text()?.to_owned() }),
        KIND_READY => read_ready(reader),
        KIND_ENCODE => Ok(Message::Encode { call: call(reader)?, rows: rows(reader)? }),
        KIND_VECTORS => Ok(Message::Vectors { id: reader.number()?, width: reader.small()?, values: values(reader)? }),
        KIND_RANK => Ok(Message::Rank { call: call(reader)?, pairs: rows(reader)? }),
        KIND_SCORES => Ok(Message::Scores { id: reader.number()?, values: values(reader)? }),
        _ => Ok(Message::Failed { id: reader.number()?, reason: reader.text()?.to_owned() }),
    }
}

fn read_converted(reader: &mut Reader<'_>, kind: u8) -> Result<Message, Damaged> {
    match kind {
        KIND_CONVERT => {
            Ok(Message::Convert { call: call(reader)?, name: reader.text()?.to_owned(), sent: read_sent(reader)? })
        }
        _ => Ok(Message::Readouts { id: reader.number()?, readouts: read_readouts(reader)? }),
    }
}

fn read_ready(reader: &mut Reader<'_>) -> Result<Message, Damaged> {
    let model = Model {
        front: hash(reader)?,
        weights: hash(reader)?,
        width: reader.small()?,
        most_tokens: reader.small()?,
        most_rows: reader.small()?,
        ranks: flag(reader)?,
        device: reader.text()?.to_owned(),
        timing: timing(reader)?,
    };
    Ok(Message::Ready(model))
}

fn timing(reader: &mut Reader<'_>) -> Result<Timing, Damaged> {
    if reader.is_empty() {
        return Ok(Timing::default());
    }
    let count = reader.number()?;
    if count > wide(MOST_TIMING_SHAPES) {
        return Err(Damaged);
    }
    let shapes = (0..count).map(|_| timing_shape(reader)).collect::<Result<Vec<TimingShape>, Damaged>>()?;
    Ok(Timing { shapes })
}

fn timing_shape(reader: &mut Reader<'_>) -> Result<TimingShape, Damaged> {
    let rows = reader.small()?;
    let tokens = reader.small()?;
    let micros = reader.small()?;
    if rows == 0 || tokens == 0 || micros == 0 {
        return Err(Damaged);
    }
    Ok(TimingShape { rows, tokens, micros })
}

fn write_ticket(writer: &mut Writer, call: Ticket) {
    writer.number(call.id);
    writer.byte(if call.urgent { FLAG_SET } else { FLAG_CLEAR });
    writer.number(u64::from(call.budget_ms));
}

fn write_call(writer: &mut Writer, kind: u8, call: Ticket, rows: &[Vec<u32>]) {
    writer.byte(kind);
    write_ticket(writer, call);
    writer.number(wide(rows.len()));
    for row in rows {
        writer.number(wide(row.len()));
        for token in row {
            writer.number(u64::from(*token));
        }
    }
}

fn write_floats(writer: &mut Writer, values: &[f32]) {
    writer.number(wide(values.len()));
    let bytes: Vec<u8> = values.iter().flat_map(|value| value.to_le_bytes()).collect();
    writer.raw(&bytes);
}

fn flag(reader: &mut Reader<'_>) -> Result<bool, Damaged> {
    match reader.byte()? {
        FLAG_CLEAR => Ok(false),
        FLAG_SET => Ok(true),
        _ => Err(Damaged),
    }
}

fn hash(reader: &mut Reader<'_>) -> Result<ContentHash, Damaged> {
    reader.raw(HASH_BYTES)?.first_chunk::<HASH_BYTES>().map(|bytes| ContentHash::from_bytes(*bytes)).ok_or(Damaged)
}

fn call(reader: &mut Reader<'_>) -> Result<Ticket, Damaged> {
    Ok(Ticket { id: reader.number()?, urgent: flag(reader)?, budget_ms: reader.small()? })
}

fn rows(reader: &mut Reader<'_>) -> Result<Vec<Vec<u32>>, Damaged> {
    let count = reader.number()?;
    if count > MOST_ROWS {
        return Err(Damaged);
    }
    let mut rows = Vec::new();
    for _ in 0..count {
        let length = reader.number()?;
        rows.push((0..length).map(|_| reader.small()).collect::<Result<Vec<u32>, Damaged>>()?);
    }
    Ok(rows)
}

fn values(reader: &mut Reader<'_>) -> Result<Vec<f32>, Damaged> {
    let count = far(reader.number()?);
    let bytes = reader.raw(count.checked_mul(FLOAT_BYTES).ok_or(Damaged)?)?;
    Ok(bytes.as_chunks::<FLOAT_BYTES>().0.iter().map(|chunk| f32::from_le_bytes(*chunk)).collect())
}
