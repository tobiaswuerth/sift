use std::io::Read;
use std::mem;

use sift_core::num::{far, wide};
use sift_core::place::Place;
use sift_core::text::Kind;
use sift_proto::block::MOST_BLOCK_BYTES;

use super::flow::{OpenPictures, shown};
use super::held::{HeldText, repeated_bytes};
use super::inline::repeated;
use super::styles::{OpenStyles, StyleFamily};
use crate::blocks::Blocks;
use crate::fault::ConvertFault;
use crate::grid::bundle::{Bundle, Tabled};
use crate::grid::hidden::Hidden;
use crate::grid::merges::{Area, LaidMerges};
use crate::grid::naming::sheet_name;
use crate::grid::reference::{LAST_COLUMN, LAST_ROW, Spot};
use crate::grid::shown::{Datum, Shown};
use crate::office::illustrations::Illustrations;
use crate::office::xml::{Events, Namespace, Tag};

const COLUMN_HOLDERS: &[&str] = &["table-columns", "table-column-group", "table-header-columns"];
const ROW_GROUPS: &[&str] = &["table-rows", "table-row-group", "table-header-rows"];
const OUT_OF_SIGHT: &[&str] = &["collapse", "filter"];
const OPEN_WRITER: &str = "a spreadsheet";

struct OpenSheet<'s> {
    name: String,
    styles: &'s OpenStyles,
    blocks: &'s mut Blocks,
    pictures: &'s mut Illustrations,
    hidden: Hidden,
    merges: LaidMerges,
    bundle: Bundle,
    declared: u32,
    row: u32,
}

struct OpenCell {
    first: u32,
    last: u32,
    text: String,
    across: u32,
    down: u32,
}

impl OpenCell {
    fn weight(&self) -> usize {
        let copies = self.last.saturating_sub(self.first).saturating_add(1);
        self.text.len().saturating_mul(far(u64::from(copies)))
    }

    fn merged(&self, first: Spot) -> Option<Area> {
        let last = Spot { row: first.row.saturating_add(self.down), column: first.column.saturating_add(self.across) };
        (first != last).then_some(Area { first, last })
    }
}

pub(super) fn read<R: Read>(
    events: &mut Events<R>,
    styles: &OpenStyles,
    blocks: &mut Blocks,
    pictures: &mut Illustrations,
) -> Result<(), ConvertFault> {
    while let Some(child) = events.child()? {
        if !child.is(Namespace::OpenTable, "table") || styles.hides(StyleFamily::Table, &child) {
            events.skip()?;
            continue;
        }
        let name = sheet_name(child.attribute(Namespace::OpenTable, "name").unwrap_or_default());
        let mut sheet = OpenSheet {
            name,
            styles,
            blocks: &mut *blocks,
            pictures: &mut *pictures,
            hidden: Hidden::default(),
            merges: LaidMerges::written_by(OPEN_WRITER),
            bundle: Bundle::default(),
            declared: 0,
            row: 0,
        };
        sheet.read(events)?;
        let tables = mem::take(&mut sheet.bundle).finish(sheet.merges.held())?;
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
            } else if child.is(Namespace::OpenTable, "shapes") {
                shown(events, self.styles, &HeldText::default(), OpenPictures::PassedOver, self.pictures)?;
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
        let cells = self.read_cells(events, first)?;
        if cells.is_empty() {
            return Ok(());
        }
        if self.row > LAST_ROW {
            return Err(self.refused(&format!("holds more than {LAST_ROW} rows")));
        }
        let bytes = cells.iter().fold(0_usize, |total, cell| total.saturating_add(cell.weight()));
        repeated_bytes(bytes, times)?;
        for row in first..=self.row {
            let values = self.lay(&cells, row)?;
            if values.is_empty() {
                continue;
            }
            let tables = self.bundle.add(Shown { row, values }, self.merges.held())?;
            self.publish(&tables)?;
        }
        Ok(())
    }

    fn read_cells<R: Read>(&mut self, events: &mut Events<R>, row: u32) -> Result<Vec<OpenCell>, ConvertFault> {
        let mut cells = Vec::new();
        let mut bytes = 0_usize;
        let mut column = 0_u32;
        while let Some(child) = events.child()? {
            let first = column.saturating_add(1);
            column = column.saturating_add(repeats(&child, "number-columns-repeated"));
            if !child.is(Namespace::OpenTable, "table-cell") {
                events.skip()?;
                continue;
            }
            let mut pictures = Illustrations::default();
            let text = shown(events, self.styles, &HeldText::default(), OpenPictures::PassedOver, &mut pictures)?;
            let seen = |sheet: &Self| (first..=column.min(LAST_COLUMN)).any(|seen| !sheet.hidden.holds(seen));
            if pictures.parts().next().is_some() && seen(self) {
                pictures.parts().for_each(|part| self.pictures.show(part));
            }
            if text.is_empty() {
                continue;
            }
            let reach = |name: &str| repeats(&child, name).saturating_sub(1);
            let (across, down) = (reach("number-columns-spanned"), reach("number-rows-spanned"));
            let cell = OpenCell { first, last: column, text, across, down };
            bytes = bytes.saturating_add(cell.weight());
            if column > LAST_COLUMN || wide(bytes) > MOST_BLOCK_BYTES {
                return Err(self.refused(&format!("holds more in row {row} than one block of the converter carries")));
            }
            if seen(self) {
                cells.push(cell);
            }
        }
        Ok(cells)
    }

    fn lay(&mut self, cells: &[OpenCell], row: u32) -> Result<Vec<Datum>, ConvertFault> {
        let mut values = Vec::new();
        for cell in cells {
            for column in cell.first..=cell.last {
                values.extend(self.datum(cell, Spot { row, column })?);
            }
        }
        Ok(values)
    }

    fn datum(&mut self, cell: &OpenCell, spot: Spot) -> Result<Option<Datum>, ConvertFault> {
        if self.hidden.holds(spot.column) {
            return Ok(None);
        }
        if let Some(area) = cell.merged(spot) {
            self.merges.lay(area, &self.name)?;
        } else if self.merges.covered(spot) {
            return Ok(None);
        }
        Ok(Some(Datum { column: spot.column, text: cell.text.clone() }))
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
