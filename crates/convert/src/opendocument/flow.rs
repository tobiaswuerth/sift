use std::borrow::Cow;
use std::io::Read;
use std::slice;

use sift_core::num::far;
use sift_core::text::Kind;

use super::held::{HeldText, repeated_bytes};
use super::inline::{Inline, paragraph, passed_over, repeated};
use super::label::{OpenLabel, OpenSaid};
use super::lists::OpenLists;
use super::styles::OpenStyles;
use crate::fault::ConvertFault;
use crate::numbers::led;
use crate::office::illustrations::Illustrations;
use crate::office::xml::{Events, Namespace, Tag};
use crate::table::{Cell, MOST_COLUMNS, TOO_WIDE, Table, cost, inline, span, weight};

const DEEPEST_OUTLINE: u8 = 6;
const MOST_REPEATS: u32 = 1 << 14;
const TOO_REPEATED: &str = "a table repeats a row or a cell more often than the converter reads";
const ROW_HOLDERS: &[&str] = &["table-header-rows", "table-rows", "table-row-group"];

pub(super) type OpenFound<'f> = &'f mut dyn FnMut(OpenSaid, &str) -> Result<(), ConvertFault>;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum OpenPictures {
    Told,
    PassedOver,
}

pub(super) struct OpenFlow<'s, 'f> {
    styles: &'s OpenStyles,
    held: &'s HeldText,
    found: OpenFound<'f>,
    lists: OpenLists<'s>,
}

impl<'s, 'f> OpenFlow<'s, 'f> {
    pub(super) fn new(styles: &'s OpenStyles, held: &'s HeldText, found: OpenFound<'f>) -> Self {
        Self { styles, held, found, lists: OpenLists::new(&styles.numbering) }
    }

    pub(super) fn read<R: Read>(&mut self, events: &mut Events<R>) -> Result<(), ConvertFault> {
        let mut label = OpenLabel::default();
        while let Some(child) = events.child()? {
            if OpenLabel::named(&child) {
                label.read(events, &child)?;
            } else {
                label.notice(&child);
                self.place(events, &child)?;
            }
        }
        label.asides().iter().try_for_each(|aside| (self.found)(aside.said, &aside.text))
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
            self.held.release(table.weight());
            return table.finish()?.map_or(Ok(()), |text| (self.found)(OpenSaid::Words(Kind::Table), &text));
        }
        self.lists.enter(child);
        self.read(events)?;
        self.lists.leave(child);
        Ok(())
    }

    fn say<R: Read>(&mut self, events: &mut Events<R>, element: &Tag) -> Result<(), ConvertFault> {
        let kind = match (element.name(), self.lists.is_open()) {
            ("h", _) => Kind::Heading(level(element)),
            (_, true) => Kind::Item,
            (_, false) => Kind::Paragraph,
        };
        let inline = Inline::paragraph(events, self.styles, self.held)?;
        self.held.release(inline.weight());
        let label = if inline.veiled { None } else { self.lists.label(element) };
        let label = label.filter(|_| !inline.numbered && !inline.text.trim().is_empty());
        (self.found)(OpenSaid::Words(kind), &led(label, inline.text))?;
        inline.asides.iter().try_for_each(|aside| (self.found)(aside.said, &aside.text))
    }

    fn read_rows<R: Read>(&mut self, events: &mut Events<R>, table: &mut Table) -> Result<(), ConvertFault> {
        while let Some(child) = events.child()? {
            if child.is(Namespace::OpenTable, "table-row") {
                let times = times(&child, "number-rows-repeated")?;
                let cells = self.read_cells(events)?;
                repeated_bytes(cost(&cells), times)?;
                (0..times).try_for_each(|_| self.add_row(table, &cells))?;
                self.held.release(weight(&cells));
            } else if child.space() == Namespace::OpenTable && ROW_HOLDERS.contains(&child.name()) {
                self.read_rows(events, table)?;
            } else {
                events.skip()?;
            }
        }
        Ok(())
    }

    fn add_row(&mut self, table: &mut Table, cells: &[Cell]) -> Result<(), ConvertFault> {
        self.held.release(table.weight());
        let cut = table.push(cells.iter().map(copied).collect())?;
        self.held.take(table.weight())?;
        cut.map_or(Ok(()), |cut| (self.found)(OpenSaid::Words(Kind::Table), &cut))
    }

    fn read_cells<R: Read>(&mut self, events: &mut Events<R>) -> Result<Vec<Cell>, ConvertFault> {
        let mut cells = Vec::new();
        while let Some(child) = events.child()? {
            if !child.is(Namespace::OpenTable, "table-cell") {
                events.skip()?;
                continue;
            }
            let spanned = |name: &str| span(child.attribute(Namespace::OpenTable, name));
            let (wide, tall) = (spanned("number-columns-spanned")?, spanned("number-rows-spanned")?);
            let times = times(&child, "number-columns-repeated")?;
            let mut pictures = Illustrations::default();
            let text = shown(events, self.styles, self.held, OpenPictures::Told, &mut pictures)?;
            pictures.parts().try_for_each(|part| (self.found)(OpenSaid::Shown, part))?;
            let cell = Cell { text, wide, tall };
            if cells.len().saturating_add(far(u64::from(times))) > MOST_COLUMNS {
                return Err(ConvertFault::Refused(TOO_WIDE.to_owned()));
            }
            self.held.take(repeated_bytes(weight(slice::from_ref(&cell)), times)?)?;
            cells.extend((0..times).map(|_| copied(&cell)));
        }
        Ok(cells)
    }
}

pub(super) fn shown<R: Read>(
    events: &mut Events<R>,
    styles: &OpenStyles,
    held: &HeldText,
    described: OpenPictures,
    pictures: &mut Illustrations,
) -> Result<String, ConvertFault> {
    let mut lines = String::new();
    let mut found = |said: OpenSaid, text: &str| {
        let line = match said {
            OpenSaid::Shown => {
                pictures.show(text);
                return Ok(());
            }
            OpenSaid::Picture if described == OpenPictures::PassedOver => return Ok(()),
            OpenSaid::Words(Kind::Table) => Cow::Borrowed(text),
            OpenSaid::Picture | OpenSaid::Words(_) => Cow::Owned(inline(text)),
        };
        if line.is_empty() {
            return Ok(());
        }
        let gap = if lines.is_empty() { "" } else { "\n" };
        held.take(gap.len().saturating_add(line.len()))?;
        lines.push_str(gap);
        lines.push_str(&line);
        Ok(())
    };
    OpenFlow::new(styles, held, &mut found).read(events)?;
    held.release(lines.len());
    Ok(lines)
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
