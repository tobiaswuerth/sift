use std::cmp::Ordering;
use std::ops::Range;
use std::path::Path;
use std::sync::Arc;

use sift_core::hash::ContentHash;
use sift_core::num::{at, far, wide};
use sift_core::wire::{Damaged, Reader};

use crate::container::Container;
use crate::entries::{BLOCKS, CONTENTS, COUNTS, PATHS, ROWS, state};
pub use crate::entries::{Entry, Stamp, State, Trial};
use crate::failure::Failure;
use crate::files::Io;
use crate::hashed::HashIndex;
use crate::manifest::{Layered, catalog_name};
use crate::sieve::{Probe, SieveSection};
use crate::stack::{LayerMark, Sortable, Stacked, Strand, due, merge_newest, stacked};

const SHORTEST_ROW: u64 = 2;

struct PathBlock {
    first: Range<u32>,
    range: Range<u64>,
    start: u64,
}

fn path_first<'a>(bytes: &'a [u8], block: &PathBlock) -> Result<&'a str, Damaged> {
    let held = bytes.get(at(block.first.start)..at(block.first.end)).ok_or(Damaged)?;
    std::str::from_utf8(held).map_err(|_refused| Damaged)
}

pub struct Layer {
    id: u64,
    rows: u64,
    container: Container,
    block_bytes: Box<[u8]>,
    blocks: Vec<PathBlock>,
    contents: HashIndex,
    sieve: SieveSection,
}

struct Parsed {
    number: Option<usize>,
    entries: Vec<Entry>,
}

impl Layer {
    #[must_use]
    pub const fn id(&self) -> u64 {
        self.id
    }

    #[must_use]
    pub const fn rows(&self) -> u64 {
        self.rows
    }

    fn block(&self, io: Io<'_>, number: usize) -> Result<Vec<Entry>, Failure> {
        let Some(block) = self.blocks.get(number) else { return Ok(Vec::new()) };
        let bytes = self.container.read(io, ROWS, block.range.clone())?;
        let mut reader = Reader::new(&bytes);
        let mut entries = Vec::new();
        while !reader.is_empty() {
            let path = reader.text().map_err(|Damaged| self.container.damaged())?.to_owned();
            entries.push(Entry { path, state: state(&mut reader).map_err(|Damaged| self.container.damaged())? });
        }
        Ok(entries)
    }

    fn found(&self, io: Io<'_>, path: &str, probe: &Probe, layer: usize) -> Result<Option<Position>, Failure> {
        if !self.sieve.maybe(io, &self.container, probe)? {
            return Ok(None);
        }
        let number = first_index(self, path)?;
        let Some(block) = number.and_then(|number| self.blocks.get(number)) else { return Ok(None) };
        let bytes = self.container.read(io, ROWS, block.range.clone())?;
        let mut reader = Reader::new(&bytes);
        let mut offset = 0_usize;
        while !reader.is_empty() {
            let held = reader.text().map_err(|Damaged| self.container.damaged())?;
            let state = state(&mut reader).map_err(|Damaged| self.container.damaged())?;
            match held.cmp(path) {
                Ordering::Less => offset = offset.saturating_add(1),
                Ordering::Equal => {
                    let entry = Entry { path: held.to_owned(), state };
                    let row = block.start.checked_add(wide(offset)).ok_or_else(|| self.container.damaged())?;
                    return Ok(Some(Position { entry, layer, row }));
                }
                Ordering::Greater => return Ok(None),
            }
        }
        Ok(None)
    }

    fn placed_block(&self, io: Io<'_>, layer: usize, number: usize) -> Result<Vec<Position>, Failure> {
        let start = self.blocks.get(number).map_or(0, |block| block.start);
        let placed = |(offset, entry): (usize, Entry)| -> Result<Position, Failure> {
            let row = start.checked_add(wide(offset)).ok_or_else(|| self.container.damaged())?;
            Ok(Position { entry, layer, row })
        };
        self.block(io, number)?.into_iter().enumerate().map(placed).collect()
    }

