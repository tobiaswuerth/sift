use std::mem;

use sift_core::text::Kind;

use super::markup::Began;
use crate::blocks::{MOST_PIECES, TOO_MANY_PIECES};
use crate::fault::ConvertFault;
use crate::table::{Cell, MOST_COLUMNS, TOO_WIDE, Table, filled, shown_span};

const HEADER_CELL: &str = "th";

pub(super) struct Said {
    pub(super) kind: Option<Kind>,
    pub(super) text: String,
}

pub(super) struct SaidCell {
    held: Vec<Said>,
    paragraph: bool,
    header: bool,
    wide: usize,
    tall: usize,
}

enum GridShape {
    Undecided(Vec<Vec<SaidCell>>),
    Tabled(Table),
    Layout,
}

pub(super) struct Grid {
    shape: GridShape,
    row: Vec<SaidCell>,
    cell: Option<SaidCell>,
    headed: bool,
    several: bool,
    pieces: usize,
    bytes: usize,
}

impl SaidCell {
    pub(super) fn of(element: &Began<'_>) -> Self {
        let [wide, tall] = ["colspan", "rowspan"].map(|name| shown_span(element.attribute(name)));
        Self { held: Vec::new(), paragraph: false, header: element.name.eq_ignore_ascii_case(HEADER_CELL), wide, tall }
    }

    fn hold(&mut self, said: Said) -> bool {
        let block = matches!(said.kind, Some(Kind::Heading(_) | Kind::Item | Kind::Table));
        let several = said.kind == Some(Kind::Paragraph) && mem::replace(&mut self.paragraph, true);
        self.held.push(said);
        block || several
    }

    fn bytes(&self) -> usize {
        self.held.iter().fold(size_of::<Self>(), |total, said| total.saturating_add(said.text.len()))
    }

    fn flattened(self) -> Cell {
        let texts: Vec<String> = self.held.into_iter().map(|said| said.text).collect();
        Cell { text: texts.join(" ").trim().to_owned(), wide: self.wide, tall: self.tall }
    }
}

impl Grid {
    pub(super) const fn new() -> Self {
        let shape = GridShape::Undecided(Vec::new());
        Self { shape, row: Vec::new(), cell: None, headed: false, several: false, pieces: 0, bytes: 0 }
    }

    pub(super) const fn flattens(&self) -> bool {
        match self.shape {
            GridShape::Undecided(_) => self.headed,
            GridShape::Tabled(_) => true,
            GridShape::Layout => false,
        }
    }

    pub(super) fn weight(&self) -> usize {
        match &self.shape {
            GridShape::Undecided(rows) => self.pieces.max(rows.len()),
            GridShape::Tabled(_) | GridShape::Layout => self.pieces,
        }
    }

    pub(super) fn hold(&mut self, said: Said) -> Vec<Said> {
        let Some(cell) = self.cell.as_mut().filter(|_| !matches!(self.shape, GridShape::Layout)) else {
            return vec![said];
        };
        self.pieces = self.pieces.saturating_add(1);
        if cell.hold(said) && !self.flattens() { self.released() } else { Vec::new() }
    }

    pub(super) fn open_cell(&mut self, cell: SaidCell) -> Result<(), ConvertFault> {
        self.close_cell()?;
        self.headed |= cell.header;
        self.cell = Some(cell);
        Ok(())
    }

    pub(super) fn close_cell(&mut self) -> Result<(), ConvertFault> {
        let Some(cell) = self.cell.take() else { return Ok(()) };
        if self.row.len() >= MOST_COLUMNS {
            return Err(ConvertFault::Refused(TOO_WIDE.to_owned()));
        }
        self.row.push(cell);
        Ok(())
    }

    pub(super) fn end_row(&mut self) -> Result<Vec<Said>, ConvertFault> {
        self.close_cell()?;
        let row = mem::take(&mut self.row);
        if row.is_empty() {
            return Ok(Vec::new());
        }
        match &mut self.shape {
            GridShape::Layout => Ok(Vec::new()),
            GridShape::Tabled(table) => {
                self.pieces = 0;
                Ok(cut_by(table, row)?.into_iter().collect())
            }
            GridShape::Undecided(rows) if rows.len() >= MOST_PIECES => {
                Err(ConvertFault::Refused(TOO_MANY_PIECES.to_owned()))
            }
            GridShape::Undecided(rows) => {
                self.several |= row.len() > 1;
                self.bytes = row.iter().fold(self.bytes, |total, cell| total.saturating_add(cell.bytes()));
                rows.push(row);
                let below = rows.len().saturating_sub(1);
                if self.several && below > 0 && filled(below, self.bytes) { self.tabled() } else { Ok(Vec::new()) }
            }
        }
    }

    pub(super) fn finish(mut self) -> Result<Vec<Said>, ConvertFault> {
        let mut given = self.end_row()?;
        if let GridShape::Undecided(rows) = &self.shape {
            let one = !self.several || rows.len() < 2;
            given.extend(if one { self.released() } else { self.tabled()? });
        }
        if let GridShape::Tabled(table) = self.shape {
            given.extend(table.finish()?.map(table_piece));
        }
        Ok(given)
    }

    fn released(&mut self) -> Vec<Said> {
        self.pieces = 0;
        let rows = undecided(mem::replace(&mut self.shape, GridShape::Layout));
        let ended = rows.into_iter().flatten().chain(mem::take(&mut self.row)).flat_map(|cell| cell.held);
        let open = self.cell.as_mut().map_or_default(|cell| mem::take(&mut cell.held));
        ended.chain(open).collect()
    }

    fn tabled(&mut self) -> Result<Vec<Said>, ConvertFault> {
        let (mut table, mut given) = (Table::default(), Vec::new());
        for row in undecided(mem::replace(&mut self.shape, GridShape::Layout)) {
            given.extend(cut_by(&mut table, row)?);
        }
        self.pieces = 0;
        self.shape = GridShape::Tabled(table);
        Ok(given)
    }
}

fn undecided(shape: GridShape) -> Vec<Vec<SaidCell>> {
    if let GridShape::Undecided(rows) = shape { rows } else { Vec::new() }
}

fn cut_by(table: &mut Table, row: Vec<SaidCell>) -> Result<Option<Said>, ConvertFault> {
    Ok(table.push(row.into_iter().map(SaidCell::flattened).collect())?.map(table_piece))
}

const fn table_piece(text: String) -> Said {
    Said { kind: Some(Kind::Table), text }
}
