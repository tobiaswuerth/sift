use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::io::Read;

use super::columns::Hidden;
use super::reference::{Spot, spot};
use crate::fault::ConvertFault;
use crate::office::xml::{Events, Namespace, Tag};

const MOST_MERGES: usize = 1 << 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Area {
    pub(crate) first: Spot,
    pub(crate) last: Spot,
}

impl fmt::Display for Area {
    fn fmt(&self, shown: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(shown, "{}:{}", self.first, self.last)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct End {
    row: u32,
    column: u32,
}

#[derive(Default)]
struct Active {
    by_column: BTreeMap<u32, Area>,
    ending: BTreeSet<End>,
}

impl Active {
    fn retire(&mut self, row: u32) {
        while let Some(end) = self.ending.first().copied().filter(|end| end.row < row) {
            self.ending.remove(&end);
            self.by_column.remove(&end.column);
        }
    }

    fn admit(&mut self, area: Area) {
        self.by_column.insert(area.first.column, area);
        self.ending.insert(End { row: area.last.row, column: area.first.column });
    }

    fn covering(&self, column: u32) -> Option<&Area> {
        self.by_column.range(..=column).next_back().map(|(_, area)| area).filter(|area| area.last.column >= column)
    }

    fn overlapping(&self, area: &Area) -> Option<&Area> {
        let after = self.by_column.range(area.first.column..).next().map(|(_, held)| held);
        self.covering(area.first.column).or_else(|| after.filter(|held| held.first.column <= area.last.column))
    }
}

#[derive(Default)]
pub(crate) struct Merges {
    areas: Vec<Area>,
}

impl Merges {
    pub(super) fn read<R: Read>(&mut self, events: &mut Events<R>, sheet: &str) -> Result<(), ConvertFault> {
        while let Some(child) = events.child()? {
            if child.is(Namespace::Sheet, "mergeCell") {
                self.hold(area(&child, sheet)?, sheet)?;
            }
            events.skip()?;
        }
        Ok(())
    }

    pub(crate) fn hold(&mut self, area: Area, sheet: &str) -> Result<(), ConvertFault> {
        if self.areas.len() >= MOST_MERGES {
            return Err(ConvertFault::Refused(format!(
                "the sheet `{sheet}` merges more than {MOST_MERGES} ranges, more than the converter reads"
            )));
        }
        self.areas.push(area);
        Ok(())
    }

    pub(super) fn settle(&mut self, sheet: &str) -> Result<(), ConvertFault> {
        self.areas.sort_unstable();
        let mut active = Active::default();
        for area in &self.areas {
            active.retire(area.first.row);
            if let Some(held) = active.overlapping(area) {
                return Err(ConvertFault::Refused(format!(
                    "the sheet `{sheet}` merges the overlapping ranges {held} and {area}, which Excel does not write"
                )));
            }
            active.admit(*area);
        }
        Ok(())
    }

    pub(crate) fn anchored(&self, row: u32) -> &[Area] {
        let start = self.areas.partition_point(|area| area.first.row < row);
        let end = self.areas.partition_point(|area| area.first.row <= row);
        self.areas.get(start..end).unwrap_or_default()
    }

    pub(super) fn cover(&self) -> Cover<'_> {
        Cover { areas: &self.areas, next: 0, active: Active::default() }
    }
}

pub(super) struct Cover<'m> {
    areas: &'m [Area],
    next: usize,
    active: Active,
}

impl Cover<'_> {
    pub(super) fn enter(&mut self, row: u32, hidden: &Hidden) {
        self.advance(row, |area| !hidden.holds(area.first.column));
    }

    pub(super) fn pass(&mut self, row: u32, hidden: &Hidden) {
        self.advance(row, |area| area.first.row != row && !hidden.holds(area.first.column));
    }

    fn advance(&mut self, row: u32, anchored: impl Fn(&Area) -> bool) {
        self.active.retire(row);
        while let Some(area) = self.areas.get(self.next).filter(|area| area.first.row <= row) {
            self.next = self.next.saturating_add(1);
            if area.last.row >= row && anchored(area) {
                self.active.admit(*area);
            }
        }
    }

    pub(super) fn covered(&self, spot: Spot) -> bool {
        self.active.covering(spot.column).is_some_and(|area| area.first != spot)
    }
}

fn area(element: &Tag, sheet: &str) -> Result<Area, ConvertFault> {
    let refused = |reason: String| ConvertFault::Refused(format!("the sheet `{sheet}` {reason}"));
    let written = element.attribute(Namespace::Unbound, "ref").map(str::trim).filter(|written| !written.is_empty());
    let written = written.ok_or_else(|| refused("names a merged range that has no reference".to_owned()))?;
    let (start, end) = written
        .split_once(':')
        .ok_or_else(|| refused(format!("names a merged range `{written}` that is not a range")))?;
    let unreadable = || refused(format!("names the merged range `{written}`, which the converter cannot read"));
    let start = spot(start).ok_or_else(unreadable)?;
    let end = spot(end).ok_or_else(unreadable)?;
    Ok(Area {
        first: Spot { row: start.row.min(end.row), column: start.column.min(end.column) },
        last: Spot { row: start.row.max(end.row), column: start.column.max(end.column) },
    })
}
