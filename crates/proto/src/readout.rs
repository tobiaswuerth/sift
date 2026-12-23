use sift_core::fields::FieldValue;
use sift_core::num::{at, wide};
use sift_core::wire::{Damaged, Reader, Writer};

use crate::block::{Piece, fits, read_blocks, read_listed, write_blocks};
use crate::page::{MOST_PAGES, PageToRead, read_to_read, rising, write_to_read};

pub const MOST_READOUTS: u64 = 1 << 12;
pub const MOST_READ_FIELDS: u64 = 1 << 8;
pub const MOST_READ_NAME: u64 = 1 << 10;
pub const MOST_RAW: u64 = 64 << 20;

const BODY_BLOCKS: u8 = 0;
const BODY_RAW: u8 = 1;
const BODY_REFUSED: u8 = 2;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Body {
    Blocks(Vec<Piece>),
    Raw(Vec<u8>),
    Refused(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Readout {
    pub name: String,
    pub fields: Vec<FieldValue>,
    pub body: Body,
    pub to_read: Vec<PageToRead>,
}

impl Readout {
    #[must_use]
    pub const fn of(blocks: Vec<Piece>) -> Self {
        Self { name: String::new(), fields: Vec::new(), body: Body::Blocks(blocks), to_read: Vec::new() }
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
            Body::Refused(reason) => wide(reason.len()) <= MOST_READ_NAME,
        };
        let paged = readout.to_read.len() <= at(MOST_PAGES) && rising(readout.to_read.iter().map(|page| page.number));
        named && fielded && bodied && paged
    };
    wide(readouts.len()) <= MOST_READOUTS && readouts.iter().all(within)
}

pub fn write_readouts(writer: &mut Writer, readouts: &[Readout]) {
    writer.number(wide(readouts.len()));
    for readout in readouts {
        writer.text(&readout.name);
        write_content(writer, readout);
        write_to_read(writer, &readout.to_read);
    }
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
    }
}

pub fn read_readouts(reader: &mut Reader<'_>) -> Result<Vec<Readout>, Damaged> {
    read_listed(reader, MOST_READOUTS, read_readout)
}

fn read_readout(reader: &mut Reader<'_>) -> Result<Readout, Damaged> {
    let name = reader.text()?.to_owned();
    if wide(name.len()) > MOST_READ_NAME {
        return Err(Damaged);
    }
    let fields = read_listed(reader, MOST_READ_FIELDS, read_field)?;
    let body = match reader.byte()? {
        BODY_BLOCKS => Body::Blocks(read_blocks(reader)?),
        BODY_RAW => Body::Raw(reader.bytes()?.to_vec()),
        BODY_REFUSED => Body::Refused(reader.text()?.to_owned()),
        _ => return Err(Damaged),
    };
    Ok(Readout { name, fields, body, to_read: read_to_read(reader)? })
}

fn read_field(reader: &mut Reader<'_>) -> Result<FieldValue, Damaged> {
    Ok(FieldValue { name: reader.text()?.to_owned(), value: reader.text()?.to_owned() })
}
