use std::ops::Range;

use sift_core::fields::date_like;
use sift_core::filter::{ValueKind, numeric, value_kind, value_sorting};
use sift_core::num::{at, thin, wide};
use sift_core::wire::Writer;
use sift_store::failure::Failure;
use sift_store::spool::Spool;

use crate::columns::{COLUMN_ROWS, ColumnClass, ColumnKind, ColumnRow};
use crate::frequent::{Commonest, Frequent};

pub(crate) struct ColumnSections<'a> {
    pub(crate) values: Spool<'a>,
    pub(crate) heads: Spool<'a>,
    pub(crate) directory: Vec<u8>,
}

struct ColumnEntry {
    name: String,
    kind: ColumnKind,
    distinct: u64,
    held: u32,
    heads: Range<u64>,
    values: Range<u64>,
    listed: Commonest,
}

struct FieldBuild {
    name: String,
    heads_start: u64,
    values_start: u64,
    pending: Vec<ColumnRow>,
    held: u32,
    reached: u32,
    frequent: Frequent,
    numbers: bool,
    dates: bool,
}

struct BlockSummary {
    class: ColumnClass,
    min: String,
    max: String,
}

#[derive(Clone, Copy)]
enum ColumnEdge {
    Low,
    High,
}

pub(crate) struct ColumnsBuilder<'a> {
    values: Spool<'a>,
    heads: Spool<'a>,
    entries: Vec<ColumnEntry>,
    current: Option<FieldBuild>,
}

impl<'a> ColumnsBuilder<'a> {
    pub(crate) const fn begin(values: Spool<'a>, heads: Spool<'a>) -> Self {
        Self { values, heads, entries: Vec::new(), current: None }
    }

    pub(crate) fn start(&mut self, name: &str) {
        let field = FieldBuild {
            name: name.to_owned(),
            heads_start: self.heads.written(),
            values_start: self.values.written(),
            pending: Vec::new(),
            held: 0,
            reached: 0,
            frequent: Frequent::default(),
            numbers: true,
            dates: true,
        };
        self.current = Some(field);
    }

    pub(crate) fn push(&mut self, held: ColumnRow) -> Result<(), Failure> {
        let Some(field) = self.current.as_mut() else { return Ok(()) };
        note_row(field, &held.values);
        field.pending.push(held);
        if field.pending.len() == at(COLUMN_ROWS) {
            flush_rows(self)?;
        }
        Ok(())
    }

    pub(crate) fn finish_field(&mut self) -> Result<(), Failure> {
        flush_rows(self)?;
        let Some(field) = self.current.take().filter(|field| field.held > 0) else { return Ok(()) };
        let kind = kind_of(&field);
        let entries = &mut self.entries;
        entries.push(ColumnEntry {
            name: field.name,
            kind,
            distinct: field.frequent.distinct(),
            held: field.held,
            heads: field.heads_start..self.heads.written(),
            values: field.values_start..self.values.written(),
            listed: field.frequent.listed(),
        });
        Ok(())
    }

    pub(crate) fn finish(self) -> ColumnSections<'a> {
        let mut writer = Writer::default();
        writer.number(wide(self.entries.len()));
        for entry in &self.entries {
            writer.text(&entry.name);
            writer.byte(entry.kind.tag());
            writer.number(entry.distinct);
            writer.number(u64::from(entry.held));
            writer.number(entry.heads.start);
            writer.number(entry.heads.end.saturating_sub(entry.heads.start));
            writer.number(entry.values.start);
            writer.number(entry.values.end.saturating_sub(entry.values.start));
            entry.listed.write(&mut writer);
        }
        ColumnSections { values: self.values, heads: self.heads, directory: writer.finish() }
    }
}

fn note_row(field: &mut FieldBuild, values: &[String]) {
    for value in values {
        field.frequent.add(value);
        field.numbers = field.numbers && numeric(value);
        field.dates = field.dates && date_like(value);
    }
}

const fn kind_of(field: &FieldBuild) -> ColumnKind {
    if field.numbers {
        ColumnKind::Number
    } else if field.dates {
        ColumnKind::Date
    } else {
        ColumnKind::Text
    }
}

fn class_of(value: &str) -> ColumnClass {
    match value_kind(value) {
        ValueKind::Decimal => ColumnClass::Decimal,
        ValueKind::Float => ColumnClass::Float,
        ValueKind::Date => ColumnClass::Date,
        ValueKind::Text => ColumnClass::Text,
    }
}

fn extreme(values: &[&str], class: ColumnClass, edge: ColumnEdge) -> String {
    let order = |one: &&str, next: &&str| match class {
        ColumnClass::Mixed => one.cmp(next),
        ColumnClass::Decimal | ColumnClass::Float | ColumnClass::Date | ColumnClass::Text => value_sorting(one, next),
    };
    let chosen = match edge {
        ColumnEdge::Low => values.iter().copied().min_by(order),
        ColumnEdge::High => values.iter().copied().max_by(order),
    };
    chosen.unwrap_or_default().to_owned()
}

fn summarized(pending: &[ColumnRow]) -> BlockSummary {
    let values: Vec<&str> = pending.iter().flat_map(|held| held.values.iter().map(String::as_str)).collect();
    let alike = |one, next| if one == next { one } else { ColumnClass::Mixed };
    let class = values.iter().map(|value| class_of(value)).reduce(alike).unwrap_or(ColumnClass::Mixed);
    let min = extreme(&values, class, ColumnEdge::Low);
    let max = extreme(&values, class, ColumnEdge::High);
    BlockSummary { class, min, max }
}

fn flush_rows(builder: &mut ColumnsBuilder<'_>) -> Result<(), Failure> {
    let ColumnsBuilder { values, heads, current, .. } = builder;
    let Some(field) = current.as_mut() else { return Ok(()) };
    let pending = std::mem::take(&mut field.pending);
    let (Some(first), Some(last)) = (pending.first(), pending.last()) else { return Ok(()) };
    let span = Range { start: first.row, end: last.row.saturating_add(1) };
    let summary = summarized(&pending);
    let bytes = payload(&pending, &span);
    let offset = values.written();
    values.append(&bytes)?;
    let mut head = Writer::default();
    head.byte(summary.class.tag());
    head.number(u64::from(span.start.saturating_sub(field.reached)));
    head.number(wide(span.len()));
    head.number(offset);
    head.number(wide(bytes.len()));
    head.text(&summary.min);
    head.text(&summary.max);
    heads.append(&head.finish())?;
    field.held = field.held.saturating_add(thin(pending.len()));
    field.reached = span.end;
    Ok(())
}

fn payload(pending: &[ColumnRow], span: &Range<u32>) -> Vec<u8> {
    let mut writer = Writer::default();
    if pending.len() < span.len() {
        let mut next = span.start;
        for held in pending {
            writer.number(u64::from(held.row.saturating_sub(next)));
            next = held.row.saturating_add(1);
        }
    }
    for held in pending {
        writer.number(wide(held.values.len()));
        for value in &held.values {
            writer.text(value);
        }
    }
    writer.finish()
}
