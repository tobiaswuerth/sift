use std::mem;

use sift_core::text::Kind;
use sift_proto::block::Piece;

use crate::blocks::Blocks;
use crate::fault::ConvertFault;
use crate::table::{Cell, MOST_COLUMNS, TOO_WIDE, Table};

const RTF_DEEPEST: u8 = 6;
const RTF_BODY_LEVEL: i32 = 9;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RtfEnding {
    Paragraph,
    Cell,
    Row,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RtfShape {
    Plain,
    Tabled,
    Listed,
    Level(i32),
    Heading(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RtfAside {
    Note,
    Picture,
}

#[derive(Default)]
pub(super) struct RtfDraft {
    blocks: Blocks,
    pub(super) text: String,
    pub(super) number: Option<String>,
    level: Option<u8>,
    listed: bool,
    tabled: bool,
    row: Vec<Cell>,
    table: Option<Table>,
    pictured: Vec<String>,
    notes: Vec<String>,
}

impl RtfDraft {
    pub(super) fn write(&mut self, text: &str) {
        if let Some(number) = self.number.take_if(|_| !text.trim().is_empty()) {
            self.text.push_str(&number);
            self.text.push(' ');
        }
        self.text.push_str(text);
    }

    pub(super) fn attach(&mut self, aside: RtfAside, text: String) {
        match aside {
            RtfAside::Picture if self.tabled => self.pictured.push(text),
            RtfAside::Picture | RtfAside::Note => self.notes.push(text),
        }
    }

    pub(super) fn shape(&mut self, shape: RtfShape) {
        match shape {
            RtfShape::Plain => (self.level, self.listed, self.tabled) = (None, false, false),
            RtfShape::Tabled => self.tabled = true,
            RtfShape::Listed => self.listed = true,
            RtfShape::Level(level) => self.level = heading(level),
            RtfShape::Heading(level) => self.level = Some(level.clamp(1, RTF_DEEPEST)),
        }
    }

    pub(super) fn end(&mut self, ending: RtfEnding) -> Result<(), ConvertFault> {
        self.number = None;
        match ending {
            RtfEnding::Paragraph if self.tabled => {
                describe(&mut self.text, &mut self.pictured);
                self.text.push('\n');
                Ok(())
            }
            RtfEnding::Paragraph => self.end_paragraph(),
            RtfEnding::Cell => self.end_cell(),
            RtfEnding::Row => self.end_row(),
        }
    }

    pub(super) fn finish(mut self) -> Result<Vec<Piece>, ConvertFault> {
        if self.tabled && !self.text.trim().is_empty() {
            self.end(RtfEnding::Cell)?;
        }
        self.end_paragraph()?;
        Ok(self.blocks.finish())
    }

    fn end_cell(&mut self) -> Result<(), ConvertFault> {
        if self.row.len() >= MOST_COLUMNS {
            return Err(ConvertFault::Refused(TOO_WIDE.to_owned()));
        }
        describe(&mut self.text, &mut self.pictured);
        let text = mem::take(&mut self.text).trim().to_owned();
        self.row.push(Cell { text, wide: 1, tall: 1 });
        Ok(())
    }

    fn end_paragraph(&mut self) -> Result<(), ConvertFault> {
        self.close_table()?;
        let kind = match (self.level, self.listed) {
            (Some(level), _) => Kind::Heading(level),
            (None, true) => Kind::Item,
            (None, false) => Kind::Paragraph,
        };
        let text = mem::take(&mut self.text);
        self.blocks.add(kind, &text)?;
        self.release()
    }

    fn release(&mut self) -> Result<(), ConvertFault> {
        let mut asides = mem::take(&mut self.pictured).into_iter().chain(mem::take(&mut self.notes));
        asides.try_for_each(|aside| self.blocks.add(Kind::Paragraph, &aside).map(drop))
    }

    fn end_row(&mut self) -> Result<(), ConvertFault> {
        let cells = mem::take(&mut self.row);
        if let Some(cut) = self.table.get_or_insert_default().push(cells)? {
            self.blocks.add(Kind::Table, &cut)?;
        }
        Ok(())
    }

    fn close_table(&mut self) -> Result<(), ConvertFault> {
        if !self.row.is_empty() {
            self.end_row()?;
        }
        let Some(table) = self.table.take() else { return Ok(()) };
        if let Some(text) = table.finish()? {
            self.blocks.add(Kind::Table, &text)?;
        }
        self.release()
    }
}

fn describe(text: &mut String, pictured: &mut Vec<String>) {
    for described in pictured.drain(..) {
        text.push('\n');
        text.push_str(&described);
    }
}

fn heading(level: i32) -> Option<u8> {
    let depth = (0..RTF_BODY_LEVEL).contains(&level).then(|| u8::try_from(level).unwrap_or(0))?;
    Some(depth.saturating_add(1).min(RTF_DEEPEST))
}
