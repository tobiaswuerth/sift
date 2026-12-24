use sift_core::place::Place;
use sift_core::text::Kind;

use crate::archive::Archive;
use crate::blocks::Blocks;
use crate::fault::ConvertFault;
use crate::office::illustrations::{Illustrated, Illustrations};
use crate::table::{Cell, Table};

use super::items::{Attachment, Item, Paragraph, WordRow, WordTable};
use super::notes::Notes;

const FIRST_PAGE: u32 = 1;

pub(super) struct Flow<'n> {
    blocks: Blocks,
    pictures: Illustrations,
    page: u32,
    fresh: bool,
    notes: &'n Notes,
    starts: Vec<bool>,
    section: usize,
}

impl<'n> Flow<'n> {
    pub(super) fn new(notes: &'n Notes, starts: Vec<bool>) -> Self {
        let (blocks, pictures) = (Blocks::default(), Illustrations::default());
        Self { blocks, pictures, page: FIRST_PAGE, fresh: true, notes, starts, section: 0 }
    }

    pub(super) fn place(&mut self, item: &Item) -> Result<(), ConvertFault> {
        match item {
            Item::Paragraph(paragraph) => self.paragraph(paragraph),
            Item::Table(table) => self.table(table),
        }
    }

    pub(super) fn note(&mut self, text: &str) -> Result<(), ConvertFault> {
        self.add(Kind::Paragraph, text, self.page)
    }

    pub(super) fn finish(self, package: Archive<'_>) -> Illustrated<'_> {
        Illustrated { blocks: self.blocks.finish(), pictures: self.pictures, package: Some(package) }
    }

    fn paragraph(&mut self, paragraph: &Paragraph) -> Result<(), ConvertFault> {
        if paragraph.before && !self.fresh {
            self.turn(1);
        }
        for part in &paragraph.parts {
            self.add(paragraph.kind, part, self.page)?;
            self.turn(1);
        }
        self.add(paragraph.kind, &paragraph.text, self.page)?;
        self.attach(&paragraph.attachments)?;
        if paragraph.closes {
            self.section = self.section.saturating_add(1);
            self.turn(u32::from(self.starts.get(self.section).is_none_or(|starts| *starts)));
        }
        Ok(())
    }

    fn table(&mut self, table: &WordTable) -> Result<(), ConvertFault> {
        let mut rows = Table::default();
        let mut begun = None;
        for row in &table.rows {
            self.turn(row.turns);
            let first = *begun.get_or_insert(self.page);
            if let Some(chunk) = rows.push(cells(row))? {
                self.add(Kind::Table, &chunk, first)?;
                begun = Some(self.page);
            }
        }
        if let Some(chunk) = rows.finish()? {
            self.add(Kind::Table, &chunk, begun.unwrap_or(self.page))?;
        }
        table.rows.iter().try_for_each(|row| self.attach(&row.attachments))
    }

    fn attach(&mut self, attachments: &[Attachment]) -> Result<(), ConvertFault> {
        let notes = self.notes;
        for attachment in attachments {
            match attachment {
                Attachment::Note(mark) => notes.items(mark).iter().try_for_each(|item| self.place(item))?,
                Attachment::TextBox(items) => items.iter().try_for_each(|item| self.place(item))?,
                Attachment::Picture(described) => self.add(Kind::Paragraph, described, self.page)?,
                Attachment::Shown(part) => self.pictures.show(part),
                Attachment::Enclosed(part) => self.pictures.enclose(part),
            }
        }
        Ok(())
    }

    fn add(&mut self, kind: Kind, text: &str, page: u32) -> Result<(), ConvertFault> {
        if self.blocks.push(kind, text, Place::Page(page))? {
            self.fresh = false;
        }
        Ok(())
    }

    const fn turn(&mut self, count: u32) {
        if count > 0 {
            self.page = self.page.saturating_add(count);
            self.fresh = true;
        }
    }
}

fn cells(row: &WordRow) -> Vec<Cell> {
    row.cells.iter().map(|cell| Cell { text: cell.text.clone(), wide: cell.wide, tall: cell.tall }).collect()
}
