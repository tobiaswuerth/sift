use std::cmp::Ordering;
use std::collections::VecDeque;
use std::ops::Range;
use std::path::Path;
use std::sync::Arc;

use sift_core::hash::ContentHash;
use sift_core::num::{far, wide};
use sift_core::wire::{Damaged, Reader, Writer};

use crate::container::{Container, packed};
use crate::failure::Failure;
use crate::files::Io;
use crate::manifest::catalog_name;
use crate::sieve::{Probe, Sieve};

const BLOCK: usize = 128;
const HASHED: usize = 256;
const FAN: usize = 4;
const MOST_LAYERS: usize = 32;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    Held { size: u64, changed: u64, content: Option<ContentHash> },
    Failed { size: u64, changed: u64, reason: String },
    Gone,
}

impl State {
    #[must_use]
    pub const fn stamp(&self) -> Option<(u64, u64)> {
        match self {
            Self::Held { size, changed, .. } | Self::Failed { size, changed, .. } => Some((*size, *changed)),
            Self::Gone => None,
        }
    }

    #[must_use]
    pub const fn content(&self) -> Option<&ContentHash> {
        match self {
            Self::Held { content, .. } => content.as_ref(),
            Self::Failed { .. } | Self::Gone => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub path: String,
    pub state: State,
}

struct Block {
    first: Box<str>,
    range: Range<u64>,
    start: u64,
}

struct Hashed {
    first: ContentHash,
    range: Range<u64>,
}

/// One immutable catalog file: its rows sorted by path in blocks, and its contents sorted by hash; only the heads of
/// the blocks stay in memory.
pub struct Layer {
    pub id: u64,
    pub rows: u64,
    container: Container,
    blocks: Vec<Block>,
    hashed: Vec<Hashed>,
    sieve: Sieve,
}

#[must_use]
pub fn encode(entries: &[Entry]) -> Vec<u8> {
    let (mut rows, mut blocks, mut pairs) = (Writer::default(), Writer::default(), Vec::new());
    blocks.number(wide(entries.len().div_ceil(BLOCK)));
    for (number, group) in entries.chunks(BLOCK).enumerate() {
        let start = rows.written();
        for entry in group {
            row(&mut rows, entry);
        }
        blocks.text(group.first().map_or("", |entry| entry.path.as_str()));
        blocks.number(start);
        blocks.number(rows.written() - start);
        blocks.number(wide(number * BLOCK));
    }
    for (ordinal, entry) in entries.iter().enumerate() {
        pairs.extend(entry.state.content().map(|content| (*content, wide(ordinal))));
    }
    pairs.sort_unstable();
    let (mut contents, mut heads) = (Writer::default(), Writer::default());
    heads.number(wide(pairs.len().div_ceil(HASHED)));
    for group in pairs.chunks(HASHED) {
        let start = contents.written();
        for (content, ordinal) in group {
            contents.raw(content.bytes());
            contents.number(*ordinal);
        }
        heads.raw(group.first().map_or(&[0; 32], |(content, _)| content.bytes()));
        heads.number(start);
        heads.number(contents.written() - start);
    }
    let mut counts = Writer::default();
    counts.number(wide(entries.len()));
    packed(&[
        ("counts", &counts.finish()),
        ("rows", &rows.finish()),
        ("blocks", &blocks.finish()),
        ("contents", &contents.finish()),
        ("content-blocks", &heads.finish()),
        ("paths", &Sieve::built(entries.iter().map(|entry| entry.path.as_str()))),
    ])
}

fn row(writer: &mut Writer, entry: &Entry) {
    writer.text(&entry.path);
    match &entry.state {
        State::Gone => writer.byte(0),
        State::Held { size, changed, content } => {
            writer.byte(if content.is_some() { 1 } else { 2 });
            writer.number(*size);
            writer.number(*changed);
            writer.raw(content.as_ref().map_or(&[][..], |content| content.bytes().as_slice()));
        }
        State::Failed { size, changed, reason } => {
            writer.byte(3);
            writer.number(*size);
            writer.number(*changed);
            writer.text(reason);
        }
    }
}

fn state(reader: &mut Reader<'_>) -> Result<State, Damaged> {
    let kind = reader.byte()?;
    if kind == 0 {
        return Ok(State::Gone);
    }
    let (size, changed) = (reader.number()?, reader.number()?);
    match kind {
        1 => {
            let content = <[u8; 32]>::try_from(reader.raw(32)?).map_err(|_| Damaged)?;
            Ok(State::Held { size, changed, content: Some(ContentHash::from_bytes(content)) })
        }
        2 => Ok(State::Held { size, changed, content: None }),
        3 => Ok(State::Failed { size, changed, reason: reader.text()?.to_owned() }),
        _ => Err(Damaged),
    }
}

impl Layer {
    pub fn open(io: Io<'_>, folder: &Path, id: u64) -> Result<Self, Failure> {
        let container = Container::open(io, &folder.join(catalog_name(id)))?;
        let read = |tag: &str| container.whole(io, tag);
        let (counts, blocks, heads) = (read("counts")?, read("blocks")?, read("content-blocks")?);
        let lengths = (container.length("rows"), container.length("contents"));
        let (rows, blocks, hashed) = heads_of(&counts, &blocks, &heads, lengths).map_err(|_| container.damaged())?;
        let sieve = Sieve::read(&read("paths")?).map_err(|_| container.damaged())?;
        Ok(Self { id, rows, container, blocks, hashed, sieve })
    }

    fn block(&self, io: Io<'_>, number: usize) -> Result<Vec<Entry>, Failure> {
        let Some(block) = self.blocks.get(number) else { return Ok(Vec::new()) };
        let bytes = self.container.read(io, "rows", block.range.clone())?;
        let mut reader = Reader::new(&bytes);
        let mut entries = Vec::new();
        while !reader.is_empty() {
            let path = reader.text().map_err(|_| self.container.damaged())?.to_owned();
            entries.push(Entry { path, state: state(&mut reader).map_err(|_| self.container.damaged())? });
        }
        Ok(entries)
    }

    /// The layer's row of a path; a block is read only if the layer's sieve may hold the path, and only the row
    /// found is copied out of it.
    fn found(&self, io: Io<'_>, path: &str, probe: &Probe) -> Result<Option<Entry>, Failure> {
        let number = self.blocks.partition_point(|block| &*block.first <= path).checked_sub(1);
        let Some(block) = number.and_then(|number| self.blocks.get(number)).filter(|_| self.sieve.maybe(probe)) else {
            return Ok(None);
        };
        let bytes = self.container.read(io, "rows", block.range.clone())?;
        let mut reader = Reader::new(&bytes);
        while !reader.is_empty() {
            let held = reader.text().map_err(|_| self.container.damaged())?;
            let state = state(&mut reader).map_err(|_| self.container.damaged())?;
            match held.cmp(path) {
                Ordering::Less => {}
                Ordering::Equal => return Ok(Some(Entry { path: held.to_owned(), state })),
                Ordering::Greater => return Ok(None),
            }
        }
        Ok(None)
    }

    /// Hands `visit` the paths of this layer whose row holds the content, in path order, until it says stop; each
    /// block of rows is read once.
    fn holding(
        &self,
        io: Io<'_>,
        content: &ContentHash,
        visit: &mut dyn FnMut(String) -> Result<bool, Failure>,
    ) -> Result<(), Failure> {
        let first = self.hashed.partition_point(|head| head.first < *content).saturating_sub(1);
        let mut ordinals = Vec::new();
        for head in self.hashed.iter().skip(first).take_while(|head| head.first <= *content) {
            let bytes = self.container.read(io, "contents", head.range.clone())?;
            let mut reader = Reader::new(&bytes);
            while !reader.is_empty() {
                let held = reader.raw(32).map_err(|_| self.container.damaged())?;
                let ordinal = reader.number().map_err(|_| self.container.damaged())?;
                if held == content.bytes() {
                    ordinals.push(ordinal);
                }
            }
        }
        ordinals.sort_unstable();
        let mut read: (usize, Vec<Entry>) = (usize::MAX, Vec::new());
        for ordinal in ordinals {
            let number = self.blocks.partition_point(|block| block.start <= ordinal).saturating_sub(1);
            if read.0 != number {
                read = (number, self.block(io, number)?);
            }
            let start = self.blocks.get(number).map_or(0, |block| block.start);
            let path = read.1.get(far(ordinal.saturating_sub(start))).map(|entry| entry.path.clone());
            if !path.map_or(Ok(true), &mut *visit)? {
                return Ok(());
            }
        }
        Ok(())
    }
}

type Heads = (u64, Vec<Block>, Vec<Hashed>);

fn heads_of(
    counts: &[u8],
    blocks: &[u8],
    heads: &[u8],
    (rows_end, contents_end): (u64, u64),
) -> Result<Heads, Damaged> {
    let rows = Reader::new(counts).number()?;
    let mut reader = Reader::new(blocks);
    let mut listed: Vec<Block> = Vec::new();
    for _ in 0..reader.number()? {
        let first: Box<str> = reader.text()?.into();
        let (start, length, ordinal) = (reader.number()?, reader.number()?, reader.number()?);
        let end = start.checked_add(length).filter(|end| *end <= rows_end).ok_or(Damaged)?;
        let out_of_order =
            listed.last().map_or(ordinal != 0, |before| before.first >= first || before.start >= ordinal);
        if out_of_order {
            return Err(Damaged);
        }
        listed.push(Block { first, range: start..end, start: ordinal });
    }
    let mut reader = Reader::new(heads);
    let mut hashed = Vec::new();
    for _ in 0..reader.number()? {
        let first = ContentHash::from_bytes(<[u8; 32]>::try_from(reader.raw(32)?).map_err(|_| Damaged)?);
        let (start, length) = (reader.number()?, reader.number()?);
        let end = start.checked_add(length).filter(|end| *end <= contents_end).ok_or(Damaged)?;
        hashed.push(Hashed { first, range: start..end });
    }
    Ok((rows, listed, hashed))
}

/// The catalog of one state: its layers, oldest first; a path's row in a newer layer wins.
#[derive(Clone, Default)]
pub struct Catalog {
    layers: Vec<Arc<Layer>>,
}

impl Catalog {
    pub fn open(io: Io<'_>, folder: &Path, ids: &[u64], known: &Self) -> Result<Self, Failure> {
        let mut layers = Vec::new();
        for id in ids {
            let held = known.layers.iter().find(|layer| layer.id == *id).map(Arc::clone);
            layers.push(match held {
                Some(layer) => layer,
                None => Arc::new(Layer::open(io, folder, *id)?),
            });
        }
        Ok(Self { layers })
    }

    #[must_use]
    pub fn layers(&self) -> &[Arc<Layer>] {
        &self.layers
    }

    pub fn get(&self, io: Io<'_>, path: &str) -> Result<Option<Entry>, Failure> {
        let probe = Probe::of(path);
        for layer in self.layers.iter().rev() {
            if let Some(entry) = layer.found(io, path, &probe)? {
                return Ok(Some(entry).filter(|entry| entry.state != State::Gone));
            }
        }
        Ok(None)
    }

    /// The first `most` live paths, in order, whose newest row holds the content.
    pub fn holders(&self, io: Io<'_>, content: &ContentHash, most: usize) -> Result<Vec<String>, Failure> {
        // The first `most` live holders in path order are among the first `most` live ones of each layer.
        let mut live = Vec::new();
        for layer in &self.layers {
            let mut taken = 0;
            layer.holding(io, content, &mut |path| {
                if self.get(io, &path)?.is_some_and(|entry| entry.state.content() == Some(content)) {
                    live.push(path);
                    taken += 1;
                }
                Ok(taken < most)
            })?;
        }
        live.sort_unstable();
        live.dedup();
        live.truncate(most);
        Ok(live)
    }

    pub fn scan(&self, io: Io<'_>, from: &str, visit: &mut dyn FnMut(Entry) -> bool) -> Result<(), Failure> {
        merged(io, &self.layers, from, true, visit)
    }

    /// Where the newest layers to fold into one begin: four of one size tier, or the newest four of too many.
    #[must_use]
    pub fn due(&self) -> Option<usize> {
        let tier = |layer: &Arc<Layer>| layer.rows.max(1).bit_width() / 2;
        let newest: Vec<u32> = self.layers.iter().rev().take(FAN).map(tier).collect();
        let alike = newest.len() == FAN && newest.windows(2).all(|pair| pair.first() == pair.last());
        (alike || self.layers.len() > MOST_LAYERS).then(|| self.layers.len() - FAN)
    }

    /// The rows of the layers from `from` on, newest winning; rows that say a document is gone are kept unless the
    /// oldest layer is among them, as they still hide older rows.
    pub fn folded(&self, io: Io<'_>, from: usize) -> Result<Vec<Entry>, Failure> {
        let layers = self.layers.get(from..).unwrap_or_default();
        let mut entries = Vec::new();
        merged(io, layers, "", from == 0, &mut |entry| {
            entries.push(entry);
            true
        })?;
        Ok(entries)
    }
}

struct Cursor<'a> {
    layer: &'a Layer,
    next: usize,
    queue: VecDeque<Entry>,
}

impl Cursor<'_> {
    fn front(&mut self, io: Io<'_>, from: &str) -> Result<Option<&Entry>, Failure> {
        while self.queue.is_empty() && self.next < self.layer.blocks.len() {
            let entries = self.layer.block(io, self.next)?;
            self.queue.extend(entries.into_iter().filter(|entry| entry.path.as_str() >= from));
            self.next += 1;
        }
        Ok(self.queue.front())
    }
}

fn merged(
    io: Io<'_>,
    layers: &[Arc<Layer>],
    from: &str,
    skip_gone: bool,
    visit: &mut dyn FnMut(Entry) -> bool,
) -> Result<(), Failure> {
    let start = |layer: &Arc<Layer>| layer.blocks.partition_point(|block| &*block.first <= from).saturating_sub(1);
    let mut cursors: Vec<Cursor<'_>> =
        layers.iter().rev().map(|layer| Cursor { layer, next: start(layer), queue: VecDeque::new() }).collect();
    loop {
        let mut least: Option<String> = None;
        for cursor in &mut cursors {
            if let Some(entry) = cursor.front(io, from)?
                && least.as_ref().is_none_or(|least| entry.path < *least)
            {
                least = Some(entry.path.clone());
            }
        }
        let Some(least) = least else { return Ok(()) };
        let mut newest = None;
        for cursor in &mut cursors {
            if cursor.queue.front().is_some_and(|entry| entry.path == least) {
                let entry = cursor.queue.pop_front();
                newest = newest.or(entry);
            }
        }
        if let Some(entry) = newest.filter(|entry| !skip_gone || entry.state != State::Gone)
            && !visit(entry)
        {
            return Ok(());
        }
    }
}
