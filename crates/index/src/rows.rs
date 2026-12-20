use std::ops::Range;
use std::sync::Arc;

use sift_core::num::{at, thin};
use sift_core::wire::{Damaged, Reader};
use sift_store::container::Container;
use sift_store::failure::Failure;
use sift_store::files::Io;

use crate::columns::Columns;
use crate::sorted::{KEYS, Sorted};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Place {
    pub content: u32,
    pub first_line: u32,
    pub last_line: u32,
    pub from: u32,
    pub to: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Keyed {
    pub place: Place,
    pub key: [u8; 16],
}

impl Place {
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

pub struct Rows {
    pub(crate) container: Arc<Container>,
    pub(crate) count: u32,
    pub(crate) firsts: Vec<u32>,
    columns: Columns,
    keys: Sorted<16>,
}

impl Rows {
    #[must_use]
    pub const fn keys(&self) -> &Sorted<16> {
        &self.keys
    }

    pub fn open(io: Io<'_>, container: Arc<Container>) -> Result<Self, Failure> {
        let counts = container.whole(io, "counts")?;
        let count = Reader::new(&counts).small().map_err(|Damaged| container.damaged())?;
        let heads = container.whole(io, "row-heads")?;
        let (firsts, rest) = heads.as_chunks::<4>();
        let firsts: Vec<u32> = firsts.iter().map(|four| u32::from_le_bytes(*four)).collect();
        let ordered = firsts.windows(2).all(|pair| matches!(pair, [one, next] if one <= next));
        let whole = rest.is_empty()
            && firsts.len() == at(count.div_ceil(RANGE))
            && container.length("rows") == u64::from(count).saturating_mul(ROW);
        if !whole || !ordered {
            return Err(container.damaged());
        }
        let keys = Sorted::open(io, Arc::clone(&container), KEYS, count)?;
        let columns = Columns::open(io, Arc::clone(&container), count)?;
        Ok(Self { container, count, firsts, columns, keys })
    }

    #[must_use]
    pub const fn columns(&self) -> &Columns {
        &self.columns
    }

    #[must_use]
    pub const fn count(&self) -> u32 {
        self.count
    }

    pub fn place(&self, io: Io<'_>, row: u32) -> Result<Option<Place>, Failure> {
        if row >= self.count {
            return Ok(None);
        }
        Ok(self.places(io, row..row.saturating_add(1))?.pop())
    }

    pub fn places(&self, io: Io<'_>, rows: Range<u32>) -> Result<Vec<Place>, Failure> {
        Ok(self.keyed(io, rows)?.into_iter().map(|keyed| keyed.place).collect())
    }

    pub fn keyed(&self, io: Io<'_>, rows: Range<u32>) -> Result<Vec<Keyed>, Failure> {
        let rows = rows.start.min(self.count)..rows.end.min(self.count);
        let bytes = self.container.read(
            io,
            "rows",
            u64::from(rows.start).saturating_mul(ROW)..u64::from(rows.end).saturating_mul(ROW),
        )?;
        let split = |row: &[u8; 36]| {
            let (place, key) = row.split_first_chunk::<20>().unwrap_or((&[0; 20], &[]));
            Keyed { place: Place::decoded(place), key: key.first_chunk::<16>().copied().unwrap_or_default() }
        };
        Ok(bytes.as_chunks::<36>().0.iter().map(split).collect())
    }

    pub fn rows_of(&self, io: Io<'_>, content: u32) -> Result<Range<u32>, Failure> {
        let first = self.firsts.partition_point(|held| *held < content).saturating_sub(1);
        let last = self.firsts.partition_point(|held| *held <= content);
        let from = thin(first).saturating_mul(RANGE);
        let places = self.places(io, from..thin(last).saturating_mul(RANGE))?;
        let sound = (first..last).all(|block| {
            let offset = block.saturating_sub(first).saturating_mul(at(RANGE));
            let expected = self.firsts.get(block).copied();
            expected.is_some_and(|expected| places.get(offset).is_some_and(|place| place.content == expected))
        });
        if !sound {
            return Err(self.container.damaged());
        }
        let start = places.partition_point(|place| place.content < content);
        let end = places.partition_point(|place| place.content <= content);
        Ok(from.saturating_add(thin(start))..from.saturating_add(thin(end)))
    }
}
