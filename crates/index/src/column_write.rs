use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::ops::Range;

use sift_core::fields::{date_like, number_like};
use sift_core::filter::{ValueKind, value_kind, value_order};
use sift_core::num::{at, wide};
use sift_core::wire::Writer;
use sift_store::failure::Failure;
use sift_store::spool::Spool;

use crate::columns::{COLUMN_DISTINCT_LIMIT, COLUMN_ROWS, ColumnClass, ColumnKind};

pub(crate) struct ColumnSections<'a> {
    pub(crate) values: Spool<'a>,
    pub(crate) heads: Spool<'a>,
    pub(crate) directory: Vec<u8>,
}

struct ColumnEntry {
    name: String,
    kind: ColumnKind,
    distinct: u64,
    blocks: u32,
    heads: Range<u64>,
    values: Range<u64>,
}

struct FieldBuild {
    name: String,
    heads_start: u64,
    values_start: u64,
    lines: Vec<Vec<String>>,
    blocks: u32,
    counts: BTreeMap<String, u64>,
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
            lines: Vec::new(),
            blocks: 0,
            counts: BTreeMap::new(),
        };
        self.current = Some(field);
    }

    pub(crate) fn push(&mut self, values: &[String]) -> Result<(), Failure> {
        let Some(field) = self.current.as_mut() else { return Ok(()) };
        note_row(field, values);
        field.lines.push(values.to_vec());
        if field.lines.len() == at(COLUMN_ROWS) {
            flush_rows(self)?;
        }
        Ok(())
    }

    pub(crate) fn finish_field(&mut self) -> Result<(), Failure> {
        flush_rows(self)?;
        let Some(field) = self.current.take() else { return Ok(()) };
        if field.blocks == 0 {
            return Ok(());
        }
        let kind = kind_of(&field.counts);
        let entries = &mut self.entries;
        entries.push(ColumnEntry {
            name: field.name,
            kind,
            distinct: wide(field.counts.len()),
            blocks: field.blocks,
            heads: field.heads_start..self.heads.written(),
            values: field.values_start..self.values.written(),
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
            writer.number(u64::from(entry.blocks));
            writer.number(entry.heads.start);
            writer.number(entry.heads.end.saturating_sub(entry.heads.start));
            writer.number(entry.values.start);
            writer.number(entry.values.end.saturating_sub(entry.values.start));
        }
        ColumnSections { values: self.values, heads: self.heads, directory: writer.finish() }
    }
}

fn count_value(counts: &mut BTreeMap<String, u64>, value: &str) {
    if let Some(count) = counts.get_mut(value) {
        *count = count.saturating_add(1);
        return;
    }
    if counts.len() >= COLUMN_DISTINCT_LIMIT {
        let Some((largest, _)) = counts.last_key_value() else { return };
        if value >= largest.as_str() {
            return;
        }
        counts.pop_last();
    }
    counts.insert(value.to_owned(), 1);
}

fn note_row(field: &mut FieldBuild, values: &[String]) {
    for value in values {
        count_value(&mut field.counts, value);
    }
}

fn kind_of(counts: &BTreeMap<String, u64>) -> ColumnKind {
    if counts.keys().all(|value| number_like(value)) {
        ColumnKind::Number
    } else if counts.keys().all(|value| date_like(value)) {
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
    if class == ColumnClass::Mixed {
        let chosen = match edge {
            ColumnEdge::Low => values.iter().copied().min(),
            ColumnEdge::High => values.iter().copied().max(),
        };
        return chosen.unwrap_or_default().to_owned();
    }
    let chosen = values.iter().copied().reduce(|held, next| {
        let order = value_order(next, held);
        let better = match edge {
            ColumnEdge::Low => order == Some(Ordering::Less),
            ColumnEdge::High => order == Some(Ordering::Greater),
        };
        if better { next } else { held }
    });
    chosen.unwrap_or_default().to_owned()
}

fn summarized(lines: &[Vec<String>]) -> BlockSummary {
    let values: Vec<&str> = lines.iter().flat_map(|line| line.iter().map(String::as_str)).collect();
    let Some(first) = values.first().copied() else {
        return BlockSummary { class: ColumnClass::Empty, min: String::new(), max: String::new() };
    };
    let class = class_of(first);
    let uniform = values.iter().all(|value| class_of(value) == class);
    let class = if uniform { class } else { ColumnClass::Mixed };
    let min = extreme(&values, class, ColumnEdge::Low);
    let max = extreme(&values, class, ColumnEdge::High);
    BlockSummary { class, min, max }
}

fn flush_rows(builder: &mut ColumnsBuilder<'_>) -> Result<(), Failure> {
    let ColumnsBuilder { values, heads, current, .. } = builder;
    let Some(field) = current.as_mut() else { return Ok(()) };
    if field.lines.is_empty() {
        return Ok(());
    }
    let lines = std::mem::take(&mut field.lines);
    let summary = summarized(&lines);
    let mut payload = Writer::default();
    for line in &lines {
        payload.number(wide(line.len()));
        for value in line {
            payload.text(value);
        }
    }
    let bytes = payload.finish();
    let offset = values.written();
    values.append(&bytes)?;
    let mut head = Writer::default();
    head.number(wide(lines.len()));
    head.byte(summary.class.tag());
    head.number(offset);
    head.number(wide(bytes.len()));
    head.text(&summary.min);
    head.text(&summary.max);
    heads.append(&head.finish())?;
    field.blocks = field.blocks.saturating_add(1);
    Ok(())
}
