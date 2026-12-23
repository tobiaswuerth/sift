use std::io::Read;

use super::reference::spot;
use crate::fault::ConvertFault;
use crate::grid::merges::{Area, Merges};
use crate::grid::reference::Spot;
use crate::office::xml::{Events, Namespace, Tag};

pub(super) fn read<R: Read>(merges: &mut Merges, events: &mut Events<R>, sheet: &str) -> Result<(), ConvertFault> {
    while let Some(child) = events.child()? {
        if child.is(Namespace::Sheet, "mergeCell") {
            merges.hold(area(&child, sheet)?, sheet)?;
        }
        events.skip()?;
    }
    Ok(())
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
