use std::ops::Range;

use sift_core::time::Deadline;
use sift_core::wire::{Damaged, Reader, Writer};

use crate::container::{Container, Packer};
use crate::failure::Failure;
use crate::files::Io;
use crate::section::{FINE, Grain};
use crate::spool::Spool;
use crate::stack::Sortable;

pub(crate) trait Rowed: Sortable + Sized {
    const ROWS: &'static str;
    const HEADS: &'static str;

    fn write_key(key: &Self::Key, writer: &mut Writer);

    fn read_key(reader: &mut Reader<'_>) -> Result<Self::Key, Damaged>;

    fn write_rest(&self, writer: &mut Writer);

    fn read_rest(key: Self::Key, reader: &mut Reader<'_>) -> Result<Self, Damaged>;
}

pub(crate) struct TableWriter<'a> {
    rows: Spool<'a>,
    heads: Spool<'a>,
    block: Writer,
    entered: u64,
    closed: u64,
}

impl<'a> TableWriter<'a> {
    pub(crate) fn new(rows: Spool<'a>, heads: Spool<'a>) -> Self {
        Self { rows, heads, block: Writer::default(), entered: 0, closed: 0 }
    }

    pub(crate) const fn entered(&self) -> u64 {
        self.entered
    }

    pub(crate) const fn block(&self) -> u64 {
        self.closed
    }

    pub(crate) fn add<R: Rowed>(&mut self, row: &R) -> Result<(), Failure> {
        if self.block.written() == 0 {
            let mut head = Writer::default();
            R::write_key(row.key(), &mut head);
            self.heads.append(&head.finish())?;
        }
        R::write_key(row.key(), &mut self.block);
        row.write_rest(&mut self.block);
        self.entered = self.entered.saturating_add(1);
        if self.block.written() < FINE { Ok(()) } else { self.close_block() }
    }

    fn close_block(&mut self) -> Result<(), Failure> {
        self.closed = self.closed.saturating_add(1);
        let mut length = Writer::default();
        length.number(self.block.written());
        self.heads.append(&length.finish())?;
        self.rows.append(&std::mem::take(&mut self.block).finish())
    }

    pub(crate) fn pour<R: Rowed>(mut self, packer: &mut Packer, deadline: Deadline) -> Result<(), Failure> {
        if self.block.written() > 0 {
            self.close_block()?;
        }
        packer.section_in(R::ROWS, Grain::Fine)?;
        self.rows.pour(packer, deadline)?;
        packer.section(R::HEADS)?;
        self.heads.pour(packer, deadline)
    }
}

struct KeyBlock<K> {
    first: K,
    range: Range<u64>,
}

pub(crate) struct RowTable<R: Sortable> {
    blocks: Vec<KeyBlock<R::Key>>,
}

impl<R: Rowed> RowTable<R> {
    pub(crate) fn open(io: Io<'_>, container: &Container) -> Result<Self, Failure> {
        let heads = container.whole(io, R::HEADS)?;
        key_blocks::<R>(&heads, container.length(R::ROWS))
            .map(|blocks| Self { blocks })
            .map_err(|Damaged| container.damaged())
    }

    pub(crate) fn before(&self, key: &R::Key) -> usize {
        self.blocks.partition_point(|block| block.first <= *key).saturating_sub(1)
    }

    pub(crate) fn block(&self, io: Io<'_>, container: &Container, number: usize) -> Result<Option<Vec<R>>, Failure> {
        let Some(block) = self.blocks.get(number) else { return Ok(None) };
        let bytes = container.read(io, R::ROWS, block.range.clone())?;
        rows(&bytes, &block.first).map(Some).map_err(|Damaged| container.damaged())
    }

    pub(crate) fn find(&self, io: Io<'_>, container: &Container, key: &R::Key) -> Result<Option<R>, Failure> {
        let rows = self.block(io, container, self.before(key))?;
        Ok(rows.into_iter().flatten().find(|row| row.key() == key))
    }
}

fn rows<R: Rowed>(bytes: &[u8], first: &R::Key) -> Result<Vec<R>, Damaged> {
    let mut reader = Reader::new(bytes);
    let mut rows: Vec<R> = Vec::new();
    while !reader.is_empty() {
        let key = R::read_key(&mut reader)?;
        if !rows.last().map_or(key == *first, |before| *before.key() < key) {
            return Err(Damaged);
        }
        rows.push(R::read_rest(key, &mut reader)?);
    }
    Ok(rows)
}

fn key_blocks<R: Rowed>(heads: &[u8], rows_end: u64) -> Result<Vec<KeyBlock<R::Key>>, Damaged> {
    let mut reader = Reader::new(heads);
    let mut blocks: Vec<KeyBlock<R::Key>> = Vec::new();
    let mut start = 0_u64;
    while !reader.is_empty() {
        let first = R::read_key(&mut reader)?;
        if blocks.last().is_some_and(|before| before.first >= first) {
            return Err(Damaged);
        }
        let end = start.checked_add(reader.number()?).ok_or(Damaged)?;
        blocks.push(KeyBlock { first, range: start..end });
        start = end;
    }
    if start == rows_end { Ok(blocks) } else { Err(Damaged) }
}
