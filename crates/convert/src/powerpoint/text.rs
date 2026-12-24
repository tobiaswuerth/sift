use std::io::Read;

use crate::fault::ConvertFault;
use crate::office::xml::{Events, Namespace};
use crate::table::{Cell, MOST_COLUMNS, TOO_WIDE, Table, span};

pub(super) struct SlideLine {
    pub(super) text: String,
    pub(super) bullet: bool,
}

pub(super) fn tables<R: Read>(events: &mut Events<R>) -> Result<Vec<String>, ConvertFault> {
    let mut rows = Table::default();
    let mut tables = Vec::new();
    while let Some(child) = events.child()? {
        if child.is(Namespace::Drawing, "tr") {
            tables.extend(rows.push(row(events)?)?);
        } else {
            events.skip()?;
        }
    }
    tables.extend(rows.finish()?);
    Ok(tables)
}

fn row<R: Read>(events: &mut Events<R>) -> Result<Vec<Cell>, ConvertFault> {
    let mut cells = Vec::new();
    while let Some(child) = events.child()? {
        if !child.is(Namespace::Drawing, "tc") {
            events.skip()?;
            continue;
        }
        let covered = child.flagged(Namespace::Unbound, "hMerge") || child.flagged(Namespace::Unbound, "vMerge");
        let wide = span(child.attribute(Namespace::Unbound, "gridSpan"))?;
        let tall = span(child.attribute(Namespace::Unbound, "rowSpan"))?;
        let text = cell_text(events)?;
        if cells.len() >= MOST_COLUMNS {
            return Err(ConvertFault::Refused(TOO_WIDE.to_owned()));
        }
        if !covered {
            cells.push(Cell { text, wide, tall });
        }
    }
    Ok(cells)
}

fn cell_text<R: Read>(events: &mut Events<R>) -> Result<String, ConvertFault> {
    let mut text = String::new();
    while let Some(child) = events.child()? {
        if child.is(Namespace::Drawing, "txBody") {
            lines(events, &mut |line| {
                append(&mut text, line.text.trim());
                Ok(())
            })?;
        } else {
            events.skip()?;
        }
    }
    Ok(text)
}

fn append(text: &mut String, said: &str) {
    if !said.is_empty() && !text.is_empty() {
        text.push(' ');
    }
    text.push_str(said);
}

pub(super) fn lines<R: Read>(
    events: &mut Events<R>,
    found: &mut dyn FnMut(SlideLine) -> Result<(), ConvertFault>,
) -> Result<(), ConvertFault> {
    while let Some(child) = events.child()? {
        if child.is(Namespace::Drawing, "p") {
            found(line(events)?)?;
        } else {
            events.skip()?;
        }
    }
    Ok(())
}

fn line<R: Read>(events: &mut Events<R>) -> Result<SlideLine, ConvertFault> {
    let mut line = SlideLine { text: String::new(), bullet: false };
    while let Some(child) = events.child()? {
        match child.name() {
            "pPr" if child.space() == Namespace::Drawing => {
                line.bullet = child.attribute(Namespace::Unbound, "lvl").is_some();
                read_bullet(events, &mut line)?;
            }
            "r" | "fld" if child.space() == Namespace::Drawing => read_run(events, &mut line.text)?,
            "br" if child.space() == Namespace::Drawing => {
                line.text.push('\n');
                events.skip()?;
            }
            _ => events.skip()?,
        }
    }
    Ok(line)
}

fn read_bullet<R: Read>(events: &mut Events<R>, line: &mut SlideLine) -> Result<(), ConvertFault> {
    while let Some(child) = events.child()? {
        match child.name() {
            "buChar" | "buAutoNum" if child.space() == Namespace::Drawing => line.bullet = true,
            "buNone" if child.space() == Namespace::Drawing => line.bullet = false,
            _ => {}
        }
        events.skip()?;
    }
    Ok(())
}

fn read_run<R: Read>(events: &mut Events<R>, text: &mut String) -> Result<(), ConvertFault> {
    while let Some(child) = events.child()? {
        if child.is(Namespace::Drawing, "t") {
            text.push_str(&events.passage()?);
        } else {
            events.skip()?;
        }
    }
    Ok(())
}
