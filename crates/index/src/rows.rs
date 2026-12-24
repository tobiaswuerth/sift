use std::ops::Range;
use std::sync::Arc;

use sift_core::num::{at, thin, wide};
use sift_core::place::{self, Place};
use sift_core::rows::RowSet;
use sift_core::wire::{Damaged, Reader, Writer};
use sift_store::container::Container;
use sift_store::failure::Failure;
use sift_store::files::Io;

use crate::columns::Columns;
use crate::sorted::{KEYS, Sorted};

pub(crate) const PLACE_ROWS: &str = "place-rows";
pub(crate) const PLACE_LIST: &str = "place-list";
pub(crate) const MARKED_ROWS: &str = "marked-rows";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Span {
    pub content: u32,
    pub first_line: u32,
    pub last_line: u32,
    pub from: u32,
    pub to: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Touched {
    pub first: Option<Place>,
    pub last: Option<Place>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Keyed {
    pub span: Span,
    pub touched: Touched,
    pub key: [u8; 16],
    pub marked: bool,
}

impl Span {
    pub(crate) fn encoded(&self) -> [u8; 20] {
        let mut bytes = [0; 20];
        let values = [self.content, self.first_line, self.last_line, self.from, self.to];
        for (slot, value) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(values) {
            *slot = value.to_le_bytes();
        }
        bytes
    }

    fn decoded(bytes: &[u8; 20]) -> Self {
        let [content, first_line, last_line, from, to] = *bytes.as_chunks::<4>().0 else { return Self::default() };
        let read = u32::from_le_bytes;
        Self {
            content: read(content),
            first_line: read(first_line),
            last_line: read(last_line),
            from: read(from),
            to: read(to),
        }
    }
}

pub const RANGE: u32 = 128;

const ROW: u64 = 36;
const PLACE_ROW: u64 = 8;

pub(crate) fn encode_places(places: &[Place]) -> Vec<u8> {
    let mut writer = Writer::default();
    writer.number(wide(places.len()));
    for place in places {
        place::write(&mut writer, Some(place));
    }
    writer.finish()
}

fn counted(counts: &[u8]) -> Result<u32, Damaged> {
    let mut reader = Reader::new(counts);
    let count = reader.small()?;
    if reader.is_empty() { Ok(count) } else { Err(Damaged) }
}

fn decode_places(io: Io<'_>, container: &Container) -> Result<Vec<Place>, Failure> {
    let bytes = container.whole(io, PLACE_LIST)?;
    let mut reader = Reader::new(&bytes);
    let count = reader.number().map_err(|Damaged| container.damaged())?;
    let mut places = Vec::new();
    for _ in 0..count {
        let place = place::read(&mut reader).map_err(|Damaged| container.damaged())?;
        let Some(place) = place else { return Err(container.damaged()) };
        places.push(place);
    }
    if reader.is_empty() { Ok(places) } else { Err(container.damaged()) }
}

pub struct Rows {
    pub(crate) container: Arc<Container>,
    pub(crate) count: u32,
    pub(crate) firsts: Vec<u32>,
    columns: Columns,
    keys: Sorted<16>,
    places: Option<Vec<Place>>,
    marked: RowSet,
}

impl Rows {
    #[must_use]
    pub const fn keys(&self) -> &Sorted<16> {
        &self.keys
    }

    pub fn open(io: Io<'_>, container: Arc<Container>) -> Result<Self, Failure> {
        let counts = container.whole(io, "counts")?;
        let count = counted(&counts).map_err(|Damaged| container.damaged())?;
        let heads = container.whole(io, "row-heads")?;
        let (firsts, rest) = heads.as_chunks::<4>();
        let firsts: Vec<u32> = firsts.iter().map(|four| u32::from_le_bytes(*four)).collect();
        let ordered = firsts.windows(2).all(|pair| matches!(pair, [one, next] if one <= next));
        let whole = rest.is_empty()
            && firsts.len() == at(count.div_ceil(RANGE))
            && container.length("rows") == u64::from(count).saturating_mul(ROW);
        let bare = container.length(PLACE_ROWS) == 0 && container.length(PLACE_LIST) == 0;
        let sound = bare || container.length(PLACE_ROWS) == u64::from(count).saturating_mul(PLACE_ROW);
        if !whole || !ordered || !sound {
            return Err(container.damaged());
        }
        let places = if bare { None } else { Some(decode_places(io, &container)?) };
        let marked = marked_of(&container, io, count)?;
        let keys = Sorted::open(io, Arc::clone(&container), KEYS, count)?;
        let columns = Columns::open(io, Arc::clone(&container), count)?;
        Ok(Self { container, count, firsts, columns, keys, places, marked })
    }

    #[must_use]
    pub const fn marked(&self) -> &RowSet {
        &self.marked
    }

    #[must_use]
    pub const fn columns(&self) -> &Columns {
        &self.columns
    }

    #[must_use]
    pub const fn count(&self) -> u32 {
        self.count
    }

    pub fn span(&self, io: Io<'_>, row: u32) -> Result<Option<Span>, Failure> {
        Ok(self.entry(io, row)?.map(|entry| entry.span))
    }

    pub fn spans(&self, io: Io<'_>, rows: Range<u32>) -> Result<Vec<Span>, Failure> {
        Ok(self.keyed(io, rows)?.into_iter().map(|keyed| keyed.span).collect())
    }

    pub fn entry(&self, io: Io<'_>, row: u32) -> Result<Option<Keyed>, Failure> {
        if row >= self.count {
            return Ok(None);
        }
        Ok(self.keyed(io, row..row.saturating_add(1))?.pop())
    }

    pub fn keyed(&self, io: Io<'_>, rows: Range<u32>) -> Result<Vec<Keyed>, Failure> {
        let rows = rows.start.min(self.count)..rows.end.min(self.count);
        let bytes = self.container.read(
            io,
            "rows",
            u64::from(rows.start).saturating_mul(ROW)..u64::from(rows.end).saturating_mul(ROW),
        )?;
        let place_bytes = match &self.places {
            Some(_) => Some(self.container.read(
                io,
                PLACE_ROWS,
                u64::from(rows.start).saturating_mul(PLACE_ROW)..u64::from(rows.end).saturating_mul(PLACE_ROW),
            )?),
            None => None,
        };
        let listed = self.places.as_ref().zip(place_bytes.as_ref());
        let mut found = Vec::new();
        for (number, row) in bytes.as_chunks::<36>().0.iter().enumerate() {
            let (span, key) = row.split_first_chunk::<20>().unwrap_or((&[0; 20], &[]));
            let key = key.first_chunk::<16>().copied().unwrap_or_default();
            let touched = match listed {
                Some((places, held)) => {
                    let pair = held.as_chunks::<8>().0.get(number).copied().unwrap_or_default();
                    touched_of(places, pair).map_err(|Damaged| self.container.damaged())?
                }
                None => Touched::default(),
            };
            found.push(Keyed {
                span: Span::decoded(span),
                touched,
                key,
                marked: self.marked.contains(rows.start.saturating_add(thin(number))),
            });
        }
        Ok(found)
    }

    pub fn rows_of(&self, io: Io<'_>, content: u32) -> Result<Range<u32>, Failure> {
        let first = self.firsts.partition_point(|held| *held < content).saturating_sub(1);
        let last = self.firsts.partition_point(|held| *held <= content);
        let from = thin(first).saturating_mul(RANGE);
        let spans = self.spans(io, from..thin(last).saturating_mul(RANGE))?;
        let sound = (first..last).all(|block| {
            let offset = block.saturating_sub(first).saturating_mul(at(RANGE));
            let expected = self.firsts.get(block).copied();
            expected.is_some_and(|expected| spans.get(offset).is_some_and(|span| span.content == expected))
        });
        if !sound {
            return Err(self.container.damaged());
        }
        let start = spans.partition_point(|span| span.content < content);
        let end = spans.partition_point(|span| span.content <= content);
        Ok(from.saturating_add(thin(start))..from.saturating_add(thin(end)))
    }
}

fn marked_of(container: &Container, io: Io<'_>, count: u32) -> Result<RowSet, Failure> {
    if container.length(MARKED_ROWS) == 0 {
        return Ok(RowSet::empty(count));
    }
    let bytes = container.whole(io, MARKED_ROWS)?;
    let marked = RowSet::decode(&bytes).map_err(|Damaged| container.damaged())?;
    if marked.rows() != count {
        return Err(container.damaged());
    }
    Ok(marked)
}

fn touched_of(places: &[Place], pair: [u8; 8]) -> Result<Touched, Damaged> {
    let [first, last] = *pair.as_chunks::<4>().0 else { return Err(Damaged) };
    Ok(Touched { first: named(places, u32::from_le_bytes(first))?, last: named(places, u32::from_le_bytes(last))? })
}

fn named(places: &[Place], number: u32) -> Result<Option<Place>, Damaged> {
    if number == 0 {
        return Ok(None);
    }
    let place = number.checked_sub(1).and_then(|place| places.get(at(place)));
    place.cloned().map(Some).ok_or(Damaged)
}
