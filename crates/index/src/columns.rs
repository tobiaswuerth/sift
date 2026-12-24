use std::cmp::Ordering;
use std::ops::Range;
use std::sync::Arc;

use sift_core::filter::{Op, Operand, ValueKind, passes, value_kind, value_order};
use sift_core::num::{at, wide};
use sift_core::rows::RowSet;
use sift_core::wire::{Damaged, Reader};
use sift_store::container::Container;
use sift_store::failure::Failure;
use sift_store::files::Io;

use crate::frequent::{COUNTED, Commonest, Tallied};

pub const COLUMN_ROWS: u32 = 128;
const COLUMN_KIND_NUMBER: u8 = 0;
const COLUMN_KIND_DATE: u8 = 1;
const COLUMN_KIND_TEXT: u8 = 2;
const COLUMN_CLASS_MIXED: u8 = 1;
const COLUMN_CLASS_DECIMAL: u8 = 2;
const COLUMN_CLASS_FLOAT: u8 = 3;
const COLUMN_CLASS_DATE: u8 = 4;
const COLUMN_CLASS_TEXT: u8 = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColumnKind {
    Number,
    Date,
    Text,
}

impl ColumnKind {
    pub(crate) const fn tag(self) -> u8 {
        match self {
            Self::Number => COLUMN_KIND_NUMBER,
            Self::Date => COLUMN_KIND_DATE,
            Self::Text => COLUMN_KIND_TEXT,
        }
    }

    const fn of(tag: u8) -> Result<Self, Damaged> {
        match tag {
            COLUMN_KIND_NUMBER => Ok(Self::Number),
            COLUMN_KIND_DATE => Ok(Self::Date),
            COLUMN_KIND_TEXT => Ok(Self::Text),
            _ => Err(Damaged),
        }
    }

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Number => "number",
            Self::Date => "date",
            Self::Text => "text",
        }
    }

    #[must_use]
    pub fn joined(self, other: Self) -> Self {
        if self == other { self } else { Self::Text }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ColumnClass {
    Mixed,
    Decimal,
    Float,
    Date,
    Text,
}

impl ColumnClass {
    pub(crate) const fn tag(self) -> u8 {
        match self {
            Self::Mixed => COLUMN_CLASS_MIXED,
            Self::Decimal => COLUMN_CLASS_DECIMAL,
            Self::Float => COLUMN_CLASS_FLOAT,
            Self::Date => COLUMN_CLASS_DATE,
            Self::Text => COLUMN_CLASS_TEXT,
        }
    }

    const fn of(tag: u8) -> Result<Self, Damaged> {
        match tag {
            COLUMN_CLASS_MIXED => Ok(Self::Mixed),
            COLUMN_CLASS_DECIMAL => Ok(Self::Decimal),
            COLUMN_CLASS_FLOAT => Ok(Self::Float),
            COLUMN_CLASS_DATE => Ok(Self::Date),
            COLUMN_CLASS_TEXT => Ok(Self::Text),
            _ => Err(Damaged),
        }
    }
}

struct ColumnBlock {
    rows: Range<u32>,
    held: u32,
    class: ColumnClass,
    values: Range<u64>,
    min: String,
    max: String,
}

struct ColumnField {
    name: String,
    kind: ColumnKind,
    distinct: u64,
    held: u32,
    heads: Range<u64>,
    values: Range<u64>,
    listed: Commonest,
}

pub(crate) struct ColumnRow {
    pub(crate) row: u32,
    pub(crate) values: Vec<String>,
}

pub struct Summary<'a> {
    pub held: u32,
    pub kind: ColumnKind,
    pub distinct: u64,
    pub listed: &'a [Tallied],
}

pub struct Columns {
    container: Arc<Container>,
    rows: u32,
    fields: Vec<ColumnField>,
}

fn checked_range(start: u64, length: u64, limit: u64) -> Result<Range<u64>, Damaged> {
    let end = start.checked_add(length).ok_or(Damaged)?;
    if end > limit {
        return Err(Damaged);
    }
    Ok(start..end)
}

