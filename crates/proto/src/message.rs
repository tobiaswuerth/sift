use sift_core::hash::ContentHash;
use sift_core::num::{far, wide};
use sift_core::wire::{Damaged, Reader, Writer};

use crate::block::{Piece, read_blocks, write_blocks};

pub const VERSION: u32 = 1;

const KIND_HELLO: u8 = 1;
const KIND_READY: u8 = 2;
const KIND_ENCODE: u8 = 3;
const KIND_VECTORS: u8 = 4;
const KIND_RANK: u8 = 5;
const KIND_SCORES: u8 = 6;
const KIND_FAILED: u8 = 7;
const KIND_BYE: u8 = 8;
const KIND_CONVERT: u8 = 9;
const KIND_BLOCKS: u8 = 10;

const FLAG_CLEAR: u8 = 0;
const FLAG_SET: u8 = 1;
const HASH_BYTES: usize = 32;
const FLOAT_BYTES: usize = 4;
const MOST_ROWS: u64 = 1 << 20;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Model {
    pub front: ContentHash,
    pub weights: ContentHash,
    pub width: u32,
    pub most_tokens: u32,
    pub ranks: bool,
    pub device: String,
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
    Convert { call: Ticket, name: String, bytes: Vec<u8> },
    Blocks { id: u64, blocks: Vec<Piece> },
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
            Self::Failed { id, reason } => {
                writer.byte(KIND_FAILED);
                writer.number(*id);
                writer.text(reason);
            }
            Self::Convert { call, name, bytes } => write_convert(&mut writer, *call, name, bytes),
            Self::Blocks { id, blocks } => {
                writer.byte(KIND_BLOCKS);
                writer.number(*id);
                write_blocks(&mut writer, blocks);
            }
            Self::Bye => writer.byte(KIND_BYE),
        }
        writer.finish()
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
    writer.byte(if model.ranks { FLAG_SET } else { FLAG_CLEAR });
    writer.text(&model.device);
}

fn write_convert(writer: &mut Writer, call: Ticket, name: &str, bytes: &[u8]) {
    writer.byte(KIND_CONVERT);
    write_ticket(writer, call);
    writer.text(name);
    writer.bytes(bytes);
}

fn read_message(reader: &mut Reader<'_>) -> Result<Message, Damaged> {
    match reader.byte()? {
        kind @ KIND_HELLO..=KIND_FAILED => read_model(reader, kind),
        kind @ KIND_CONVERT..=KIND_BLOCKS => read_converted(reader, kind),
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
        KIND_CONVERT => Ok(Message::Convert {
            call: call(reader)?,
            name: reader.text()?.to_owned(),
            bytes: reader.bytes()?.to_vec(),
        }),
        _ => Ok(Message::Blocks { id: reader.number()?, blocks: read_blocks(reader)? }),
    }
}

fn read_ready(reader: &mut Reader<'_>) -> Result<Message, Damaged> {
    let model = Model {
        front: hash(reader)?,
        weights: hash(reader)?,
        width: reader.small()?,
        most_tokens: reader.small()?,
        ranks: flag(reader)?,
        device: reader.text()?.to_owned(),
    };
    Ok(Message::Ready(model))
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
