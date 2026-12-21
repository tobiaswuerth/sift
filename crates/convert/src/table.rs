use std::fmt::Display;

use crate::fault::ConvertFault;

const CUT_ROWS: usize = 64;
const CUT_BYTES: usize = 64 << 10;
const MOST_COLUMNS: usize = 1 << 14;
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
    covered: usize,
}

impl Table {
    pub(crate) fn push(&mut self, cells: Vec<Cell>) -> Result<Option<String>, ConvertFault> {
        if cells.len() > MOST_COLUMNS {
            return Err(ConvertFault::Refused("a table holds more columns than the converter reads".to_owned()));
        }
        if cells.is_empty() {
            return Ok(None);
        }
        let bytes = cost(&cells);
        let reach = cells.iter().map(|cell| cell.tall.saturating_sub(1)).max().unwrap_or(0);
        if self.header.is_empty() {
            (self.header, self.bytes, self.covered) = (cells, bytes, reach);
            return Ok(None);
        }
        let full = filled(self.body.len(), self.bytes.saturating_add(bytes));
        let finished = (full && self.covered == 0 && !self.body.is_empty()).then(|| self.cut());
        self.body.push(cells);
        self.bytes = self.bytes.saturating_add(bytes);
        self.covered = self.covered.saturating_sub(1).max(reach);
        Ok(finished)
    }

    pub(crate) fn finish(self) -> Option<String> {
        (!self.header.is_empty()).then(|| self.rendered())
    }

    fn cut(&mut self) -> String {
        let rendered = self.rendered();
        self.body.clear();
        self.header.iter_mut().for_each(|cell| cell.tall = 1);
        self.bytes = cost(&self.header);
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

fn inline(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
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
