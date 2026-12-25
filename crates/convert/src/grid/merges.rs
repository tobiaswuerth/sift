use super::hidden::Hidden;
use super::reference::Spot;
use crate::fault::ConvertFault;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

const MOST_MERGES: usize = 1 << 18;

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

struct LaidAreas {
    active: Active,
    writer: &'static str,
}

impl LaidAreas {
    fn written_by(writer: &'static str) -> Self {
        Self { active: Active::default(), writer }
    }

    fn lay(&mut self, area: Area, sheet: &str) -> Result<(), ConvertFault> {
        self.active.retire(area.first.row);
        if let Some(held) = self.active.overlapping(&area) {
            return Err(ConvertFault::Refused(format!(
                "the sheet `{sheet}` merges the overlapping ranges {held} and {area}, which {} does not write",
                self.writer
            )));
        }
        self.active.admit(area);
        Ok(())
    }
}

#[derive(Default)]
pub(crate) struct Merges {
    areas: Vec<Area>,
}

impl Merges {
    pub(crate) fn hold(&mut self, area: Area, sheet: &str) -> Result<(), ConvertFault> {
        if self.areas.len() >= MOST_MERGES {
            return Err(ConvertFault::Refused(format!(
                "the sheet `{sheet}` merges more than {MOST_MERGES} ranges, more than the converter reads"
            )));
        }
        self.areas.push(area);
        Ok(())
    }

    pub(crate) fn settle(&mut self, sheet: &str, writer: &'static str) -> Result<(), ConvertFault> {
        self.areas.sort_unstable();
        let mut laid = LaidAreas::written_by(writer);
        self.areas.iter().try_for_each(|area| laid.lay(*area, sheet))
    }

    pub(crate) fn anchored(&self, row: u32) -> &[Area] {
        let start = self.areas.partition_point(|area| area.first.row < row);
        let end = self.areas.partition_point(|area| area.first.row <= row);
        self.areas.get(start..end).unwrap_or_default()
    }

    pub(crate) fn cover(&self) -> Cover<'_> {
        Cover { areas: &self.areas, next: 0, active: Active::default() }
    }
}

pub(crate) struct LaidMerges {
    laid: LaidAreas,
    merges: Merges,
}

impl LaidMerges {
    pub(crate) fn written_by(writer: &'static str) -> Self {
        Self { laid: LaidAreas::written_by(writer), merges: Merges::default() }
    }

    pub(crate) fn lay(&mut self, area: Area, sheet: &str) -> Result<(), ConvertFault> {
        self.laid.lay(area, sheet)?;
        self.merges.hold(area, sheet)
    }

    pub(crate) fn covered(&mut self, spot: Spot) -> bool {
        self.laid.active.retire(spot.row);
        self.laid.active.covering(spot.column).is_some()
    }

    pub(crate) const fn held(&self) -> &Merges {
        &self.merges
    }
}

pub(crate) struct Cover<'m> {
    areas: &'m [Area],
    next: usize,
    active: Active,
}

impl Cover<'_> {
    pub(crate) fn enter(&mut self, row: u32, hidden: &Hidden) {
        self.advance(row, |area| !hidden.holds(area.first.column));
    }

    pub(crate) fn pass(&mut self, row: u32, hidden: &Hidden) {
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

    pub(crate) fn covered(&self, spot: Spot) -> bool {
        self.active.covering(spot.column).is_some_and(|area| area.first != spot)
    }
}