fn read_field(reader: &mut Reader<'_>, rows: u32, heads: u64, values: u64) -> Result<ColumnField, Damaged> {
    let name = reader.text()?.to_owned();
    let kind = ColumnKind::of(reader.byte()?)?;
    let distinct = reader.number()?;
    let held = reader.small()?;
    if held == 0 || held > rows || distinct == 0 || distinct > wide(COUNTED) {
        return Err(Damaged);
    }
    let head_start = reader.number()?;
    let head_length = reader.number()?;
    let value_start = reader.number()?;
    let value_length = reader.number()?;
    Ok(ColumnField {
        name,
        kind,
        distinct,
        held,
        heads: checked_range(head_start, head_length, heads)?,
        values: checked_range(value_start, value_length, values)?,
        listed: Commonest::read(reader, distinct)?,
    })
}

fn parsed_directory(bytes: &[u8], heads: u64, values: u64, rows: u32) -> Result<Vec<ColumnField>, Damaged> {
    let mut reader = Reader::new(bytes);
    let count = reader.number()?;
    let mut fields: Vec<ColumnField> = Vec::new();
    for _ in 0..count {
        let field = read_field(&mut reader, rows, heads, values)?;
        if fields.last().is_some_and(|before| before.name >= field.name) {
            return Err(Damaged);
        }
        fields.push(field);
    }
    if reader.is_empty() { Ok(fields) } else { Err(Damaged) }
}

impl Columns {
    pub(crate) fn open(io: Io<'_>, container: Arc<Container>, rows: u32) -> Result<Self, Failure> {
        if container.length("columns") == 0 {
            return Err(container.damaged());
        }
        let bytes = container.whole(io, "columns")?;
        let heads = container.length("column-heads");
        let values = container.length("column-values");
        let fields = parsed_directory(&bytes, heads, values, rows).map_err(|Damaged| container.damaged())?;
        Ok(Self { container, rows, fields })
    }

    #[must_use]
    pub fn names(&self) -> Vec<String> {
        self.fields.iter().map(|field| field.name.clone()).collect()
    }

    #[must_use]
    pub fn holds(&self, name: &str) -> bool {
        find_field(&self.fields, name).is_some()
    }

    pub fn present(&self, io: Io<'_>, name: &str) -> Result<Option<RowSet>, Failure> {
        let Some(field) = find_field(&self.fields, name) else { return Ok(None) };
        let mut found = RowSet::empty(self.rows);
        for block in field_blocks(self, io, field)? {
            for held in block_rows(self, io, &block)? {
                found.insert(held.row);
            }
        }
        Ok(Some(found))
    }

    pub fn matching(&self, io: Io<'_>, name: &str, op: Op, wanted: &Operand) -> Result<Option<RowSet>, Failure> {
        let Some(field) = find_field(&self.fields, name) else { return Ok(None) };
        let mut found = RowSet::empty(self.rows);
        for block in field_blocks(self, io, field)?.iter().filter(|block| block_needed(block, op, wanted)) {
            let held = block_rows(self, io, block)?;
            let passing = held.iter().filter(|one| one.values.iter().any(|value| passes(op, value, wanted)));
            passing.for_each(|passed| found.insert(passed.row));
        }
        Ok(Some(found))
    }

    #[must_use]
    pub fn summary(&self, name: &str) -> Option<Summary<'_>> {
        find_field(&self.fields, name).map(|field| Summary {
            held: field.held,
            kind: field.kind,
            distinct: field.distinct,
            listed: field.listed.values(),
        })
    }

    pub(crate) fn for_each_row(
        &self,
        io: Io<'_>,
        name: &str,
        visit: &mut dyn FnMut(ColumnRow) -> Result<(), Failure>,
    ) -> Result<(), Failure> {
        let Some(field) = find_field(&self.fields, name) else { return Ok(()) };
        for block in field_blocks(self, io, field)? {
            for held in block_rows(self, io, &block)? {
                visit(held)?;
            }
        }
        Ok(())
    }
}

fn find_field<'a>(fields: &'a [ColumnField], name: &str) -> Option<&'a ColumnField> {
    fields.binary_search_by(|field| field.name.as_str().cmp(name)).map_or(None, |place| fields.get(place))
}

fn field_blocks(columns: &Columns, io: Io<'_>, field: &ColumnField) -> Result<Vec<ColumnBlock>, Failure> {
    let bytes = columns.container.read(io, "column-heads", field.heads.clone())?;
    let blocks = decoded_blocks(&bytes, columns.rows, field).map_err(|Damaged| columns.container.damaged())?;
    Ok(blocks)
}

