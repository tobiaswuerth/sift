use std::fmt::Display;

use crate::blocks::{MOST_TEXT, TOO_MUCH_TEXT};
use crate::fault::ConvertFault;

const CUT_ROWS: usize = 64;
const CUT_BYTES: usize = 64 << 10;
pub(crate) const MOST_COLUMNS: usize = 1 << 14;
const MOST_HELD: usize = 1 << 20;
pub(crate) const TOO_WIDE: &str = "a table holds more columns than the converter reads";
const TOO_MANY_HELD: &str = "a table's merged cells keep more cells together than the converter reads at once";
const MOST_SPAN: usize = 1 << 14;

pub(crate) struct Cell {
    pub(crate) text: String,
    pub(crate) wide: usize,
    pub(crate) tall: usize,
}

#[derive(Default)]
pub(crate) struct Table {
    header: Vec<Cell>,
    body: Vec<Vec<Cell>>,
    bytes: usize,
    cells: usize,
    covered: usize,
}

impl Table {
    pub(crate) fn push(&mut self, cells: Vec<Cell>) -> Result<Option<String>, ConvertFault> {
        if cells.len() > MOST_COLUMNS {
            return Err(ConvertFault::Refused(TOO_WIDE.to_owned()));
        }
        if cells.is_empty() {
            return Ok(None);
        }
        let bytes = cost(&cells);
        let reach = cells.iter().map(|cell| cell.tall.saturating_sub(1)).max().unwrap_or(0);
        if self.header.is_empty() {
            (self.cells, self.header, self.bytes, self.covered) = (cells.len(), cells, bytes, reach);
            return Ok(None);
        }
        let full = filled(self.body.len(), self.bytes.saturating_add(bytes));
        let finished = (full && self.covered == 0 && !self.body.is_empty()).then(|| self.cut());
        self.hold(cells.len(), bytes)?;
        self.body.push(cells);
        self.covered = self.covered.saturating_sub(1).max(reach);
        Ok(finished)
    }

    pub(crate) const fn weight(&self) -> usize {
        self.cells.saturating_mul(size_of::<Cell>()).saturating_add(self.bytes)
    }

    fn hold(&mut self, cells: usize, bytes: usize) -> Result<(), ConvertFault> {
        self.cells = self.cells.saturating_add(cells);
        self.bytes = self.bytes.saturating_add(bytes);
        if self.cells > MOST_HELD {
            return Err(ConvertFault::Refused(TOO_MANY_HELD.to_owned()));
        }
        if self.bytes > MOST_TEXT {
            return Err(ConvertFault::Refused(TOO_MUCH_TEXT.to_owned()));
        }
        Ok(())
    }

    pub(crate) fn finish(self) -> Option<String> {
        (!self.header.is_empty()).then(|| self.rendered())
    }

    fn cut(&mut self) -> String {
        let rendered = self.rendered();
        self.body.clear();
        self.header.iter_mut().for_each(|cell| cell.tall = 1);
        (self.cells, self.bytes) = (self.header.len(), cost(&self.header));
        rendered
    }

    fn rendered(&self) -> String {
        let merged = self.header.iter().chain(self.body.iter().flatten()).any(|cell| cell.wide > 1 || cell.tall > 1);
        if merged { self.html() } else { self.markdown() }
    }

    fn markdown(&self) -> String {
        let line = |row: &Vec<Cell>| {
            let cells: Vec<String> = row.iter().map(|cell| inline(&cell.text).replace('|', "\\|")).collect();
            format!("| {} |", cells.join(" | "))
        };
        let rule = format!("| {} |", vec!["---"; self.header.len()].join(" | "));
        let mut lines = vec![line(&self.header), rule];
        lines.extend(self.body.iter().map(line));
        lines.join("\n")
    }

    fn html(&self) -> String {
        let line = |row: &Vec<Cell>| format!("<tr>{}</tr>", row.iter().map(html_cell).collect::<String>());
        let mut lines = vec!["<table>".to_owned(), line(&self.header)];
        lines.extend(self.body.iter().map(line));
        lines.push("</table>".to_owned());
        lines.join("\n")
    }
}

pub(crate) const fn filled(rows: usize, bytes: usize) -> bool {
    rows >= CUT_ROWS || bytes > CUT_BYTES
}

fn cost(cells: &[Cell]) -> usize {
    cells.iter().fold(0_usize, |total, cell| total.saturating_add(cell.text.len()))
}

pub(crate) fn weight(cells: &[Cell]) -> usize {
    size_of_val(cells).saturating_add(cost(cells))
}

pub(crate) fn inline(text: &str) -> String {
    let mut line = String::with_capacity(text.len());
    for word in text.split_whitespace() {
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    line
}

fn html_cell(cell: &Cell) -> String {
    let attribute = |name: &str, value: usize| if value > 1 { format!(" {name}=\"{value}\"") } else { String::new() };
    let text = inline(&cell.text)
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;");
    format!("<td{}{}>{text}</td>", attribute("colspan", cell.wide), attribute("rowspan", cell.tall))
}

pub(crate) fn span(value: Option<&str>) -> Result<usize, ConvertFault> {
    let Some(text) = value else { return Ok(1) };
    let unreadable = |reason: &dyn Display| {
        ConvertFault::Refused(format!("a table names the span `{text}`, which the converter cannot read: {reason}"))
    };
    let span = text.trim().parse::<usize>().map_err(|error| unreadable(&error))?;
    if (1..=MOST_SPAN).contains(&span) {
        return Ok(span);
    }
    Err(unreadable(&format_args!("a span runs from 1 to {MOST_SPAN}")))
}
