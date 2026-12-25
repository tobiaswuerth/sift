use std::collections::BTreeMap;
use std::iter;

use sift_core::num::thin;

use crate::table::{Cell, MOST_COLUMNS};

use super::items::{Attachment, Item, WordRow, WordTable};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Vertical {
    Alone,
    Restart,
    Continue,
}

pub(super) struct Square {
    pub(super) cell: Cell,
    pub(super) vertical: Vertical,
}

impl Square {
    pub(super) const fn new() -> Self {
        Self { cell: Cell { text: String::new(), wide: 1, tall: 1 }, vertical: Vertical::Alone }
    }
}

#[derive(Default)]
pub(super) struct RowDraft {
    squares: Vec<Square>,
    turns: u32,
    attachments: Vec<Attachment>,
    pub(super) deleted: bool,
    skipped: usize,
}

impl RowDraft {
    pub(super) fn add(&mut self, mut square: Square, items: Vec<Item>) {
        let mut texts = Vec::new();
        self.turns = self.turns.max(items.iter().fold(0, |crossed, item| crossed.saturating_add(turns(item))));
        for item in items {
            self.absorb(item, &mut texts);
        }
        square.cell.text = texts.join(" ");
        self.squares.push(square);
    }

    pub(super) const fn delete(&mut self) {
        self.deleted = true;
    }

    pub(super) fn begin_after(&mut self, columns: usize) {
        self.skipped = columns.min(MOST_COLUMNS);
    }

    fn attach(&mut self, attachment: Attachment, texts: &mut Vec<String>) {
        match attachment {
            Attachment::Picture(described) => texts.push(described),
            Attachment::Note(_) | Attachment::TextBox(_) | Attachment::Shown(_) | Attachment::Enclosed(_) => {
                self.attachments.push(attachment);
            }
        }
    }

    fn absorb(&mut self, item: Item, texts: &mut Vec<String>) {
        match item {
            Item::Paragraph(paragraph) => {
                texts.extend(paragraph.parts.into_iter().chain(iter::once(paragraph.text)));
                for attachment in paragraph.attachments {
                    self.attach(attachment, texts);
                }
            }
            Item::Table(table) => {
                for row in table.rows {
                    texts.extend(row.cells.into_iter().map(|cell| cell.text));
                    self.attachments.extend(row.attachments);
                }
            }
        }
    }
}

fn turns(item: &Item) -> u32 {
    match item {
        Item::Paragraph(paragraph) => thin(paragraph.parts.len()),
        Item::Table(table) => table.rows.iter().fold(0, |crossed, row| crossed.saturating_add(row.turns)),
    }
}

struct Anchor {
    row: usize,
    cell: usize,
}

#[derive(Default)]
pub(super) struct TableDraft {
    anchors: BTreeMap<usize, Anchor>,
    rows: Vec<WordRow>,
}

impl TableDraft {
    pub(super) fn push(&mut self, draft: RowDraft) {
        let mut column = draft.skipped;
        if draft.deleted {
            draft.squares.iter().for_each(|square| column = self.forget(square, column));
            return;
        }
        let mut cells = Vec::new();
        if column > 0 && !draft.squares.is_empty() {
            self.release(0, column);
            cells.push(Cell { text: String::new(), wide: column, tall: 1 });
        }
        for square in draft.squares {
            let end = column.saturating_add(square.cell.wide);
            self.settle(square, column, &mut cells);
            column = end;
        }
        self.rows.push(WordRow { cells, turns: draft.turns, attachments: draft.attachments });
    }

    pub(super) fn finish(mut self) -> WordTable {
        if self.rows.iter().flat_map(|row| &row.cells).all(|cell| cell.text.trim().is_empty()) {
            self.rows.iter_mut().for_each(|row| row.cells.clear());
        }
        WordTable { rows: self.rows }
    }

    fn settle(&mut self, square: Square, column: usize, cells: &mut Vec<Cell>) {
        if square.vertical == Vertical::Continue && self.goes_on(column) {
            return;
        }
        self.release(column, column.saturating_add(square.cell.wide));
        if square.vertical != Vertical::Alone {
            self.anchors.insert(column, Anchor { row: self.rows.len(), cell: cells.len() });
        }
        cells.push(square.cell);
    }

    fn forget(&mut self, square: &Square, column: usize) -> usize {
        let end = column.saturating_add(square.cell.wide);
        if square.vertical != Vertical::Continue {
            self.release(column, end);
        }
        end
    }

    fn goes_on(&mut self, column: usize) -> bool {
        let Some((first, anchor)) = self.anchors.range(..=column).next_back() else { return false };
        let held = self.rows.get_mut(anchor.row).and_then(|row| row.cells.get_mut(anchor.cell));
        let Some(cell) = held.filter(|cell| first.saturating_add(cell.wide) > column) else { return false };
        if *first == column {
            cell.tall = cell.tall.saturating_add(1);
        }
        true
    }

    fn release(&mut self, from: usize, to: usize) {
        let covered: Vec<usize> = self.anchors.range(from..to).map(|(column, _)| *column).collect();
        for column in covered {
            self.anchors.remove(&column);
        }
    }
}
