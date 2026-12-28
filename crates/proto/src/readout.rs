use sift_core::fields::FieldValue;
use sift_core::hash::ContentHash;
use sift_core::num::wide;
use sift_core::page::PageToRead;
use sift_core::wire::{Damaged, Reader, Writer};

use crate::block::{MOST_BLOCKS, MOST_MESSAGE, Piece, fits, read_blocks, read_listed, weight, write_blocks};
use crate::page::{MOST_VIEWS, read_to_read, rising, write_to_read};

pub const MOST_READOUTS: u64 = 1 << 12;
pub const MOST_READ_FIELDS: u64 = 1 << 8;
pub const MOST_READ_NAME: u64 = 1 << 10;
pub const MOST_RAW: u64 = 64 << 20;

const HEAD_ROOM: u64 = 32;
const READOUT_ROOM: u64 = 64;
const FIELD_ROOM: u64 = 24;
const PAGE_ROOM: u64 = 16;
const HASH_BYTES: usize = 32;
const BODY_BLOCKS: u8 = 0;
const BODY_RAW: u8 = 1;
const BODY_REFUSED: u8 = 2;
const BODY_UNREAD: u8 = 3;
const NO_SOURCE: u8 = 0;
const OWN_SOURCE: u8 = 1;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Body {
    Blocks(Vec<Piece>),
    Raw(Vec<u8>),
    Refused(String),
    Unread(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Readout {
    pub name: String,
    pub fields: Vec<FieldValue>,
    pub body: Body,
    pub to_read: Vec<PageToRead>,
    pub source: Option<ContentHash>,
}

impl Readout {
    #[must_use]
    pub const fn of(blocks: Vec<Piece>) -> Self {
        Self { name: String::new(), fields: Vec::new(), body: Body::Blocks(blocks), to_read: Vec::new(), source: None }
    }

    #[must_use]
    pub fn whole(blocks: Vec<Piece>) -> Vec<Self> {
        vec![Self::of(blocks)]
    }
}

#[must_use]
pub fn sound(readouts: &[Readout]) -> bool {
    let within = |readout: &Readout| {
        let named = wide(readout.name.len()) <= MOST_READ_NAME && wide(readout.fields.len()) <= MOST_READ_FIELDS;
        let fielded =
            readout.fields.iter().all(|field| wide(field.name.len().max(field.value.len())) <= MOST_READ_NAME);
        let bodied = match &readout.body {
            Body::Blocks(blocks) => fits(blocks),
            Body::Raw(bytes) => wide(bytes.len()) <= MOST_RAW,
            Body::Refused(reason) | Body::Unread(reason) => wide(reason.len()) <= MOST_READ_NAME,
        };
        let paged = wide(readout.to_read.len()) <= MOST_VIEWS && rising(readout.to_read.iter().map(|page| page.view));
        named && fielded && bodied && paged
    };
    wide(readouts.len()) <= MOST_READOUTS && readouts.iter().all(within) && sendable(readouts)
}

#[derive(Default)]
struct Totals {
    pieces: u64,
    pages: u64,
}

impl Totals {
    fn takes(&mut self, readout: &Readout) -> bool {
        let pieces = match &readout.body {
            Body::Blocks(blocks) => wide(blocks.len()),
            Body::Raw(_) | Body::Refused(_) | Body::Unread(_) => 0,
        };
        self.pieces = self.pieces.saturating_add(pieces);
        self.pages = self.pages.saturating_add(wide(readout.to_read.len()));
        self.pieces <= MOST_BLOCKS && self.pages <= MOST_VIEWS
    }
}

fn sendable(readouts: &[Readout]) -> bool {
    let mut tally = Totals::default();
    let weighed = |readout: &Readout| {
        let fields = readout.fields.iter().map(|field| wide(field.name.len().saturating_add(field.value.len())));
        let body = match &readout.body {
            Body::Blocks(blocks) => weight(blocks),
            Body::Raw(bytes) => wide(bytes.len()),
            Body::Refused(reason) | Body::Unread(reason) => wide(reason.len()),
        };
        let rooms = FIELD_ROOM
            .saturating_mul(wide(readout.fields.len()))
            .saturating_add(PAGE_ROOM.saturating_mul(wide(readout.to_read.len())))
            .saturating_add(READOUT_ROOM);
        fields.fold(rooms, u64::saturating_add).saturating_add(wide(readout.name.len())).saturating_add(body)
    };
    readouts.iter().all(|readout| tally.takes(readout))
        && readouts.iter().map(weighed).fold(HEAD_ROOM, u64::saturating_add) <= MOST_MESSAGE
}

pub fn write_readouts(writer: &mut Writer, readouts: &[Readout]) {
    writer.number(wide(readouts.len()));
    for readout in readouts {
        write_part(writer, readout);
    }
}

pub(crate) fn write_part(writer: &mut Writer, readout: &Readout) {
    writer.text(&readout.name);
    write_content(writer, readout);
    write_to_read(writer, &readout.to_read);
}

pub(crate) fn read_part(reader: &mut Reader<'_>) -> Result<Readout, Damaged> {
    let readout = read_readout(reader)?;
    if Totals::default().takes(&readout) { Ok(readout) } else { Err(Damaged) }
}

pub fn write_content(writer: &mut Writer, readout: &Readout) {
    writer.number(wide(readout.fields.len()));
    for field in &readout.fields {
        writer.text(&field.name);
        writer.text(&field.value);
    }
    match &readout.body {
        Body::Blocks(blocks) => {
            writer.byte(BODY_BLOCKS);
            write_blocks(writer, blocks);
        }
        Body::Raw(bytes) => {
            writer.byte(BODY_RAW);
            writer.bytes(bytes);
        }
        Body::Refused(reason) => {
            writer.byte(BODY_REFUSED);
            writer.text(reason);
        }
        Body::Unread(reason) => {
            writer.byte(BODY_UNREAD);
            writer.text(reason);
        }
    }
    let Some(source) = &readout.source else { return writer.byte(NO_SOURCE) };
    writer.byte(OWN_SOURCE);
    writer.raw(source.bytes());
}

pub fn read_readouts(reader: &mut Reader<'_>) -> Result<Vec<Readout>, Damaged> {
    let count = reader.number()?;
    if count > MOST_READOUTS {
        return Err(Damaged);
    }
    let mut tally = Totals::default();
    let mut counted = |readout: Readout| if tally.takes(&readout) { Ok(readout) } else { Err(Damaged) };
    (0..count).map(|_| read_readout(reader).and_then(&mut counted)).collect()
}

fn read_readout(reader: &mut Reader<'_>) -> Result<Readout, Damaged> {
    let name = short(reader)?;
    let fields = read_listed(reader, MOST_READ_FIELDS, read_field)?;
    let body = match reader.byte()? {
        BODY_BLOCKS => Body::Blocks(read_blocks(reader)?),
        BODY_RAW => Body::Raw(raw(reader)?),
        BODY_REFUSED => Body::Refused(short(reader)?),
        BODY_UNREAD => Body::Unread(short(reader)?),
        _ => return Err(Damaged),
    };
    let source = read_own(reader)?;
    Ok(Readout { name, fields, body, to_read: read_to_read(reader)?, source })
}

fn read_own(reader: &mut Reader<'_>) -> Result<Option<ContentHash>, Damaged> {
    match reader.byte()? {
        NO_SOURCE => Ok(None),
        OWN_SOURCE => hash(reader).map(Some),
        _ => Err(Damaged),
    }
}

fn read_field(reader: &mut Reader<'_>) -> Result<FieldValue, Damaged> {
    Ok(FieldValue { name: short(reader)?, value: short(reader)? })
}

fn raw(reader: &mut Reader<'_>) -> Result<Vec<u8>, Damaged> {
    let bytes = reader.bytes()?;
    if wide(bytes.len()) > MOST_RAW {
        return Err(Damaged);
    }
    Ok(bytes.to_vec())
}

pub(crate) fn hash(reader: &mut Reader<'_>) -> Result<ContentHash, Damaged> {
    reader.raw(HASH_BYTES)?.first_chunk::<HASH_BYTES>().map(|bytes| ContentHash::from_bytes(*bytes)).ok_or(Damaged)
}

pub(crate) fn brief(text: &str) -> &str {
    let most = usize::try_from(MOST_READ_NAME).unwrap_or(usize::MAX).min(text.len());
    let cut = (0..=most).rev().find(|at| text.is_char_boundary(*at)).unwrap_or(0);
    text.get(..cut).unwrap_or_default()
}

pub(crate) fn short(reader: &mut Reader<'_>) -> Result<String, Damaged> {
    let text = reader.text()?;
    if wide(text.len()) > MOST_READ_NAME {
        return Err(Damaged);
    }
    Ok(text.to_owned())
}