    fn holding(
        &self,
        io: Io<'_>,
        content: &ContentHash,
        visit: &mut dyn FnMut(String) -> Result<bool, Failure>,
    ) -> Result<(), Failure> {
        let mut loaded = Parsed { number: None, entries: Vec::new() };
        for ordinal in self.contents.ordinals(io, &self.container, content)? {
            let number = self.blocks.partition_point(|block| block.start <= ordinal).saturating_sub(1);
            if loaded.number != Some(number) {
                loaded = Parsed { number: Some(number), entries: self.block(io, number)? };
            }
            let start = self.blocks.get(number).map_or(0, |block| block.start);
            let within = ordinal.checked_sub(start).ok_or_else(|| self.container.damaged())?;
            let row = loaded.entries.get(far(within));
            let path = row.map(|entry| entry.path.clone()).ok_or_else(|| self.container.damaged())?;
            if !visit(path)? {
                return Ok(());
            }
        }
        Ok(())
    }
}

impl Stacked for Layer {
    fn named(id: u64) -> String {
        catalog_name(id)
    }

    fn read_layer(io: Io<'_>, folder: &Path, id: u64) -> Result<Self, Failure> {
        let container = Container::open(io, &folder.join(catalog_name(id)))?;
        let read = |tag: &str| container.whole(io, tag);
        let (counts, blocks) = (read(COUNTS)?, read(BLOCKS)?);
        let damaged = |Damaged| container.damaged();
        let rows = Reader::new(&counts).number().map_err(damaged)?;
        if rows > container.length(ROWS) / SHORTEST_ROW {
            return Err(damaged(Damaged));
        }
        let listed = path_blocks(&blocks, container.length(ROWS), rows).map_err(damaged)?;
        let contents = HashIndex::open(io, &container, &CONTENTS)?;
        let sieve = SieveSection::of(&container, PATHS)?;
        Ok(Self { id, rows, container, block_bytes: blocks.into_boxed_slice(), blocks: listed, contents, sieve })
    }

    fn mark(&self) -> LayerMark {
        LayerMark { id: self.id, rows: self.rows }
    }

    fn container(&self) -> &Container {
        &self.container
    }
}

fn path_blocks(blocks: &[u8], rows_end: u64, rows: u64) -> Result<Vec<PathBlock>, Damaged> {
    let mut reader = Reader::new(blocks);
    let mut listed: Vec<PathBlock> = Vec::new();
    for _ in 0..reader.number()? {
        let first = reader.text()?;
        let after = blocks.len().saturating_sub(reader.rest().len());
        let range = Range { start: u32::try_from(after.saturating_sub(first.len()))?, end: u32::try_from(after)? };
        let (start, length, ordinal) = (reader.number()?, reader.number()?, reader.number()?);
        let end = start.checked_add(length).filter(|end| *end <= rows_end).ok_or(Damaged)?;
        let past = ordinal >= rows;
        let previous = listed.last();
        let out_of_order = match previous {
            None => ordinal != 0 || past,
            Some(before) => {
                let earlier = path_first(blocks, before)?;
                earlier >= first || before.start >= ordinal || past
            }
        };
        let misplaced = listed.last().map_or(start != 0, |earlier| start != earlier.range.end);
        if out_of_order || misplaced {
            return Err(Damaged);
        }
        listed.push(PathBlock { first: range, range: start..end, start: ordinal });
    }
    Ok(listed)
}

pub struct Position {
    pub entry: Entry,
    pub layer: usize,
    pub row: u64,
}

#[derive(Clone, Default)]
pub struct Catalog {
    layers: Vec<Arc<Layer>>,
}

impl Catalog {
    pub fn open(io: Io<'_>, folder: &Path, named: &[Layered], known: &Self) -> Result<Self, Failure> {
        Ok(Self { layers: stacked(io, folder, named, &known.layers)? })
    }

    #[must_use]
    pub fn layers(&self) -> &[Arc<Layer>] {
        &self.layers
    }

