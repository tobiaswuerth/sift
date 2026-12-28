use sift_core::wire::{Damaged, Reader, Writer, flag};

use crate::inside::{InnerPlace, ReadTerms, read_place, read_terms, write_place, write_terms};
use crate::page::{DrawnPage, PagesWanted, read_page, read_request, write_page, write_request};
use crate::readout::{Readout, read_part, read_readouts, short, write_part, write_readouts};
pub use crate::sent::Sent;
use crate::sent::{read_source, write_source};
use crate::wired::Wired;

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ticket {
    pub id: u64,
    pub urgent: bool,
    pub budget_ms: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Message {
    Failed { id: u64, reason: String },
    Refused { id: u64, reason: String },
    Convert { call: Ticket, name: String, sent: Sent, terms: ReadTerms },
    Reading { id: u64, path: String, place: InnerPlace },
    Part { id: u64, place: InnerPlace, readout: Readout },
    Readouts { id: u64, readouts: Vec<Readout> },
    Draw { call: Ticket, name: String, sent: Sent, wanted: PagesWanted },
    Drawn { id: u64, page: DrawnPage },
    Undrawn { id: u64, number: u32, part: u32, reason: String },
    Bye,
}

struct CalledFile {
    call: Ticket,
    name: String,
    sent: Sent,
}

impl Wired for Message {
    fn encode(&self) -> Vec<u8> {
        let mut writer = Writer::default();
        write_converting(&mut writer, self);
        match self {
            Self::Failed { id, reason } | Self::Refused { id, reason } => {
                writer.byte(if matches!(self, Self::Refused { .. }) { KIND_REFUSED } else { KIND_FAILED });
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

    fn decode(bytes: &[u8]) -> Result<Self, Damaged> {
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
    } else if let Message::Undrawn { id, number, part, reason } = message {
        writer.byte(KIND_UNDRAWN);
        writer.number(*id);
        writer.number(u64::from(*number));
        writer.number(u64::from(*part));
        writer.text(reason);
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
        KIND_FAILED => Ok(Message::Failed { id: reader.number()?, reason: reader.text()?.to_owned() }),
        KIND_REFUSED => Ok(Message::Refused { id: reader.number()?, reason: reader.text()?.to_owned() }),
        kind @ KIND_CONVERT..=KIND_READOUTS => read_converted(reader, kind),
        kind @ KIND_DRAW..=KIND_UNDRAWN => read_drawing(reader, kind),
        KIND_BYE => Ok(Message::Bye),
        KIND_READING => Ok(Message::Reading { id: reader.number()?, path: short(reader)?, place: read_place(reader)? }),
        KIND_PART => {
            Ok(Message::Part { id: reader.number()?, place: read_place(reader)?, readout: read_part(reader)? })
        }
        _ => Err(Damaged),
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
        _ => Ok(Message::Undrawn {
            id: reader.number()?,
            number: reader.small()?,
            part: reader.small()?,
            reason: short(reader)?,
        }),
    }
}

fn write_ticket(writer: &mut Writer, call: Ticket) {
    writer.number(call.id);
    writer.byte(u8::from(call.urgent));
    writer.number(u64::from(call.budget_ms));
}

fn call(reader: &mut Reader<'_>) -> Result<Ticket, Damaged> {
    Ok(Ticket { id: reader.number()?, urgent: flag(reader)?, budget_ms: reader.small()? })
}
