use std::io::Read;

use super::bullets::{BulletLevels, SlideBullet, read_bullet};
use super::numbers::SlideNumbers;
use crate::fault::ConvertFault;
use crate::numbers::led;
use crate::office::xml::{Events, Namespace};
use crate::raised::RunHeight;
use crate::table::{Cell, MOST_COLUMNS, TOO_WIDE, Table, span};

pub(super) struct SlideLine {
    pub(super) text: String,
    pub(super) bullet: bool,
}

#[derive(Default)]
struct WrittenLine {
    text: String,
    level: Option<usize>,
    bullet: Option<SlideBullet>,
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
            lines(events, BulletLevels::default(), &mut |line| {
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
    usual: BulletLevels,
    found: &mut dyn FnMut(SlideLine) -> Result<(), ConvertFault>,
) -> Result<(), ConvertFault> {
    let (mut usual, mut numbers) = (usual, SlideNumbers::default());
    while let Some(child) = events.child()? {
        if child.is(Namespace::Drawing, "p") {
            found(numbered(line(events)?, &usual, &mut numbers))?;
        } else if child.is(Namespace::Drawing, "lstStyle") {
            usual = BulletLevels::read(events)?.over(&usual);
        } else {
            events.skip()?;
        }
    }
    Ok(())
}

fn numbered(line: WrittenLine, usual: &BulletLevels, numbers: &mut SlideNumbers) -> SlideLine {
    let WrittenLine { text, level, bullet: own } = line;
    let place = level.unwrap_or(0);
    let shown = own.as_ref().or_else(|| usual.at(place));
    let (bullet, scheme) = match shown {
        Some(SlideBullet::Counted(scheme)) => (true, Some(scheme.clone())),
        Some(SlideBullet::Sign) => (true, None),
        Some(SlideBullet::Absent) => (false, None),
        None => (level.is_some(), None),
    };
    if scheme.is_some() && text.trim().is_empty() {
        return SlideLine { text, bullet };
    }
    SlideLine { text: led(numbers.count(place, scheme), text), bullet }
}

fn line<R: Read>(events: &mut Events<R>) -> Result<WrittenLine, ConvertFault> {
    let mut line = WrittenLine::default();
    while let Some(child) = events.child()? {
        match child.name() {
            "pPr" if child.space() == Namespace::Drawing => {
                let level = child.attribute(Namespace::Unbound, "lvl");
                line.level = level.map(|level| level.trim().parse().unwrap_or(0));
                line.bullet = read_bullet(events)?;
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

fn read_run<R: Read>(events: &mut Events<R>, text: &mut String) -> Result<(), ConvertFault> {
    let mut height = RunHeight::Level;
    while let Some(child) = events.child()? {
        if child.is(Namespace::Drawing, "t") {
            let said = events.passage()?;
            text.push_str(&height.written(text, &said));
            continue;
        }
        if child.is(Namespace::Drawing, "rPr") {
            let above = child.attribute(Namespace::Unbound, "baseline").is_some_and(is_above);
            height = if above { RunHeight::Raised } else { RunHeight::Level };
        }
        events.skip()?;
    }
    Ok(())
}

fn is_above(baseline: &str) -> bool {
    baseline.trim().starts_with(|first: char| matches!(first, '1'..='9'))
}
