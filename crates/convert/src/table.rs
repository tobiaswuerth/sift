use std::collections::BTreeMap;

use crate::fault::ConvertFault;

const MOST_TABLE_ROWS: usize = 1 << 12;
const MOST_COLUMNS: usize = 1 << 10;
const MOST_SPAN: usize = 256;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Vertical {
    None,
    Restart,
    Continue,
}

pub(crate) struct Cell {
    pub(crate) text: String,
    pub(crate) span: usize,
    pub(crate) tall: usize,
    pub(crate) vertical: Vertical,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Anchor {
    row: usize,
    cell: usize,
}

struct Sealing {
    anchors: BTreeMap<usize, Anchor>,
    tall: BTreeMap<Anchor, usize>,
    kept: Vec<Vec<Cell>>,
}

impl Sealing {
    const fn new() -> Self {
        Self { anchors: BTreeMap::new(), tall: BTreeMap::new(), kept: Vec::new() }
    }

    fn add(&mut self, cell: Cell, column: usize, cells: &mut Vec<Cell>) {
        match cell.vertical {
            Vertical::Continue => {
                let Some(anchor) = self.anchors.get(&column).copied() else {
                    return;
                };
                let extra = self.tall.entry(anchor).or_insert(0);
                *extra = extra.saturating_add(1);
            }
            Vertical::Restart => {
                let anchor = Anchor { row: self.kept.len(), cell: cells.len() };
                for covered in column..column.saturating_add(cell.span) {
                    self.anchors.insert(covered, anchor);
                }
                cells.push(plain(cell));
            }
            Vertical::None => {
                for covered in column..column.saturating_add(cell.span) {
                    self.anchors.remove(&covered);
                }
                cells.push(plain(cell));
            }
        }
    }

    fn push_row(&mut self, cells: Vec<Cell>) {
        self.kept.push(cells);
    }

    fn rows(self) -> Vec<Vec<Cell>> {
        let Self { tall, kept, .. } = self;
        kept.into_iter()
            .enumerate()
            .map(|(row_index, row)| {
                row.into_iter()
                    .enumerate()
                    .map(|(cell_index, mut cell)| {
                        let extra = tall.get(&Anchor { row: row_index, cell: cell_index }).copied().unwrap_or(0);
                        cell.tall = cell.tall.saturating_add(extra);
                        cell
                    })
                    .collect()
            })
            .collect()
    }
}

pub(crate) struct Table {
    rows: Vec<Vec<Cell>>,
}

impl Table {
    pub(crate) const fn new() -> Self {
        Self { rows: Vec::new() }
    }

    pub(crate) fn push(&mut self, cells: Vec<Cell>) -> Result<(), ConvertFault> {
        if self.rows.len() >= MOST_TABLE_ROWS || cells.len() > MOST_COLUMNS {
            return Err(ConvertFault::Refused(
                "a table holds more rows or columns than the converter reads".to_owned(),
            ));
        }
        if cells.is_empty() {
            return Ok(());
        }
        self.rows.push(cells);
        Ok(())
    }

    pub(crate) fn sealed(self) -> Self {
        let mut sealing = Sealing::new();
        for row in self.rows {
            let mut column = 0_usize;
            let mut cells = Vec::new();
            for cell in row {
                let span = cell.span;
                sealing.add(cell, column, &mut cells);
                column = column.saturating_add(span);
            }
            sealing.push_row(cells);
        }
        Self { rows: sealing.rows() }
    }

    pub(crate) fn rendered(&self) -> String {
        if self.rows.is_empty() {
            return String::new();
        }
        let merged = self.rows.iter().flatten().any(|cell| cell.span > 1 || cell.tall > 1);
        if merged { self.html() } else { self.markdown() }
    }

    fn markdown(&self) -> String {
        let mut lines = Vec::new();
        let mut header = true;
        for row in &self.rows {
            if row.is_empty() {
                continue;
            }
            let cells: Vec<String> = row.iter().map(|cell| markdown_cell(&cell.text)).collect();
            lines.push(format!("| {} |", cells.join(" | ")));
            if header {
                let rules = vec!["---"; row.len()].join(" | ");
                lines.push(format!("| {rules} |"));
                header = false;
            }
        }
        lines.join("\n")
    }

    fn html(&self) -> String {
        let mut lines = vec!["<table>".to_owned()];
        for row in &self.rows {
            let mut line = String::new();
            for cell in row {
                line.push_str(&open_cell(cell));
            }
            let wrapped = format!("<tr>{line}</tr>");
            lines.push(wrapped);
        }
        lines.push("</table>".to_owned());
        lines.join("\n")
    }
}

fn plain(cell: Cell) -> Cell {
    Cell { text: cell.text, span: cell.span, tall: cell.tall.max(1), vertical: Vertical::None }
}

fn open_cell(cell: &Cell) -> String {
    let mut open = String::from("<td");
    for attribute in [attribute_if("colspan", cell.span), attribute_if("rowspan", cell.tall)] {
        if !attribute.is_empty() {
            open.push_str(&attribute);
        }
    }
    open.push('>');
    open.push_str(&html_cell(&cell.text));
    open.push_str("</td>");
    open
}

pub(crate) fn span(value: Option<&str>) -> Result<usize, ConvertFault> {
    let Some(text) = value else { return Ok(1) };
    let parsed = text.parse::<usize>().map_err(malformed)?;
    if parsed == 0 || parsed > MOST_SPAN {
        return Err(malformed("the span is zero or too large"));
    }
    Ok(parsed)
}

fn malformed(error: impl std::fmt::Display) -> ConvertFault {
    ConvertFault::Refused(format!("a table names a span the converter cannot read: {error}"))
}

fn inline(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn markdown_cell(text: &str) -> String {
    inline(text).replace('|', "\\|")
}

fn html_cell(text: &str) -> String {
    inline(text)
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn attribute_if(name: &str, value: usize) -> String {
    if value > 1 { format!(" {name}=\"{value}\"") } else { String::new() }
}
