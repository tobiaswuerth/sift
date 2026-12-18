use sift_core::hash::ContentHash;
use sift_core::num::{far, wide};
use sift_core::wire::{Damaged, Reader, Writer};

pub const VERSION: u32 = 1;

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
    Bye,
}

impl Message {
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut writer = Writer::default();
        match self {
            Self::Hello { version, token } => {
                writer.byte(1);
                writer.number(u64::from(*version));
                writer.text(token);
            }
            Self::Ready(model) => {
                writer.byte(2);
                writer.raw(model.front.bytes());
                writer.raw(model.weights.bytes());
                writer.number(u64::from(model.width));
                writer.number(u64::from(model.most_tokens));
                writer.byte(u8::from(model.ranks));
                writer.text(&model.device);
            }
            Self::Encode { call, rows } => write_call(&mut writer, 3, *call, rows),
            Self::Vectors { id, width, values } => {
                writer.byte(4);
                writer.number(*id);
                writer.number(u64::from(*width));
                floats(&mut writer, values);
            }
            Self::Rank { call, pairs } => write_call(&mut writer, 5, *call, pairs),
            Self::Scores { id, values } => {
                writer.byte(6);
                writer.number(*id);
                floats(&mut writer, values);
            }
            Self::Failed { id, reason } => {
                writer.byte(7);
                writer.number(*id);
                writer.text(reason);
            }
            Self::Bye => writer.byte(8),
        }
        writer.finish()
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, Damaged> {
        let mut reader = Reader::new(bytes);
        let message = match reader.byte()? {
            1 => Self::Hello { version: reader.small()?, token: reader.text()?.to_owned() },
            2 => Self::Ready(Model {
                front: hash(&mut reader)?,
                weights: hash(&mut reader)?,
                width: reader.small()?,
                most_tokens: reader.small()?,
                ranks: flag(&mut reader)?,
                device: reader.text()?.to_owned(),
            }),
            3 => Self::Encode { call: call(&mut reader)?, rows: rows(&mut reader)? },
            4 => Self::Vectors { id: reader.number()?, width: reader.small()?, values: values(&mut reader)? },
            5 => Self::Rank { call: call(&mut reader)?, pairs: rows(&mut reader)? },
            6 => Self::Scores { id: reader.number()?, values: values(&mut reader)? },
            7 => Self::Failed { id: reader.number()?, reason: reader.text()?.to_owned() },
            8 => Self::Bye,
            _ => return Err(Damaged),
        };
        if reader.is_empty() { Ok(message) } else { Err(Damaged) }
    }
}

fn write_call(writer: &mut Writer, kind: u8, call: Ticket, rows: &[Vec<u32>]) {
    writer.byte(kind);
    writer.number(call.id);
    writer.byte(u8::from(call.urgent));
    writer.number(u64::from(call.budget_ms));
    writer.number(wide(rows.len()));
    for row in rows {
        writer.number(wide(row.len()));
        for token in row {
            writer.number(u64::from(*token));
        }
    }
}

fn floats(writer: &mut Writer, values: &[f32]) {
    writer.number(wide(values.len()));
    let bytes: Vec<u8> = values.iter().flat_map(|value| value.to_le_bytes()).collect();
    writer.raw(&bytes);
}

fn flag(reader: &mut Reader<'_>) -> Result<bool, Damaged> {
    match reader.byte()? {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(Damaged),
    }
}

fn hash(reader: &mut Reader<'_>) -> Result<ContentHash, Damaged> {
    <[u8; 32]>::try_from(reader.raw(32)?).map(ContentHash::from_bytes).map_err(|_| Damaged)
}

fn call(reader: &mut Reader<'_>) -> Result<Ticket, Damaged> {
    Ok(Ticket { id: reader.number()?, urgent: flag(reader)?, budget_ms: reader.small()? })
}

fn rows(reader: &mut Reader<'_>) -> Result<Vec<Vec<u32>>, Damaged> {
    let mut rows = Vec::new();
    for _ in 0..reader.number()? {
        let length = reader.number()?;
        rows.push((0..length).map(|_| reader.small()).collect::<Result<Vec<u32>, Damaged>>()?);
    }
    Ok(rows)
}

fn values(reader: &mut Reader<'_>) -> Result<Vec<f32>, Damaged> {
    let count = far(reader.number()?);
    let bytes = reader.raw(count.checked_mul(4).ok_or(Damaged)?)?;
    Ok(bytes.as_chunks::<4>().0.iter().map(|chunk| f32::from_le_bytes(*chunk)).collect())
}
