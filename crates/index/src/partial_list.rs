use std::borrow::Cow;
use std::ops::Range;

use sift_core::num::wide;
use sift_core::rows::{RowSet, counted, occupied};
use sift_store::failure::Failure;
use sift_store::files::Io;

use crate::packed_places::{POSTING_BYTES, lot_of};
use crate::place_lots::PlaceReader;
use crate::placed_rows::{AskedEntry, RowPlaces};
use crate::rows::RANGE;
use crate::words::{List, RangeHead, Survey};

const HEADS_TOGETHER: usize = 256;
const MOST_SKIPPED: usize = 1 << 10;

pub struct PartialList {
    list: List,
    ranges: RowSet,
    rows: RowSet,
}

impl PartialList {
    #[must_use]
    pub fn unread(list: List, rows: u32) -> Self {
        Self { list, ranges: RowSet::empty(rows.div_ceil(RANGE)), rows: RowSet::empty(rows) }
    }

    #[must_use]
    pub const fn held(&self) -> u32 {
        self.list.held
    }

    #[must_use]
    pub const fn rows(&self) -> &RowSet {
        &self.rows
    }

    pub fn read_among(&mut self, io: Io<'_>, open: &RowSet, survey: &Survey) -> Result<(), Failure> {
        let Self { list, ranges, rows } = self;
        let owed = |head: &&RangeHead| !ranges.contains(head.range) && occupied(open, rows_of(head.range));
        let owed: Vec<&RangeHead> = list.heads.iter().filter(owed).collect();
        for run in owed.chunks(HEADS_TOGETHER).flat_map(|some| some.chunk_by(|one, next| beside(one, next))) {
            let Some((first, last)) = run.first().zip(run.last()) else { continue };
            let stretch = first.span.start..last.span.end;
            let read = list.stretch(io, &stretch, survey)?;
            let kept = || Cow::Borrowed(list.bytes.get(stretch.clone()).unwrap_or_default());
            let hits = read.map_or_else(kept, Cow::Owned);
            for head in run {
                let within = |place: usize| place.saturating_sub(stretch.start);
                let own = hits.get(within(head.span.start)..within(head.span.end)).unwrap_or_default();
                enter(list, head, own, rows)?;
                ranges.insert(head.range);
            }
        }
        Ok(())
    }

    pub fn places(&self, io: Io<'_>, rows: &[u32], survey: &Survey) -> Result<RowPlaces, Failure> {
        let mut asked = Vec::with_capacity(rows.len());
        let mut passed = 0_usize;
        for near in rows.chunk_by(|one, next| one / RANGE == next / RANGE) {
            let numbered = (passed..).zip(near);
            passed = passed.saturating_add(near.len());
            let Some(head) = near.first().and_then(|row| self.head_of(row / RANGE)) else { continue };
            let first = self.list.entries.first.checked_add(wide(head.span.start) / POSTING_BYTES);
            let first = first.ok_or_else(|| self.list.entries.container.damaged())?;
            let (start, lot) = (rows_of(head.range).start, lot_of(first));
            let entry = |row: u32| first.saturating_add(u64::from(counted(&self.rows, start..row)));
            let found = numbered.filter(|(_, row)| self.rows.contains(**row));
            asked.extend(found.map(|(nth, row)| AskedEntry { entry: entry(*row), lot, nth }));
        }
        let reader = PlaceReader { container: &self.list.entries.container, io };
        RowPlaces::read(&reader, asked, rows.len(), survey)
    }

    fn head_of(&self, range: u32) -> Option<&RangeHead> {
        let heads = &self.list.heads;
        heads.get(heads.partition_point(|head| head.range < range)).filter(|head| head.range == range)
    }
}

const fn rows_of(range: u32) -> Range<u32> {
    let start = range.saturating_mul(RANGE);
    start..start.saturating_add(RANGE)
}

const fn beside(one: &RangeHead, next: &RangeHead) -> bool {
    next.span.start.saturating_sub(one.span.end) <= MOST_SKIPPED
}

fn enter(list: &List, head: &RangeHead, hits: &[u8], rows: &mut RowSet) -> Result<(), Failure> {
    let pairs = hits.as_chunks::<2>().0;
    list.sound(head, pairs.iter().map(|&[_, impact]| impact).max())?;
    if !pairs.is_sorted_by(|[one, _], [next, _]| one < next) {
        return Err(list.entries.container.damaged());
    }
    let start = rows_of(head.range).start;
    for &[offset, _] in pairs {
        rows.insert(start.saturating_add(u32::from(offset)));
    }
    Ok(())
}
