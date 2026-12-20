use std::cmp::Ordering;
use std::collections::VecDeque;
use std::ops::Range;
use std::path::Path;
use std::sync::Arc;

use sift_core::hash::ContentHash;
use sift_core::num::{far, wide};
use sift_core::wire::{Damaged, Reader};

use crate::container::Container;
use crate::entries::{BLOCKS, CONTENT_BLOCKS, CONTENTS, COUNTS, PATHS, ROWS, state};
pub use crate::entries::{Entry, Stamp, State, encode};
use crate::failure::Failure;
use crate::files::Io;
use crate::manifest::{Layered, catalog_name, content};
use crate::sieve::{Probe, Sieve};

const LAYER_FAN: usize = 4;
const MOST_LAYERS: usize = 32;

struct PathBlock {
    first: Box<str>,
    range: Range<u64>,
    start: u64,
}

struct Hashed {
    first: ContentHash,
    range: Range<u64>,
}

pub struct Layer {
    id: u64,
    rows: u64,
    container: Container,
    blocks: Vec<PathBlock>,
    hashed: Vec<Hashed>,
    sieve: Sieve,
}

struct Parsed {
    number: Option<usize>,
    entries: Vec<Entry>,
}

impl Layer {
    pub fn open(io: Io<'_>, folder: &Path, id: u64) -> Result<Self, Failure> {
        let container = Container::open(io, &folder.join(catalog_name(id)))?;
        let read = |tag: &str| container.whole(io, tag);
        let (counts, blocks, heads) = (read(COUNTS)?, read(BLOCKS)?, read(CONTENT_BLOCKS)?);
        let damaged = |Damaged| container.damaged();
        let rows = Reader::new(&counts).number().map_err(damaged)?;
        let blocks = path_blocks(&blocks, container.length(ROWS), rows).map_err(damaged)?;
        let hashed = hash_blocks(&heads, container.length(CONTENTS)).map_err(damaged)?;
        let sieve = Sieve::read(&read(PATHS)?).map_err(damaged)?;
        Ok(Self { id, rows, container, blocks, hashed, sieve })
    }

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
        let number = self.blocks.partition_point(|block| &*block.first <= path).checked_sub(1);
        let Some(block) = number.and_then(|number| self.blocks.get(number)).filter(|_| self.sieve.maybe(probe)) else {
            return Ok(None);
        };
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

    fn ordinals(&self, io: Io<'_>, content: &ContentHash) -> Result<Vec<u64>, Failure> {
        let first = self.hashed.partition_point(|head| head.first < *content).saturating_sub(1);
        let mut ordinals = Vec::new();
        for head in self.hashed.iter().skip(first).take_while(|head| head.first <= *content) {
            ordinals.extend(self.matching(io, head, content)?);
        }
        ordinals.sort_unstable();
        Ok(ordinals)
    }

    fn matching(&self, io: Io<'_>, head: &Hashed, content: &ContentHash) -> Result<Vec<u64>, Failure> {
        let bytes = self.container.read(io, CONTENTS, head.range.clone())?;
        let mut reader = Reader::new(&bytes);
        let mut matched = Vec::new();
        while !reader.is_empty() {
            let hash = reader.raw(32).map_err(|Damaged| self.container.damaged())?;
            let ordinal = reader.number().map_err(|Damaged| self.container.damaged())?;
            if hash == content.bytes() {
                matched.push(ordinal);
            }
        }
        Ok(matched)
    }

