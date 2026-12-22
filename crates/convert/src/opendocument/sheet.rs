use std::io::Read;
use std::mem;

use sift_core::num::{far, wide};
use sift_core::place::Place;
use sift_core::text::Kind;
use sift_proto::block::MOST_BLOCK_BYTES;

use super::flow::shown;
use super::inline::repeated;
use super::styles::{OpenStyles, StyleFamily};
use crate::blocks::{Blocks, MOST_TEXT, TOO_MUCH_TEXT};
use crate::fault::ConvertFault;
use crate::grid::bundle::{Bundle, Datum, Shown, Tabled};
use crate::grid::hidden::Hidden;
use crate::grid::merges::{Area, LaidAreas, Merges};
use crate::grid::reference::{LAST_COLUMN, LAST_ROW, Spot};
use crate::office::xml::{Events, Namespace, Tag};

const COLUMN_HOLDERS: &[&str] = &["table-columns", "table-column-group", "table-header-columns"];
const ROW_GROUPS: &[&str] = &["table-rows", "table-row-group", "table-header-rows"];
const OUT_OF_SIGHT: &[&str] = &["collapse", "filter"];
const OPEN_WRITER: &str = "a spreadsheet";

struct OpenSheet<'s> {
    name: String,
    styles: &'s OpenStyles,
    blocks: &'s mut Blocks,
    hidden: Hidden,
    merges: Merges,
    laid: LaidAreas,
    bundle: Bundle,
    declared: u32,
    row: u32,
}

struct SheetRow {
    values: Vec<Datum>,
    merged: Vec<Area>,
    bytes: usize,
}

pub(super) fn read<R: Read>(
    events: &mut Events<R>,
    styles: &OpenStyles,
    blocks: &mut Blocks,
) -> Result<(), ConvertFault> {
    while let Some(child) = events.child()? {
        if !child.is(Namespace::OpenTable, "table") || styles.hides(StyleFamily::Table, &child) {
            events.skip()?;
            continue;
        }
        let name = child.attribute(Namespace::OpenTable, "name").unwrap_or_default().to_owned();
        let mut sheet = OpenSheet {
            name,
            styles,
            blocks: &mut *blocks,
            hidden: Hidden::default(),
            merges: Merges::default(),
            laid: LaidAreas::written_by(OPEN_WRITER),
            bundle: Bundle::default(),
            declared: 0,
            row: 0,
        };
        sheet.read(events)?;
        let tables = mem::take(&mut sheet.bundle).finish(&sheet.merges)?;
        sheet.publish(&tables)?;
    }
    Ok(())
}

