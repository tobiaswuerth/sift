use std::ops::Range;
use std::sync::Arc;

use sift_core::num::{at, wide};
use sift_core::rows::RowSet;
use sift_store::container::{Imprint, Packer};
use sift_store::failure::Failure;
use sift_store::files::Io;

use crate::blanks::{note, pour};
use crate::clustered::clusterable;
use crate::collection::Collection;
use crate::stream::{self, Allowance, Pouring, Sink};
use crate::vectors::{Clustering, Extent, Vectors, head, stride};

const CARRY_STEP: u32 = 1 << 13;
const UNCOVERED: &str = "the vectors of the segments to merge do not cover their rows";

#[derive(Clone, Copy)]
enum Column {
    Bits,
    Codes,
}

impl Column {
    const fn tag(self) -> &'static str {
        match self {
            Self::Bits => "bits",
            Self::Codes => "codes",
        }
    }

    fn size(self, width: u32) -> usize {
        match self {
            Self::Bits => stride(width),
            Self::Codes => at(width),
        }
    }

    fn read(self, vectors: &Vectors, io: Io<'_>, rows: Range<u32>) -> Result<Vec<u8>, Failure> {
        match self {
            Self::Bits => vectors.bits(io, rows),
            Self::Codes => vectors.codes(io, rows),
        }
    }
}

pub(crate) struct Lot<'a> {
    pub(crate) files: Vec<&'a Arc<Vectors>>,
    pub(crate) alive: Box<dyn Fn(u32) -> bool + 'a>,
}

pub(crate) struct Haul<'a> {
    pub(crate) collection: &'a Collection,
    pub(crate) io: Io<'a>,
    pub(crate) lots: Vec<Lot<'a>>,
    pub(crate) alive: u32,
}

impl Haul<'_> {
    pub(crate) fn vectors(&self, name: &str, span: Extent) -> Result<Imprint, Failure> {
        let whole = span.first == 0 && span.rows == self.alive && clusterable(span.rows);
        let imprint = if whole { self.clustered(name, span)? } else { self.plain(name, span)? };
        self.collection.files().promote(name)?;
        Ok(imprint)
    }

    fn plain(&self, name: &str, span: Extent) -> Result<Imprint, Failure> {
        let mut packer = Packer::begin(self.collection.files().draft(name)?, "head")?;
        packer.write(&head(span, Clustering::default()))?;
        packer.section(Column::Bits.tag())?;
        self.pour(Column::Bits, &mut |row| packer.write(row))?;
        self.ensure(name, span, Column::Bits, packer.written())?;
        packer.section(Column::Codes.tag())?;
        let (mut row, mut blanks) = (0_u32, RowSet::empty(span.rows));
        self.pour(Column::Codes, &mut |code| {
            note(&mut blanks, row, code);
            row = row.saturating_add(1);
            packer.write(code)
        })?;
        self.ensure(name, span, Column::Codes, packer.written())?;
        pour(&mut packer, &blanks)?;
        packer.finish()
    }

    fn clustered(&self, name: &str, span: Extent) -> Result<Imprint, Failure> {
        let pouring = Pouring { collection: self.collection, io: self.io, name, span, allowance: Allowance::default() };
        let poured = stream::write(&pouring, &|sink| self.pour(Column::Codes, sink))?;
        self.ensure(name, span, Column::Codes, poured.codes)?;
        Ok(poured.imprint)
    }

    fn ensure(&self, name: &str, span: Extent, column: Column, written: u64) -> Result<(), Failure> {
        if written == u64::from(span.rows).saturating_mul(wide(column.size(span.width))) {
            return Ok(());
        }
        Err(Failure::Refused { path: self.collection.folder().join(name), reason: UNCOVERED.to_owned() })
    }

    fn pour(&self, column: Column, sink: &mut Sink<'_>) -> Result<(), Failure> {
        for lot in &self.lots {
            for vectors in &lot.files {
                carry(self.io, sink, vectors, lot, column)?;
            }
        }
        Ok(())
    }
}

fn carry(io: Io<'_>, sink: &mut Sink<'_>, vectors: &Vectors, lot: &Lot<'_>, column: Column) -> Result<(), Failure> {
    let size = column.size(vectors.width()).max(1);
    for from in (0..vectors.rows()).step_by(at(CARRY_STEP)) {
        let bytes = column.read(vectors, io, from..vectors.rows().min(from.saturating_add(CARRY_STEP)))?;
        let rows = (from..).zip(bytes.chunks(size));
        for (_, row) in rows.filter(|(local, _)| (lot.alive)(vectors.first().saturating_add(*local))) {
            sink(row)?;
        }
    }
    Ok(())
}