    fn holding(
        &self,
        io: Io<'_>,
        content: &ContentHash,
        visit: &mut dyn FnMut(String) -> Result<bool, Failure>,
    ) -> Result<(), Failure> {
        let mut loaded = Parsed { number: None, entries: Vec::new() };
        for ordinal in self.ordinals(io, content)? {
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

fn path_blocks(blocks: &[u8], rows_end: u64, rows: u64) -> Result<Vec<PathBlock>, Damaged> {
    let mut reader = Reader::new(blocks);
    let mut listed: Vec<PathBlock> = Vec::new();
    for _ in 0..reader.number()? {
        let first: Box<str> = reader.text()?.into();
        let (start, length, ordinal) = (reader.number()?, reader.number()?, reader.number()?);
        let end = start.checked_add(length).filter(|end| *end <= rows_end).ok_or(Damaged)?;
        let past = ordinal >= rows;
        let previous = listed.last();
        let out_of_order =
            previous.map_or(ordinal != 0 || past, |before| before.first >= first || before.start >= ordinal || past);
        let misplaced = listed.last().map_or(start != 0, |earlier| start != earlier.range.end);
        if out_of_order || misplaced {
            return Err(Damaged);
        }
        listed.push(PathBlock { first, range: start..end, start: ordinal });
    }
    Ok(listed)
}

fn hash_blocks(heads: &[u8], contents_end: u64) -> Result<Vec<Hashed>, Damaged> {
    let mut reader = Reader::new(heads);
    let mut hashed: Vec<Hashed> = Vec::new();
    for _ in 0..reader.number()? {
        let first = content(reader.raw(32)?)?;
        if hashed.last().is_some_and(|before| before.first > first) {
            return Err(Damaged);
        }
        let (start, length) = (reader.number()?, reader.number()?);
        let end = start.checked_add(length).filter(|end| *end <= contents_end).ok_or(Damaged)?;
        hashed.push(Hashed { first, range: start..end });
    }
    Ok(hashed)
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
        let mut layers = Vec::new();
        for wanted in named {
            let held = known.layers.iter().find(|layer| layer.id == wanted.id).map(Arc::clone);
            let layer = match held {
                Some(layer) => layer,
                None => Arc::new(Layer::open(io, folder, wanted.id)?),
            };
            wanted.imprint.admit(layer.container.imprint(), &folder.join(catalog_name(wanted.id)))?;
            layers.push(layer);
        }
        Ok(Self { layers })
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

    fn holds(&self, io: Io<'_>, path: &str, content: &ContentHash) -> Result<bool, Failure> {
        Ok(self.get(io, path)?.is_some_and(|entry| entry.state.content() == Some(content)))
    }

    pub fn holders(&self, io: Io<'_>, content: &ContentHash, most: usize) -> Result<Vec<String>, Failure> {
        let mut live = Vec::new();
        for layer in &self.layers {
            let before = live.len();
            layer.holding(io, content, &mut |path| {
                let kept = self.holds(io, &path, content)?;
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
        merge(io, &self.layers, from, Visible::Live, visit)
    }

    #[must_use]
    pub fn due(&self) -> Option<usize> {
        let tier = |layer: &Arc<Layer>| layer.rows.max(1).bit_width() / 2;
        let newest: Vec<u32> = self.layers.iter().rev().take(LAYER_FAN).map(tier).collect();
        let alike = newest.len() == LAYER_FAN && newest.windows(2).all(|pair| pair.first() == pair.last());
        (alike || self.layers.len() > MOST_LAYERS).then(|| self.layers.len().saturating_sub(LAYER_FAN))
    }

    pub fn folded(&self, io: Io<'_>, from: usize) -> Result<Vec<Entry>, Failure> {
        let mut entries = Vec::new();
        if from == 0 {
            self.scan(io, "", &mut |entry| {
                entries.push(entry);
                true
            })?;
            return Ok(entries);
        }
        let layers = self.layers.get(from..).unwrap_or_default();
        merge(io, layers, "", Visible::All, &mut |placed| {
            entries.push(placed.entry);
            true
        })?;
        Ok(entries)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Visible {
    Live,
    All,
}

struct Cursor<'a> {
    index: usize,
    layer: &'a Layer,
    next: usize,
    queue: VecDeque<Position>,
}

type Walker<'a> = &'a mut dyn FnMut(Position) -> bool;

impl Cursor<'_> {
    fn front(&mut self, io: Io<'_>, from: &str) -> Result<Option<&Position>, Failure> {
        while self.queue.is_empty() && self.next < self.layer.blocks.len() {
            let placed = self.layer.placed_block(io, self.index, self.next)?;
            self.queue.extend(placed.into_iter().filter(|placed| placed.entry.path.as_str() >= from));
            self.next = self.next.saturating_add(1);
        }
        Ok(self.queue.front())
    }
}

fn merge(io: Io<'_>, layers: &[Arc<Layer>], from: &str, rows: Visible, visit: Walker<'_>) -> Result<(), Failure> {
    let start = |layer: &Arc<Layer>| layer.blocks.partition_point(|block| &*block.first <= from).saturating_sub(1);
    let mut cursors: Vec<Cursor<'_>> = Vec::new();
    for (index, layer) in layers.iter().enumerate().rev() {
        cursors.push(Cursor { index, layer, next: start(layer), queue: VecDeque::new() });
    }
    loop {
        let mut least: Option<String> = None;
        for cursor in &mut cursors {
            if let Some(placed) = cursor.front(io, from)?
                && least.as_ref().is_none_or(|least| placed.entry.path < *least)
            {
                least = Some(placed.entry.path.clone());
            }
        }
        let Some(least) = least else { return Ok(()) };
        let mut newest = None;
        for cursor in &mut cursors {
            if cursor.queue.front().is_some_and(|placed| placed.entry.path == least) {
                let placed = cursor.queue.pop_front();
                newest = newest.or(placed);
            }
        }
        let visible = newest.filter(|placed| rows == Visible::All || placed.entry.state != State::Gone);
        if visible.is_some_and(|placed| !visit(placed)) {
            return Ok(());
        }
    }
}
