use std::fmt::Display;
use std::iter;

use sift_core::num::wide;
use sift_proto::block::MOST_BLOCK_BYTES;

use crate::blocks::{OVERSIZE, grown};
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
            if self.covered > 0 {
                self.covered = self.covered.saturating_sub(1);
                self.body.push(cells);
            }
            return Ok(None);
        }
        let bytes = cost(&cells);
        let reach = cells.iter().map(|cell| cell.tall.saturating_sub(1)).max().unwrap_or(0);
        if self.header.is_empty() {
            (self.cells, self.header, self.bytes, self.covered) = (cells.len(), cells, bytes, reach);
            return Ok(None);
        }
        let full = filled(self.body.len(), self.bytes.saturating_add(bytes));
        let finished = (full && self.covered == 0 && !self.body.is_empty()).then(|| self.cut()).transpose()?;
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
        self.bytes = grown(self.bytes, bytes)?;
        if self.cells > MOST_HELD {
            return Err(ConvertFault::Refused(TOO_MANY_HELD.to_owned()));
        }
        Ok(())
    }

    pub(crate) fn finish(self) -> Result<Option<String>, ConvertFault> {
        (!self.header.is_empty()).then(|| self.rendered()).transpose()
    }

    fn cut(&mut self) -> Result<String, ConvertFault> {
        let rendered = self.rendered()?;
        self.body.clear();
        self.header.iter_mut().for_each(|cell| cell.tall = 1);
        (self.cells, self.bytes) = (self.header.len(), cost(&self.header));
        Ok(rendered)
    }

    fn rendered(&self) -> Result<String, ConvertFault> {
        let merged = self.rows().flatten().any(|cell| cell.wide > 1 || cell.tall > 1);
        let mut rendering = Rendering::default();
        let write = if merged { Self::write_html } else { Self::write_markdown };
        write(self, &mut rendering)?;
        Ok(rendering.text)
    }

    fn rows(&self) -> impl Iterator<Item = &Vec<Cell>> {
        iter::once(&self.header).chain(&self.body)
    }

    fn write_markdown(&self, rendering: &mut Rendering) -> Result<(), ConvertFault> {
        for (place, row) in self.rows().enumerate() {
            rendering.write(if place == 0 { "|" } else { "\n|" })?;
            for cell in row {
                rendering.write(" ")?;
                rendering.write_cell(&cell.text, piped)?;
                rendering.write(" |")?;
            }
            if place == 0 {
                rendering.write("\n|")?;
                row.iter().try_for_each(|_| rendering.write(" --- |"))?;
            }
        }
        Ok(())
    }

    fn write_html(&self, rendering: &mut Rendering) -> Result<(), ConvertFault> {
        rendering.write("<table>\n")?;
        for row in self.rows() {
            rendering.write("<tr>")?;
            for cell in row {
                rendering.write(&format!(
                    "<td{}{}>",
                    spanning("colspan", cell.wide),
                    spanning("rowspan", cell.tall)
                ))?;
                rendering.write_cell(&cell.text, escaped)?;
                rendering.write("</td>")?;
            }
            rendering.write("</tr>\n")?;
        }
        rendering.write("</table>")
    }
}

#[derive(Default)]
struct Rendering {
    text: String,
}

impl Rendering {
    fn write(&mut self, part: &str) -> Result<(), ConvertFault> {
        self.text.push_str(part);
        if wide(self.text.len()) > MOST_BLOCK_BYTES {
            return Err(ConvertFault::Refused(OVERSIZE.to_owned()));
        }
        Ok(())
    }

    fn write_cell(&mut self, cell: &str, sign: fn(char) -> Option<&'static str>) -> Result<(), ConvertFault> {
        for part in inline(cell).split_inclusive(|letter| sign(letter).is_some()) {
            self.write(part.trim_end_matches(|letter| sign(letter).is_some()))?;
            self.write(part.chars().next_back().and_then(sign).unwrap_or_default())?;
        }
        Ok(())
    }
}

fn piped(letter: char) -> Option<&'static str> {
    (letter == '|').then_some("\\|")
}

const fn escaped(letter: char) -> Option<&'static str> {
    match letter {
        '&' => Some("&amp;"),
        '<' => Some("&lt;"),
        '>' => Some("&gt;"),
        '"' => Some("&quot;"),
        '\'' => Some("&#39;"),
        _ => None,
    }
}

fn spanning(name: &str, cells: usize) -> String {
    if cells > 1 { format!(" {name}=\"{cells}\"") } else { String::new() }
}

pub(crate) const fn filled(rows: usize, bytes: usize) -> bool {
    rows >= CUT_ROWS || bytes > CUT_BYTES
}

pub(crate) fn cost(cells: &[Cell]) -> usize {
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

pub(crate) fn shown_span(value: Option<&str>) -> usize {
    let told = value.unwrap_or_default().trim();
    let told = told.strip_prefix('+').unwrap_or(told);
    let digits = told.get(..told.find(|letter: char| !letter.is_ascii_digit()).unwrap_or(told.len())).unwrap_or(told);
    if digits.is_empty() { 1 } else { digits.parse::<usize>().map_or(MOST_SPAN, |span| span.clamp(1, MOST_SPAN)) }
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