impl OpenSheet<'_> {
    fn read<R: Read>(&mut self, events: &mut Events<R>) -> Result<(), ConvertFault> {
        while let Some(child) = events.child()? {
            let grouped = |names: &[&str]| child.space() == Namespace::OpenTable && names.contains(&child.name());
            if child.is(Namespace::OpenTable, "table-column") {
                self.declare(&child)?;
                events.skip()?;
            } else if child.is(Namespace::OpenTable, "table-row") {
                self.read_row(events, &child)?;
            } else if grouped(COLUMN_HOLDERS) || grouped(ROW_GROUPS) {
                self.read(events)?;
            } else {
                events.skip()?;
            }
        }
        Ok(())
    }

    fn declare(&mut self, column: &Tag) -> Result<(), ConvertFault> {
        let first = self.declared.saturating_add(1);
        self.declared = self.declared.saturating_add(repeats(column, "number-columns-repeated"));
        if unseen(column) { self.hidden.hide(first, self.declared) } else { Ok(()) }
    }

    fn read_row<R: Read>(&mut self, events: &mut Events<R>, element: &Tag) -> Result<(), ConvertFault> {
        let times = repeats(element, "number-rows-repeated");
        let first = self.row.saturating_add(1);
        self.row = self.row.saturating_add(times);
        if unseen(element) {
            return events.skip();
        }
        let read = self.read_cells(events, first)?;
        if read.values.is_empty() {
            return Ok(());
        }
        if self.row > LAST_ROW {
            return Err(self.refused(&format!("holds more than {LAST_ROW} rows")));
        }
        if read.bytes.saturating_mul(far(u64::from(times))) > MOST_TEXT {
            return Err(ConvertFault::Refused(TOO_MUCH_TEXT.to_owned()));
        }
        for area in read.merged {
            self.merges.hold(area, &self.name)?;
        }
        for row in first..=self.row {
            let tables = self.bundle.add(Shown { row, values: read.values.clone() }, &self.merges)?;
            self.publish(&tables)?;
        }
        Ok(())
    }

    fn read_cells<R: Read>(&mut self, events: &mut Events<R>, row: u32) -> Result<SheetRow, ConvertFault> {
        let mut read = SheetRow { values: Vec::new(), merged: Vec::new(), bytes: 0 };
        let mut column = 0_u32;
        while let Some(child) = events.child()? {
            let times = repeats(&child, "number-columns-repeated");
            let first = column.saturating_add(1);
            column = column.saturating_add(times);
            let text =
                if child.is(Namespace::OpenTable, "table-cell") { shown(events, self.styles)? } else { String::new() };
            if !child.is(Namespace::OpenTable, "table-cell") {
                events.skip()?;
            }
            if text.is_empty() {
                continue;
            }
            read.bytes = read.bytes.saturating_add(text.len().saturating_mul(far(u64::from(times))));
            if column > LAST_COLUMN || wide(read.bytes) > MOST_BLOCK_BYTES {
                return Err(self.refused(&format!("holds more in row {row} than one block of the converter carries")));
            }
            self.lay(&child, Spot { row, column: first }, column)?;
            let seen = (first..=column).filter(|seen| !self.hidden.holds(*seen));
            read.values.extend(seen.map(|seen| Datum { column: seen, text: text.clone() }));
            read.merged.extend(merged(&child, Spot { row, column: first }).filter(|_| !self.hidden.holds(first)));
        }
        Ok(read)
    }

    fn lay(&mut self, cell: &Tag, first: Spot, last: u32) -> Result<(), ConvertFault> {
        for column in first.column..=last {
            let spot = Spot { row: first.row, column };
            if let Some(area) = self.laid.under(spot) {
                let said = format!(
                    "holds a value in {spot} under the merged range {area}, which {OPEN_WRITER} does not write"
                );
                return Err(self.refused(&said));
            }
        }
        merged(cell, first).map_or(Ok(()), |area| self.laid.lay(area, &self.name))
    }

    fn publish(&mut self, tables: &[Tabled]) -> Result<(), ConvertFault> {
        let place = |table: &Tabled| Place::Sheet { name: self.name.clone(), first: table.first, last: table.last };
        tables.iter().try_for_each(|table| self.blocks.push(Kind::Table, &table.text, place(table)).map(drop))
    }

    fn refused(&self, reason: &str) -> ConvertFault {
        ConvertFault::Refused(format!("the sheet `{}` {reason}", self.name))
    }
}

fn repeats(element: &Tag, name: &str) -> u32 {
    repeated(element, Namespace::OpenTable, name)
}

fn unseen(element: &Tag) -> bool {
    element.attribute(Namespace::OpenTable, "visibility").is_some_and(|visibility| OUT_OF_SIGHT.contains(&visibility))
}

fn merged(cell: &Tag, first: Spot) -> Option<Area> {
    let reach = |name: &str| repeats(cell, name).saturating_sub(1);
    let (across, down) = (reach("number-columns-spanned"), reach("number-rows-spanned"));
    let last = Spot { row: first.row.saturating_add(down), column: first.column.saturating_add(across) };
    (across > 0 || down > 0).then_some(Area { first, last })
}