    pub fn locate(&self, io: Io<'_>, path: &str) -> Result<Option<Position>, Failure> {
        let probe = Probe::of(path);
        for (layer, held) in self.layers.iter().enumerate().rev() {
            if let Some(placed) = held.found(io, path, &probe, layer)? {
                return Ok(Some(placed).filter(|placed| placed.entry.state != State::Gone));
            }
        }
        Ok(None)
    }

    pub fn get(&self, io: Io<'_>, path: &str) -> Result<Option<Entry>, Failure> {
        Ok(self.locate(io, path)?.map(|placed| placed.entry))
    }

    fn carries(&self, io: Io<'_>, path: &str, content: &ContentHash) -> Result<bool, Failure> {
        Ok(self.get(io, path)?.is_some_and(|entry| entry.state.content() == Some(content)))
    }

    pub fn holders(&self, io: Io<'_>, content: &ContentHash, most: usize) -> Result<Vec<String>, Failure> {
        let mut live = Vec::new();
        for layer in &self.layers {
            let before = live.len();
            layer.holding(io, content, &mut |path| {
                let kept = self.carries(io, &path, content)?;
                live.extend(kept.then_some(path));
                Ok(live.len().saturating_sub(before) < most)
            })?;
        }
        live.sort_unstable();
        live.dedup();
        live.truncate(most);
        Ok(live)
    }

    pub fn scan(&self, io: Io<'_>, from: &str, visit: &mut dyn FnMut(Entry) -> bool) -> Result<(), Failure> {
        self.walk(io, from, &mut |placed| visit(placed.entry))
    }

    pub fn walk(&self, io: Io<'_>, from: &str, visit: &mut dyn FnMut(Position) -> bool) -> Result<(), Failure> {
        merge(io, &self.layers, from, &mut |placed| Ok(placed.entry.state == State::Gone || visit(placed)))
    }

    #[must_use]
    pub fn due(&self) -> Option<usize> {
        due(&self.layers)
    }

    pub fn fold(
        &self,
        io: Io<'_>,
        from: usize,
        take: &mut dyn FnMut(Entry) -> Result<(), Failure>,
    ) -> Result<(), Failure> {
        merge(io, self.layers.get(from..).unwrap_or_default(), "", &mut |placed| {
            let dropped = from == 0 && placed.entry.state == State::Gone;
            if dropped { Ok(true) } else { take(placed.entry).map(|()| true) }
        })
    }
}

impl Sortable for Position {
    type Key = String;

    fn key(&self) -> &String {
        &self.entry.path
    }
}

fn first_index(layer: &Layer, path: &str) -> Result<Option<usize>, Failure> {
    let (mut low, mut high) = (0_usize, layer.blocks.len());
    while low < high {
        let middle = low.saturating_add(high.saturating_sub(low) / 2);
        let Some(block) = layer.blocks.get(middle) else { break };
        let first = path_first(&layer.block_bytes, block).map_err(|_refused| layer.container.damaged())?;
        if first <= path { low = middle.saturating_add(1) } else { high = middle }
    }
    Ok(low.checked_sub(1))
}

fn strand<'a>(io: Io<'a>, layer: &'a Layer, index: usize, from: &'a str) -> Result<Strand<'a, Position>, Failure> {
    let mut next = first_index(layer, from)?.unwrap_or(0);
    Ok(Strand::of(move || {
        if layer.blocks.get(next).is_none() {
            return Ok(None);
        }
        let placed = layer.placed_block(io, index, next)?;
        next = next.saturating_add(1);
        Ok(Some(placed.into_iter().filter(|placed| placed.entry.path.as_str() >= from).collect()))
    }))
}

fn merge(
    io: Io<'_>,
    layers: &[Arc<Layer>],
    from: &str,
    visit: &mut dyn FnMut(Position) -> Result<bool, Failure>,
) -> Result<(), Failure> {
    let newest_first = layers.iter().enumerate().rev().map(|(index, layer)| strand(io, layer, index, from));
    merge_newest(newest_first.collect::<Result<_, _>>()?, visit)
}
