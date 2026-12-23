use std::mem;

use sift_core::text::Kind;

use crate::blocks::{Blocks, MOST_PIECES, TOO_MANY_PIECES};
use crate::fault::ConvertFault;
use crate::table::{Cell, MOST_COLUMNS, TOO_WIDE, Table};

#[derive(Default)]
pub(super) struct Grid {
    undecided: Vec<Vec<Cell>>,
    table: Option<Table>,
    row: Vec<Cell>,
    wide: usize,
    tall: usize,
    celled: bool,
}

impl Grid {
    pub(super) const fn celled(&self) -> bool {
        self.celled
    }

    pub(super) const fn open_cell(&mut self, wide: usize, tall: usize) {
        (self.wide, self.tall, self.celled) = (wide, tall, true);
    }

    pub(super) fn fill(&mut self, text: &mut String) -> Result<(), ConvertFault> {
        if !mem::take(&mut self.celled) {
            return Ok(());
        }
        if self.row.len() >= MOST_COLUMNS {
            return Err(ConvertFault::Refused(TOO_WIDE.to_owned()));
        }
        self.row.push(Cell { text: mem::take(text).trim().to_owned(), wide: self.wide, tall: self.tall });
        Ok(())
    }

    pub(super) fn end_row(&mut self, blocks: &mut Blocks) -> Result<(), ConvertFault> {
        let row = mem::take(&mut self.row);
        if row.is_empty() {
            return Ok(());
        }
        if let Some(table) = &mut self.table {
            return add(table, row, blocks);
        }
        if self.undecided.len() >= MOST_PIECES {
            return Err(ConvertFault::Refused(TOO_MANY_PIECES.to_owned()));
        }
        let several = row.len() > 1 || self.undecided.first().is_some_and(|first| first.len() > 1);
        self.undecided.push(row);
        if !several || self.undecided.len() < 2 {
            return Ok(());
        }
        let mut table = Table::default();
        mem::take(&mut self.undecided).into_iter().try_for_each(|held| add(&mut table, held, blocks))?;
        self.table = Some(table);
        Ok(())
    }

    pub(super) fn finish(mut self, blocks: &mut Blocks) -> Result<(), ConvertFault> {
        self.end_row(blocks)?;
        if let Some(table) = self.table {
            return table.finish()?.map_or(Ok(()), |last| blocks.add(Kind::Table, &last).map(drop));
        }
        self.undecided.iter().flatten().try_for_each(|cell| blocks.add(Kind::Paragraph, &cell.text).map(drop))
    }
}

fn add(table: &mut Table, row: Vec<Cell>, blocks: &mut Blocks) -> Result<(), ConvertFault> {
    table.push(row)?.map_or(Ok(()), |cut| blocks.add(Kind::Table, &cut).map(drop))
}
