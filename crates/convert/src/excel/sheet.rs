use std::io::Read;

use sift_core::num::wide;
use sift_core::place::Place;
use sift_core::text::Kind;
use sift_proto::block::MOST_BLOCK_BYTES;

use super::cell::{Address, Book, shown};
use super::reference::{row, spot};
use super::{columns, merged};
use crate::blocks::Blocks;
use crate::fault::ConvertFault;
use crate::grid::bundle::{Bundle, Tabled};
use crate::grid::hidden::Hidden;
use crate::grid::merges::{Cover, Merges};
use crate::grid::reference::{LAST_COLUMN, LAST_ROW, Spot};
use crate::grid::shown::{Datum, Shown};
use crate::office::package::{OfficeFile, PartEvents};
use crate::office::xml::{Events, Namespace, Tag};

const EXCEL: &str = "Excel";

#[derive(Default)]
struct Covering {
    hidden: Hidden,
    merges: Merges,
}

struct Stream<'s> {
    name: &'s str,
    book: &'s Book<'s>,
    hidden: &'s Hidden,
    merges: &'s Merges,
    cover: Cover<'s>,
    bundle: Bundle,
    blocks: &'s mut Blocks,
    last: u32,
}

pub(super) fn read(
    package: &mut OfficeFile<'_>,
    part: &str,
    name: &str,
    book: &Book<'_>,
    blocks: &mut Blocks,
) -> Result<(), ConvertFault> {
    let outline = outline(package, part, name)?;
    let mut events = worksheet(package, part, name)?;
    let mut stream = Stream {
        name,
        book,
        hidden: &outline.hidden,
        merges: &outline.merges,
        cover: outline.merges.cover(),
        bundle: Bundle::default(),
        blocks,
        last: 0,
    };
    while let Some(child) = events.child()? {
        if child.is(Namespace::Sheet, "sheetData") {
            stream.read_rows(&mut events)?;
        } else {
            events.skip()?;
        }
    }
    stream.finish()
}

fn worksheet<'p, 'a>(
    package: &'p mut OfficeFile<'a>,
    part: &str,
    name: &str,
) -> Result<PartEvents<'p, 'a>, ConvertFault> {
    let mut events = package.part(part)?;
    if events.root()?.is(Namespace::Sheet, "worksheet") {
        return Ok(events);
    }
    Err(ConvertFault::Refused(format!("the workbook's sheet `{name}` is not a worksheet")))
}

fn outline(package: &mut OfficeFile<'_>, part: &str, name: &str) -> Result<Covering, ConvertFault> {
    let mut events = worksheet(package, part, name)?;
    let mut outline = Covering::default();
    while let Some(child) = events.child()? {
        if child.is(Namespace::Sheet, "cols") {
            columns::read(&mut outline.hidden, &mut events)?;
        } else if child.is(Namespace::Sheet, "mergeCells") {
            merged::read(&mut outline.merges, &mut events, name)?;
        } else {
            events.skip()?;
        }
    }
    outline.hidden.settle();
    outline.merges.settle(name, EXCEL)?;
    Ok(outline)
}

impl Stream<'_> {
    fn read_rows<R: Read>(&mut self, events: &mut Events<R>) -> Result<(), ConvertFault> {
        while let Some(child) = events.child()? {
            if child.is(Namespace::Sheet, "row") {
                self.read_row(events, &child)?;
            } else {
                events.skip()?;
            }
        }
        Ok(())
    }

    fn read_row<R: Read>(&mut self, events: &mut Events<R>, element: &Tag) -> Result<(), ConvertFault> {
        let number = self.number(element)?;
        if element.flagged(Namespace::Unbound, "hidden") {
            self.cover.pass(number, self.hidden);
            return events.skip();
        }
        self.cover.enter(number, self.hidden);
        let values = self.read_cells(events, number)?;
        if values.is_empty() {
            return Ok(());
        }
        let tables = self.bundle.add(Shown { row: number, values }, self.merges)?;
        self.publish(&tables)
    }

    fn number(&mut self, element: &Tag) -> Result<u32, ConvertFault> {
        let refused = |reason: String| ConvertFault::Refused(format!("the sheet `{}` {reason}", self.name));
        let number = match element.attribute(Namespace::Unbound, "r") {
            Some(written) => row(written)
                .ok_or_else(|| refused(format!("names the row `{written}`, which the converter cannot read")))?,
            None => self
                .last
                .checked_add(1)
                .filter(|next| *next <= LAST_ROW)
                .ok_or_else(|| refused(format!("holds more than {LAST_ROW} rows")))?,
        };
        if number <= self.last {
            return Err(refused(format!("lists row {number} after row {}", self.last)));
        }
        self.last = number;
        Ok(number)
    }

    fn read_cells<R: Read>(&self, events: &mut Events<R>, number: u32) -> Result<Vec<Datum>, ConvertFault> {
        let mut values = Vec::new();
        let mut column = 0_u32;
        let mut bytes = 0_usize;
        while let Some(child) = events.child()? {
            if !child.is(Namespace::Sheet, "c") {
                events.skip()?;
                continue;
            }
            let found = position(&child, self.name, number, column)?;
            column = found.column;
            if self.hidden.holds(found.column) || self.cover.covered(found) {
                events.skip()?;
                continue;
            }
            let Some(text) = shown(events, &child, self.book, &Address { sheet: self.name, spot: found })? else {
                continue;
            };
            bytes = bytes.saturating_add(text.len());
            if wide(bytes) > MOST_BLOCK_BYTES {
                return Err(ConvertFault::Refused(format!(
                    "row {number} of sheet `{}` holds more text than one block of the converter carries",
                    self.name
                )));
            }
            values.push(Datum { column: found.column, text });
        }
        Ok(values)
    }

    fn publish(&mut self, tables: &[Tabled]) -> Result<(), ConvertFault> {
        let place = |table: &Tabled| Place::Sheet { name: self.name.to_owned(), first: table.first, last: table.last };
        tables.iter().try_for_each(|table| self.blocks.push(Kind::Table, &table.text, place(table)).map(drop))
    }

    fn finish(mut self) -> Result<(), ConvertFault> {
        let tables = std::mem::take(&mut self.bundle).finish(self.merges)?;
        self.publish(&tables)
    }
}

fn position(element: &Tag, sheet: &str, number: u32, column: u32) -> Result<Spot, ConvertFault> {
    let refused = |reason: String| ConvertFault::Refused(format!("the sheet `{sheet}` {reason}"));
    let Some(written) = element.attribute(Namespace::Unbound, "r") else {
        let next = column.checked_add(1).filter(|next| *next <= LAST_COLUMN);
        let next = next.ok_or_else(|| refused(format!("holds more than {LAST_COLUMN} cells in row {number}")))?;
        return Ok(Spot { row: number, column: next });
    };
    let unreadable = || refused(format!("names the cell `{written}` in row {number}, which the converter cannot read"));
    let found = spot(written).filter(|found| found.row == number).ok_or_else(unreadable)?;
    if found.column <= column {
        return Err(refused(format!("lists the cell {found} after another cell of its row to its right")));
    }
    Ok(found)
}
