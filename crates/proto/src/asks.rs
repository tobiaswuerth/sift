use sift_core::hash::ContentHash;
use sift_core::num::wide;
use sift_core::wire::{Damaged, Reader, Writer, flag};

use crate::block::read_listed;
use crate::calls::{ModelCall, read_call, write_call};
use crate::readout::hash;
use crate::wired::TalkMessage;
use crate::worker::{MOST_PATH, ModelKind};

pub const MOST_TOKEN: usize = 1 << 10;
pub const MOST_SOUGHT: u64 = 16;

const ASK_JOIN: u8 = 1;
const ASK_USES: u8 = 2;
const ASK_WAITS: u8 = 3;
const ASK_WORKS: u8 = 4;
const ASK_SOUGHT: u8 = 5;
const ASK_CALL: u8 = 6;
const ASK_WITHDRAW: u8 = 7;
const ASK_STATUS: u8 = 8;
const ASK_BYE: u8 = 9;
const ASK_END: u8 = 10;
const ASK_RENEW: u8 = 11;
const ASK_CLOSE: u8 = 12;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackageAt {
    pub hash: ContentHash,
    pub kind: ModelKind,
    pub folder: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WorkWaits {
    pub model: u32,
    pub units: u64,
    pub worth: f64,
    pub head: f64,
    pub waited_ms: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum EngineAsk {
    Join { version: u32, token: String, engine: String },
    Uses { model: u32, package: PackageAt, beside: Option<PackageAt> },
    Waits(WorkWaits),
    Works { busy: bool },
    Sought { models: Vec<u32> },
    Call(ModelCall),
    Withdraw { id: u64 },
    Renew { model: u32 },
    Status,
    Bye,
    End,
    Close { token: String },
}

fn named(reader: &mut Reader<'_>, most: usize) -> Result<String, Damaged> {
    let text = reader.text()?;
    if text.len() > most { Err(Damaged) } else { Ok(text.to_owned()) }
}

fn real(reader: &mut Reader<'_>) -> Result<f64, Damaged> {
    let value = f64::from_bits(reader.long()?);
    if value.is_finite() && value >= 0.0 { Ok(value) } else { Err(Damaged) }
}

fn write_package(writer: &mut Writer, package: &PackageAt) {
    writer.raw(package.hash.bytes());
    writer.byte(package.kind.tag());
    writer.text(&package.folder);
}

fn read_package(reader: &mut Reader<'_>) -> Result<PackageAt, Damaged> {
    let (hash, kind) = (hash(reader)?, ModelKind::of(reader.byte()?)?);
    Ok(PackageAt { hash, kind, folder: named(reader, MOST_PATH)? })
}

fn write_beside(writer: &mut Writer, beside: Option<&PackageAt>) {
    writer.byte(u8::from(beside.is_some()));
    if let Some(companion) = beside {
        write_package(writer, companion);
    }
}

fn read_beside(reader: &mut Reader<'_>) -> Result<Option<PackageAt>, Damaged> {
    if flag(reader)? { read_package(reader).map(Some) } else { Ok(None) }
}

fn write_models(writer: &mut Writer, models: &[u32]) {
    writer.number(wide(models.len()));
    for model in models {
        writer.number(u64::from(*model));
    }
}

fn write_working(writer: &mut Writer, ask: &EngineAsk) {
    match ask {
        EngineAsk::Join { version, token, engine } => {
            writer.byte(ASK_JOIN);
            writer.number(u64::from(*version));
            writer.text(token);
            writer.text(engine);
        }
        EngineAsk::Uses { model, package, beside } => {
            writer.byte(ASK_USES);
            writer.number(u64::from(*model));
            write_package(writer, package);
            write_beside(writer, beside.as_ref());
        }
        EngineAsk::Waits(waits) => {
            writer.byte(ASK_WAITS);
            writer.number(u64::from(waits.model));
            writer.number(waits.units);
            writer.long(waits.worth.to_bits());
            writer.long(waits.head.to_bits());
            writer.number(waits.waited_ms);
        }
        EngineAsk::Works { busy } => {
            writer.byte(ASK_WORKS);
            writer.byte(u8::from(*busy));
        }
        EngineAsk::Sought { models } => {
            writer.byte(ASK_SOUGHT);
            write_models(writer, models);
        }
        EngineAsk::Call(call) => {
            writer.byte(ASK_CALL);
            write_call(writer, call);
        }
        EngineAsk::Withdraw { id } => {
            writer.byte(ASK_WITHDRAW);
            writer.number(*id);
        }
        EngineAsk::Renew { model } => {
            writer.byte(ASK_RENEW);
            writer.number(u64::from(*model));
        }
        EngineAsk::Status | EngineAsk::Bye | EngineAsk::End | EngineAsk::Close { .. } => {}
    }
}

fn write_closing(writer: &mut Writer, ask: &EngineAsk) {
    match ask {
        EngineAsk::Status => writer.byte(ASK_STATUS),
        EngineAsk::Bye => writer.byte(ASK_BYE),
        EngineAsk::End => writer.byte(ASK_END),
        EngineAsk::Close { token } => {
            writer.byte(ASK_CLOSE);
            writer.text(token);
        }
        EngineAsk::Join { .. }
        | EngineAsk::Uses { .. }
        | EngineAsk::Waits(_)
        | EngineAsk::Works { .. }
        | EngineAsk::Sought { .. }
        | EngineAsk::Call(_)
        | EngineAsk::Withdraw { .. }
        | EngineAsk::Renew { .. } => {}
    }
}

fn read_waits(reader: &mut Reader<'_>) -> Result<WorkWaits, Damaged> {
    Ok(WorkWaits {
        model: reader.small()?,
        units: reader.number()?,
        worth: real(reader)?,
        head: real(reader)?,
        waited_ms: reader.number()?,
    })
}

fn read_ask(reader: &mut Reader<'_>) -> Result<EngineAsk, Damaged> {
    Ok(match reader.byte()? {
        ASK_JOIN => EngineAsk::Join {
            version: reader.small()?,
            token: named(reader, MOST_TOKEN)?,
            engine: named(reader, MOST_TOKEN)?,
        },
        ASK_USES => {
            EngineAsk::Uses { model: reader.small()?, package: read_package(reader)?, beside: read_beside(reader)? }
        }
        ASK_WAITS => EngineAsk::Waits(read_waits(reader)?),
        ASK_WORKS => EngineAsk::Works { busy: flag(reader)? },
        ASK_SOUGHT => EngineAsk::Sought { models: read_listed(reader, MOST_SOUGHT, Reader::small)? },
        ASK_CALL => EngineAsk::Call(read_call(reader)?),
        ASK_WITHDRAW => EngineAsk::Withdraw { id: reader.number()? },
        ASK_RENEW => EngineAsk::Renew { model: reader.small()? },
        closing => return read_closing(closing, reader),
    })
}

fn read_closing(tag: u8, reader: &mut Reader<'_>) -> Result<EngineAsk, Damaged> {
    match tag {
        ASK_STATUS => Ok(EngineAsk::Status),
        ASK_BYE => Ok(EngineAsk::Bye),
        ASK_END => Ok(EngineAsk::End),
        ASK_CLOSE => Ok(EngineAsk::Close { token: named(reader, MOST_TOKEN)? }),
        _ => Err(Damaged),
    }
}

impl TalkMessage for EngineAsk {
    fn write(&self, writer: &mut Writer) {
        write_working(writer, self);
        write_closing(writer, self);
    }

    fn read(reader: &mut Reader<'_>) -> Result<Self, Damaged> {
        read_ask(reader)
    }
}