fn decoded_blocks(bytes: &[u8], rows: u32, field: &ColumnField) -> Result<Vec<ColumnBlock>, Damaged> {
    let mut reader = Reader::new(bytes);
    let mut found: Vec<ColumnBlock> = Vec::new();
    let (mut offset, mut reached, mut left) = (field.values.start, 0_u32, field.held);
    while left > 0 {
        let class = ColumnClass::of(reader.byte()?)?;
        let start = reached.checked_add(reader.small()?).ok_or(Damaged)?;
        let end = start.checked_add(reader.small()?).ok_or(Damaged)?;
        let held = left.min(COLUMN_ROWS);
        if reader.number()? != offset || end > rows || end.saturating_sub(start) < held {
            return Err(Damaged);
        }
        let values = checked_range(offset, reader.number()?, field.values.end)?;
        let (min, max) = (reader.text()?.to_owned(), reader.text()?.to_owned());
        (offset, reached, left) = (values.end, end, left.saturating_sub(held));
        found.push(ColumnBlock { rows: start..end, held, class, values, min, max });
    }
    if reader.is_empty() && offset == field.values.end { Ok(found) } else { Err(Damaged) }
}

fn block_rows(columns: &Columns, io: Io<'_>, block: &ColumnBlock) -> Result<Vec<ColumnRow>, Failure> {
    let bytes = columns.container.read(io, "column-values", block.values.clone())?;
    decoded_rows(&bytes, block).map_err(|Damaged| columns.container.damaged())
}

fn decoded_rows(bytes: &[u8], block: &ColumnBlock) -> Result<Vec<ColumnRow>, Damaged> {
    let mut reader = Reader::new(bytes);
    let places = decoded_places(&mut reader, block)?;
    let mut found = Vec::with_capacity(places.len());
    for row in places {
        let count = reader.small()?;
        let mut values = Vec::new();
        for _ in 0..count {
            values.push(reader.text()?.to_owned());
        }
        found.push(ColumnRow { row, values });
    }
    if reader.is_empty() { Ok(found) } else { Err(Damaged) }
}

fn decoded_places(reader: &mut Reader<'_>, block: &ColumnBlock) -> Result<Vec<u32>, Damaged> {
    let Range { start, end } = block.rows;
    if end.saturating_sub(start) == block.held {
        return Ok(block.rows.clone().collect());
    }
    let mut places = Vec::with_capacity(at(block.held));
    let mut next = start;
    for _ in 0..block.held {
        let row = next.checked_add(reader.small()?).ok_or(Damaged)?;
        next = row.checked_add(1).ok_or(Damaged)?;
        places.push(row);
    }
    if next == end { Ok(places) } else { Err(Damaged) }
}

pub(crate) fn class_of(value: &str) -> ColumnClass {
    match value_kind(value) {
        ValueKind::Decimal => ColumnClass::Decimal,
        ValueKind::Float => ColumnClass::Float,
        ValueKind::Date => ColumnClass::Date,
        ValueKind::Text => ColumnClass::Text,
    }
}

fn block_needed(block: &ColumnBlock, op: Op, wanted: &Operand) -> bool {
    match wanted {
        Operand::Quoted(text) => match block.class {
            ColumnClass::Text | ColumnClass::Mixed => {
                range_allows(op, block.min.as_str().cmp(text), block.max.as_str().cmp(text))
            }
            ColumnClass::Decimal | ColumnClass::Float | ColumnClass::Date => true,
        },
        Operand::Written(text) => {
            if op == Op::Is && text.contains('*') {
                return true;
            }
            let class = class_of(text);
            if block.class != class {
                return true;
            }
            value_order(&block.min, text)
                .zip(value_order(&block.max, text))
                .is_none_or(|(low, high)| range_allows(op, low, high))
        }
    }
}

const fn range_allows(op: Op, low: Ordering, high: Ordering) -> bool {
    match op {
        Op::Is => !matches!(low, Ordering::Greater) && !matches!(high, Ordering::Less),
        Op::Below => matches!(low, Ordering::Less),
        Op::AtMost => !matches!(low, Ordering::Greater),
        Op::Above => matches!(high, Ordering::Greater),
        Op::AtLeast => !matches!(high, Ordering::Less),
    }
}
