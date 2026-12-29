use std::ops::Range;
use std::sync::Arc;

use sift_core::hash::ContentHash;
use sift_core::time::Deadline;
use sift_core::wire::{Damaged, Reader, Writer};

use crate::container::{Container, Packer};
use crate::failure::Failure;
use crate::files::Io;
use crate::hashed::HeadedRows;
use crate::manifest::read_hash;
use crate::section::{FINE, Grain};
use crate::spool::Spool;
use crate::stack::{Sortable, Stacked, Strand, merge_newest};

const OUT_OF_ORDER: &str = "a row was written out of order, so no reader would take the file: report this fault";

pub(crate) trait KeyCoded: Sized {
    fn write_key(&self, writer: &mut Writer);

    fn read_key(reader: &mut Reader<'_>) -> Result<Self, Damaged>;
}

impl KeyCoded for ContentHash {
    fn write_key(&self, writer: &mut Writer) {
        writer.raw(self.bytes());
    }

    fn read_key(reader: &mut Reader<'_>) -> Result<Self, Damaged> {
        read_hash(reader)
    }
}

impl KeyCoded for String {
    fn write_key(&self, writer: &mut Writer) {
        writer.text(self);
    }

    fn read_key(reader: &mut Reader<'_>) -> Result<Self, Damaged> {
        reader.text().map(str::to_owned)
    }
}

pub(crate) trait Rowed: Sortable<Key: KeyCoded> + Sized {
    const SECTIONS: HeadedRows;

    fn write_rest(&self, writer: &mut Writer);

    fn read_rest(key: Self::Key, reader: &mut Reader<'_>) -> Result<Self, Damaged>;
}

pub(crate) struct TableWriter<'a, R: Rowed> {
    rows: Spool<'a>,
    heads: Spool<'a>,
    last: Option<R::Key>,
    block: Writer,
    entered: u64,
    closed: u64,
}

impl<'a, R: Rowed> TableWriter<'a, R> {
    pub(crate) fn new(rows: Spool<'a>, heads: Spool<'a>) -> Self {
        Self { rows, heads, last: None, block: Writer::default(), entered: 0, closed: 0 }
    }

    pub(crate) const fn entered(&self) -> u64 {
        self.entered
    }

    pub(crate) const fn block(&self) -> u64 {
        self.closed
    }

    pub(crate) fn add(&mut self, row: &R) -> Result<(), Failure> {
        if self.last.as_ref().is_some_and(|last| last >= row.key()) {
            return Err(self.rows.refused(OUT_OF_ORDER));
        }
        if self.block.written() == 0 {
            let mut head = Writer::default();
            row.key().write_key(&mut head);
            self.heads.append(&head.finish())?;
        }
        self.last = Some(row.key().clone());
        row.key().write_key(&mut self.block);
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

    pub(crate) fn pour(mut self, packer: &mut Packer, deadline: Deadline) -> Result<(), Failure> {
        if self.block.written() > 0 {
            self.close_block()?;
        }
        packer.section_in(R::SECTIONS.rows, Grain::Fine)?;
        self.rows.pour(packer, deadline)?;
        packer.section(R::SECTIONS.heads)?;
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
        let heads = container.whole(io, R::SECTIONS.heads)?;
        key_blocks::<R>(&heads, container.length(R::SECTIONS.rows))
            .map(|blocks| Self { blocks })
            .map_err(|Damaged| container.damaged())
    }

    fn start(&self, earlier: Earlier<'_, R::Key>) -> usize {
        self.blocks.partition_point(|block| earlier(&block.first)).saturating_sub(1)
    }

    pub(crate) fn block(&self, io: Io<'_>, container: &Container, number: usize) -> Result<Option<Vec<R>>, Failure> {
        let Some(block) = self.blocks.get(number) else { return Ok(None) };
        let bytes = container.read(io, R::SECTIONS.rows, block.range.clone())?;
        let rows: Vec<R> = rows(&bytes, &block.first).map_err(|Damaged| container.damaged())?;
        let next = number.checked_add(1).and_then(|next| self.blocks.get(next));
        let within = rows.last().zip(next).is_none_or(|(last, next)| *last.key() < next.first);
        if within { Ok(Some(rows)) } else { Err(container.damaged()) }
    }

    pub(crate) fn find(&self, io: Io<'_>, container: &Container, key: &R::Key) -> Result<Option<R>, Failure> {
        let rows = self.block(io, container, self.start(&|first| first <= key))?;
        Ok(rows.into_iter().flatten().find(|row| row.key() == key))
    }
}

pub(crate) struct Layed<'a, L, R> {
    pub(crate) row: R,
    pub(crate) layer: &'a Arc<L>,
}

impl<L, R: Sortable> Sortable for Layed<'_, L, R> {
    type Key = R::Key;

    fn key(&self) -> &R::Key {
        self.row.key()
    }
}

type Earlier<'a, K> = &'a dyn Fn(&K) -> bool;
type RowsOf<L, R> = fn(&L) -> &RowTable<R>;
type RowVisit<'v, L, R> = dyn FnMut(Layed<'_, L, R>) -> Result<bool, Failure> + 'v;

fn strand<'a, L: Stacked, R: Rowed + 'a>(
    io: Io<'a>,
    layer: &'a Arc<L>,
    section: RowsOf<L, R>,
    earlier: Earlier<'a, R::Key>,
) -> Strand<'a, Layed<'a, L, R>> {
    let table = section(layer);
    let mut next = table.start(earlier);
    Strand::of(move || {
        let Some(rows) = table.block(io, layer.container(), next)? else { return Ok(None) };
        next = next.saturating_add(1);
        Ok(Some(rows.into_iter().filter(|row| !earlier(row.key())).map(|row| Layed { row, layer }).collect()))
    })
}

pub(crate) fn merge_rows<L: Stacked, R: Rowed>(
    io: Io<'_>,
    layers: &[Arc<L>],
    section: RowsOf<L, R>,
    earlier: Earlier<'_, R::Key>,
    visit: &mut RowVisit<'_, L, R>,
) -> Result<(), Failure> {
    let newest_first = layers.iter().rev().map(|layer| strand(io, layer, section, earlier)).collect();
    merge_newest(newest_first, &mut |row| visit(row))
}

fn rows<R: Rowed>(bytes: &[u8], first: &R::Key) -> Result<Vec<R>, Damaged> {
    let mut reader = Reader::new(bytes);
    let mut rows: Vec<R> = Vec::new();
    while !reader.is_empty() {
        let key = R::Key::read_key(&mut reader)?;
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
        let first = R::Key::read_key(&mut reader)?;
        if blocks.last().is_some_and(|before| before.first >= first) {
            return Err(Damaged);
        }
        let end = start.checked_add(reader.number()?).ok_or(Damaged)?;
        blocks.push(KeyBlock { first, range: start..end });
        start = end;
    }
    if start == rows_end { Ok(blocks) } else { Err(Damaged) }
}
