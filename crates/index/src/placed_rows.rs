use std::ops::Range;

use sift_core::word_places::WordPlace;
use sift_store::failure::Failure;

use crate::packed_places::unpack;
use crate::place_lots::PlaceReader;
use crate::survey::Survey;

pub(crate) struct AskedEntry {
    pub(crate) entry: u64,
    pub(crate) lot: u64,
    pub(crate) nth: usize,
}

pub struct RowPlaces {
    places: Vec<WordPlace>,
    spans: Vec<Range<usize>>,
}

impl RowPlaces {
    pub(crate) fn read(
        reader: &PlaceReader<'_>,
        mut asked: Vec<AskedEntry>,
        rows: usize,
        survey: &Survey,
    ) -> Result<Self, Failure> {
        asked.sort_unstable_by_key(|one| one.entry);
        let mut numbers: Vec<u64> = asked.iter().map(|one| one.lot).collect();
        numbers.dedup();
        let lots = reader.lots(&numbers)?;
        for lot in &lots {
            survey.add_bytes(lot.length());
            survey.note_read();
        }
        let (mut places, mut spans) = (Vec::new(), vec![0..0; rows]);
        let mut asked = asked.into_iter().peekable();
        reader.walk(&lots, &mut |entry, packed| {
            let start = places.len();
            let wanted = asked.peek().is_some_and(|one| one.entry == entry);
            unpack(packed, |place| places.extend(wanted.then_some(place)))?;
            while let Some(span) = asked.next_if(|one| one.entry == entry).and_then(|one| spans.get_mut(one.nth)) {
                *span = start..places.len();
            }
            Ok(())
        })?;
        if asked.peek().is_some() { Err(reader.container.damaged()) } else { Ok(Self { places, spans }) }
    }

    #[must_use]
    pub fn of(&self, nth: usize) -> &[WordPlace] {
        self.spans.get(nth).and_then(|span| self.places.get(span.clone())).unwrap_or_default()
    }
}
