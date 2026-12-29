use sift_core::hash::ContentHash;
use sift_core::num::far;
use sift_core::time::Deadline;

use crate::container::{Container, Packer};
use crate::failure::Failure;
use crate::files::Io;
use crate::hashed::{HashIndex, HeadedRows, Holding};
use crate::layer::HELD_AT_ONCE;
use crate::sorting::Sorting;
use crate::spool::Spool;
use crate::table::{RowTable, Rowed, TableWriter};

pub(crate) trait Indexed: Rowed {
    const INDEX: HeadedRows;

    fn hash(&self) -> Option<&ContentHash>;
}

pub(crate) struct IndexedWriter<'a, R: Indexed> {
    rows: TableWriter<'a, R>,
    hashes: Sorting<'a>,
    hash_blocks: Spool<'a>,
}

pub(crate) struct IndexedTable<R: Indexed> {
    rows: RowTable<R>,
    hashes: HashIndex,
}

impl<'a, R: Indexed> IndexedWriter<'a, R> {
    pub(crate) fn new([rows, row_blocks, hashes, hash_blocks]: [Spool<'a>; 4]) -> Self {
        Self { rows: TableWriter::new(rows, row_blocks), hashes: Sorting::new(hashes, HELD_AT_ONCE), hash_blocks }
    }

    pub(crate) const fn entered(&self) -> u64 {
        self.rows.entered()
    }

    pub(crate) fn add(&mut self, row: &R) -> Result<(), Failure> {
        let block = self.rows.block();
        self.rows.add(row)?;
        row.hash().map_or(Ok(()), |hash| self.hashes.add(Holding { content: *hash, ordinal: block }))
    }

    pub(crate) fn pour(self, packer: &mut Packer, deadline: Deadline) -> Result<(), Failure> {
        self.rows.pour(packer, deadline)?;
        self.hashes.index(packer, self.hash_blocks, &R::INDEX, deadline)
    }
}

impl<R: Indexed> IndexedTable<R> {
    pub(crate) fn open(io: Io<'_>, container: &Container) -> Result<Self, Failure> {
        Ok(Self { rows: RowTable::open(io, container)?, hashes: HashIndex::open(io, container, &R::INDEX)? })
    }

    pub(crate) const fn rows(&self) -> &RowTable<R> {
        &self.rows
    }

    fn named(&self, io: Io<'_>, container: &Container, block: u64, hash: &ContentHash) -> Result<Vec<R>, Failure> {
        let rows = self.rows.block(io, container, far(block))?.unwrap_or_default();
        let named: Vec<R> = rows.into_iter().filter(|row| row.hash() == Some(hash)).collect();
        if named.is_empty() { Err(container.damaged()) } else { Ok(named) }
    }

    pub(crate) fn any(
        &self,
        io: Io<'_>,
        container: &Container,
        hash: &ContentHash,
        wanted: &mut dyn FnMut(R) -> Result<bool, Failure>,
    ) -> Result<bool, Failure> {
        any(self.hashes.holding(hash), |head| {
            let mut blocks = self.hashes.matching(io, container, head, hash)?;
            blocks.dedup();
            any(blocks, |block| any(self.named(io, container, block, hash)?, &mut *wanted))
        })
    }
}

pub(crate) fn any<T>(
    items: impl IntoIterator<Item = T>,
    mut wanted: impl FnMut(T) -> Result<bool, Failure>,
) -> Result<bool, Failure> {
    for item in items {
        if wanted(item)? {
            return Ok(true);
        }
    }
    Ok(false)
}
