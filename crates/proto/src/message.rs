use std::cmp::Reverse;
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::num::wide;
use sift_core::wire::{Damaged, Reader, Writer};

use crate::floats::{read_floats, write_floats};
use crate::inside::{InnerPlace, ReadTerms, read_place, read_terms, write_place, write_terms};
use crate::page::{DrawnPage, PagesWanted, read_page, read_request, write_page, write_request};
use crate::readout::{Readout, hash, read_part, read_readouts, short, write_part, write_readouts};
pub use crate::sent::Sent;
use crate::sent::{read_source, write_source};

pub const VERSION: u32 = 6;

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
const KIND_DRAW: u8 = 12;
const KIND_DRAWN: u8 = 13;
const KIND_UNDRAWN: u8 = 14;
const KIND_READING: u8 = 15;
const KIND_PART: u8 = 16;

const FLAG_CLEAR: u8 = 0;
const FLAG_SET: u8 = 1;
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
        self.points().filter(|point| point.area <= area).max_by_key(|point| (point.area, point.micros))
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
    Convert { call: Ticket, name: String, sent: Sent, terms: ReadTerms },
    Reading { id: u64, path: String, place: InnerPlace },
    Part { id: u64, place: InnerPlace, readout: Readout },
    Readouts { id: u64, readouts: Vec<Readout> },
    Draw { call: Ticket, name: String, sent: Sent, wanted: PagesWanted },
    Drawn { id: u64, page: DrawnPage },
    Undrawn { id: u64, number: u32, reason: String },
    Bye,
}

struct CalledFile {
    call: Ticket,
    name: String,
    sent: Sent,
}

impl Message {
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut writer = Writer::default();
        write_converting(&mut writer, self);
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
            Self::Convert { .. }
            | Self::Reading { .. }
            | Self::Part { .. }
            | Self::Readouts { .. }
            | Self::Draw { .. }
            | Self::Drawn { .. }
            | Self::Undrawn { .. } => {}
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

fn write_converting(writer: &mut Writer, message: &Message) {
    if let Message::Convert { call, name, sent, terms } = message {
        write_file(writer, KIND_CONVERT, *call, name, sent);
        write_terms(writer, terms);
    } else if let Message::Reading { id, path, place } = message {
        writer.byte(KIND_READING);
        writer.number(*id);
        writer.text(path);
        write_place(writer, place);
    } else if let Message::Part { id, place, readout } = message {
        writer.byte(KIND_PART);
        writer.number(*id);
        write_place(writer, place);
        write_part(writer, readout);
    } else if let Message::Readouts { id, readouts } = message {
        writer.byte(KIND_READOUTS);
        writer.number(*id);
        write_readouts(writer, readouts);
    } else if let Message::Draw { call, name, sent, wanted } = message {
        write_file(writer, KIND_DRAW, *call, name, sent);
        write_request(writer, wanted);
    } else if let Message::Drawn { id, page } = message {
        writer.byte(KIND_DRAWN);
        writer.number(*id);
        write_page(writer, page);
    } else if let Message::Undrawn { id, number, reason } = message {
        writer.byte(KIND_UNDRAWN);
        writer.number(*id);
        writer.number(u64::from(*number));
        writer.text(reason);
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

fn write_file(writer: &mut Writer, kind: u8, call: Ticket, name: &str, sent: &Sent) {
    writer.byte(kind);
    write_ticket(writer, call);
    writer.text(name);
    write_source(writer, sent);
}

fn read_file(reader: &mut Reader<'_>) -> Result<CalledFile, Damaged> {
    Ok(CalledFile { call: call(reader)?, name: reader.text()?.to_owned(), sent: read_source(reader)? })
}

fn read_message(reader: &mut Reader<'_>) -> Result<Message, Damaged> {
    match reader.byte()? {
        kind @ KIND_HELLO..=KIND_FAILED => read_model(reader, kind),
        kind @ KIND_CONVERT..=KIND_READOUTS => read_converted(reader, kind),
        KIND_REFUSED => Ok(Message::Refused { id: reader.number()?, reason: reader.text()?.to_owned() }),
        kind @ KIND_DRAW..=KIND_UNDRAWN => read_drawing(reader, kind),
        KIND_BYE => Ok(Message::Bye),
        KIND_READING => Ok(Message::Reading { id: reader.number()?, path: short(reader)?, place: read_place(reader)? }),
        KIND_PART => {
            Ok(Message::Part { id: reader.number()?, place: read_place(reader)?, readout: read_part(reader)? })
        }
        _ => Err(Damaged),
    }
}

fn read_model(reader: &mut Reader<'_>, kind: u8) -> Result<Message, Damaged> {
    match kind {
        KIND_HELLO => Ok(Message::Hello { version: reader.small()?, token: reader.text()?.to_owned() }),
        KIND_READY => read_ready(reader),
        KIND_ENCODE => Ok(Message::Encode { call: call(reader)?, rows: rows(reader)? }),
        KIND_VECTORS => {
            Ok(Message::Vectors { id: reader.number()?, width: reader.small()?, values: read_floats(reader)? })
        }
        KIND_RANK => Ok(Message::Rank { call: call(reader)?, pairs: rows(reader)? }),
        KIND_SCORES => Ok(Message::Scores { id: reader.number()?, values: read_floats(reader)? }),
        _ => Ok(Message::Failed { id: reader.number()?, reason: reader.text()?.to_owned() }),
    }
}

fn read_converted(reader: &mut Reader<'_>, kind: u8) -> Result<Message, Damaged> {
    match kind {
        KIND_CONVERT => {
            let CalledFile { call, name, sent } = read_file(reader)?;
            Ok(Message::Convert { call, name, sent, terms: read_terms(reader)? })
        }
        _ => Ok(Message::Readouts { id: reader.number()?, readouts: read_readouts(reader)? }),
    }
}

fn read_drawing(reader: &mut Reader<'_>, kind: u8) -> Result<Message, Damaged> {
    match kind {
        KIND_DRAW => {
            let CalledFile { call, name, sent } = read_file(reader)?;
            Ok(Message::Draw { call, name, sent, wanted: read_request(reader)? })
        }
        KIND_DRAWN => Ok(Message::Drawn { id: reader.number()?, page: read_page(reader)? }),
        _ => Ok(Message::Undrawn { id: reader.number()?, number: reader.small()?, reason: short(reader)? }),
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

fn flag(reader: &mut Reader<'_>) -> Result<bool, Damaged> {
    match reader.byte()? {
        FLAG_CLEAR => Ok(false),
        FLAG_SET => Ok(true),
        _ => Err(Damaged),
    }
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
