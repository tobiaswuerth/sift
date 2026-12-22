use std::io::Read;
use std::mem;

use sift_core::num::far;
use sift_core::text::Kind;

use super::inline::{Inline, paragraph, passed_over, repeated};
use super::styles::OpenStyles;
use crate::blocks::{MOST_TEXT, TOO_MUCH_TEXT};
use crate::fault::ConvertFault;
use crate::office::xml::{Events, Namespace, Tag};
use crate::table::{Cell, MOST_COLUMNS, TOO_WIDE, Table, span};

const DEEPEST_OUTLINE: u8 = 6;
const MOST_REPEATS: u32 = 1 << 14;
const TOO_REPEATED: &str = "a table repeats a row or a cell more often than the converter reads";
const ROW_HOLDERS: &[&str] = &["table-header-rows", "table-rows", "table-row-group"];

pub(super) type OpenFound<'f> = &'f mut dyn FnMut(Kind, &str) -> Result<(), ConvertFault>;

pub(super) struct OpenFlow<'s, 'f> {
    styles: &'s OpenStyles,
    found: OpenFound<'f>,
    listed: bool,
}

impl<'s, 'f> OpenFlow<'s, 'f> {
    pub(super) fn new(styles: &'s OpenStyles, found: OpenFound<'f>) -> Self {
        Self { styles, found, listed: false }
    }

    pub(super) fn read<R: Read>(&mut self, events: &mut Events<R>) -> Result<(), ConvertFault> {
        while let Some(child) = events.child()? {
            self.place(events, &child)?;
        }
        Ok(())
    }

    fn place<R: Read>(&mut self, events: &mut Events<R>, child: &Tag) -> Result<(), ConvertFault> {
        if passed_over(child, self.styles) {
            return events.skip();
        }
        if paragraph(child) {
            return self.say(events, child);
        }
        if child.is(Namespace::OpenTable, "table") {
            let mut table = Table::default();
            self.read_rows(events, &mut table)?;
            return table.finish().map_or(Ok(()), |text| (self.found)(Kind::Table, &text));
        }
        let listed = self.listed || child.is(Namespace::OpenText, "list");
        let outer = mem::replace(&mut self.listed, listed);
        let read = self.read(events);
        self.listed = outer;
        read
    }

    fn say<R: Read>(&mut self, events: &mut Events<R>, element: &Tag) -> Result<(), ConvertFault> {
        let kind = match (element.name(), self.listed) {
            ("h", _) => Kind::Heading(level(element)),
            (_, true) => Kind::Item,
            (_, false) => Kind::Paragraph,
        };
        let mut inline = Inline::default();
        inline.read(events, self.styles)?;
        (self.found)(kind, &inline.text)?;
        inline.asides.iter().try_for_each(|aside| (self.found)(Kind::Paragraph, aside))
    }

    fn read_rows<R: Read>(&mut self, events: &mut Events<R>, table: &mut Table) -> Result<(), ConvertFault> {
        while let Some(child) = events.child()? {
            if child.is(Namespace::OpenTable, "table-row") {
                let times = times(&child, "number-rows-repeated")?;
                let cells = self.read_cells(events)?;
                (0..times).try_for_each(|_| self.add_row(table, &cells))?;
            } else if child.space() == Namespace::OpenTable && ROW_HOLDERS.contains(&child.name()) {
                self.read_rows(events, table)?;
            } else {
                events.skip()?;
            }
        }
        Ok(())
    }

    fn add_row(&mut self, table: &mut Table, cells: &[Cell]) -> Result<(), ConvertFault> {
        let cut = table.push(cells.iter().map(copied).collect())?;
        cut.map_or(Ok(()), |cut| (self.found)(Kind::Table, &cut))
    }

    fn read_cells<R: Read>(&self, events: &mut Events<R>) -> Result<Vec<Cell>, ConvertFault> {
        let mut cells = Vec::new();
        let mut bytes = 0_usize;
        while let Some(child) = events.child()? {
            if !child.is(Namespace::OpenTable, "table-cell") {
                events.skip()?;
                continue;
            }
            let spanned = |name: &str| span(child.attribute(Namespace::OpenTable, name));
            let (wide, tall) = (spanned("number-columns-spanned")?, spanned("number-rows-spanned")?);
            let times = far(u64::from(times(&child, "number-columns-repeated")?));
            let cell = Cell { text: shown(events, self.styles)?, wide, tall };
            bytes = bytes.saturating_add(cell.text.len().saturating_mul(times));
            if cells.len().saturating_add(times) > MOST_COLUMNS {
                return Err(ConvertFault::Refused(TOO_WIDE.to_owned()));
            }
            if bytes > MOST_TEXT {
                return Err(ConvertFault::Refused(TOO_MUCH_TEXT.to_owned()));
            }
            cells.extend((0..times).map(|_| copied(&cell)));
        }
        Ok(cells)
    }
}

pub(super) fn shown<R: Read>(events: &mut Events<R>, styles: &OpenStyles) -> Result<String, ConvertFault> {
    let mut lines: Vec<String> = Vec::new();
    let mut held = 0_usize;
    let mut found = |_: Kind, text: &str| {
        if text.trim().is_empty() {
            return Ok(());
        }
        held = held.saturating_add(text.len());
        if held > MOST_TEXT {
            return Err(ConvertFault::Refused(TOO_MUCH_TEXT.to_owned()));
        }
        lines.push(text.to_owned());
        Ok(())
    };
    OpenFlow::new(styles, &mut found).read(events)?;
    Ok(lines.join("\n"))
}

fn times(element: &Tag, name: &str) -> Result<u32, ConvertFault> {
    let times = repeated(element, Namespace::OpenTable, name);
    if times > MOST_REPEATS { Err(ConvertFault::Refused(TOO_REPEATED.to_owned())) } else { Ok(times) }
}

fn copied(cell: &Cell) -> Cell {
    Cell { text: cell.text.clone(), wide: cell.wide, tall: cell.tall }
}

fn level(element: &Tag) -> u8 {
    let written =
        element.attribute(Namespace::OpenText, "outline-level").map_or(Ok(1), |level| level.trim().parse::<u8>());
    written.unwrap_or(1).clamp(1, DEEPEST_OUTLINE)
}
