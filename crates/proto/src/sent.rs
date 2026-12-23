use sift_core::num::wide;
use sift_core::wire::{Damaged, Reader, Writer};

use crate::block::read_listed;
use crate::readout::short;

pub const MOST_SKIPPED: u64 = 8;

const SENT_BYTES: u8 = 0;
const SENT_PATH: u8 = 1;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sent {
    Bytes(Vec<u8>),
    Path { path: String, size: u64 },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkippedFile {
    pub path: String,
    pub reason: String,
}

pub(crate) fn write_source(writer: &mut Writer, sent: &Sent) {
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

pub(crate) fn read_source(reader: &mut Reader<'_>) -> Result<Sent, Damaged> {
    match reader.byte()? {
        SENT_BYTES => Ok(Sent::Bytes(reader.bytes()?.to_vec())),
        SENT_PATH => Ok(Sent::Path { path: reader.text()?.to_owned(), size: reader.number()? }),
        _ => Err(Damaged),
    }
}

pub(crate) fn write_skips(writer: &mut Writer, skipped: &[SkippedFile]) {
    writer.number(wide(skipped.len()));
    for file in skipped {
        writer.text(&file.path);
        writer.text(&file.reason);
    }
}

pub(crate) fn read_skips(reader: &mut Reader<'_>) -> Result<Vec<SkippedFile>, Damaged> {
    read_listed(reader, MOST_SKIPPED, |reader| Ok(SkippedFile { path: short(reader)?, reason: short(reader)? }))
}
