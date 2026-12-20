use std::cmp::Ordering;
use std::ops::Range;
use std::sync::Arc;

use sift_core::filter::{Op, Operand, ValueKind, passes, value_kind, value_order};
use sift_core::num::{at, thin, wide};
use sift_core::rows::RowSet;
use sift_core::wire::{Damaged, Reader};
use sift_store::container::Container;
use sift_store::failure::Failure;
use sift_store::files::Io;

pub const COLUMN_ROWS: u32 = 128;
pub(crate) const COLUMN_DISTINCT_LIMIT: usize = 10_000;
const COLUMN_KIND_NUMBER: u8 = 0;
const COLUMN_KIND_DATE: u8 = 1;
const COLUMN_KIND_TEXT: u8 = 2;
const COLUMN_CLASS_EMPTY: u8 = 0;
const COLUMN_CLASS_MIXED: u8 = 1;
const COLUMN_CLASS_DECIMAL: u8 = 2;
const COLUMN_CLASS_FLOAT: u8 = 3;
const COLUMN_CLASS_DATE: u8 = 4;
const COLUMN_CLASS_TEXT: u8 = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ColumnKind {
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

    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Number => "number",
            Self::Date => "date",
            Self::Text => "text",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ColumnClass {
    Empty,
    Mixed,
    Decimal,
    Float,
    Date,
    Text,
}

impl ColumnClass {
    pub(crate) const fn tag(self) -> u8 {
        match self {
            Self::Empty => COLUMN_CLASS_EMPTY,
            Self::Mixed => COLUMN_CLASS_MIXED,
            Self::Decimal => COLUMN_CLASS_DECIMAL,
            Self::Float => COLUMN_CLASS_FLOAT,
            Self::Date => COLUMN_CLASS_DATE,
            Self::Text => COLUMN_CLASS_TEXT,
        }
    }

    const fn of(tag: u8) -> Result<Self, Damaged> {
        match tag {
            COLUMN_CLASS_EMPTY => Ok(Self::Empty),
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
    rows: u32,
    class: ColumnClass,
    values: Range<u64>,
    min: String,
    max: String,
}

struct ColumnField {
    name: String,
    kind: ColumnKind,
    distinct: u64,
    blocks: u32,
    heads: Range<u64>,
    values: Range<u64>,
}

pub struct Columns {
    container: Arc<Container>,
    rows: u32,
    fields: Vec<ColumnField>,
}

fn checked_range(start: u64, length: u64, limit: u64) -> Result<Range<u64>, Damaged> {
    let end = start.checked_add(length).ok_or(Damaged)?;
    if start > end || end > limit {
        return Err(Damaged);
    }
    Ok(start..end)
}

fn read_field(reader: &mut Reader<'_>, blocks: u32, heads: u64, values: u64) -> Result<ColumnField, Damaged> {
    let name = reader.text()?.to_owned();
    let kind = ColumnKind::of(reader.byte()?)?;
    let distinct = reader.number()?;
    let stored = reader.small()?;
    if stored != blocks || distinct > wide(COLUMN_DISTINCT_LIMIT) {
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
        blocks,
        heads: checked_range(head_start, head_length, heads)?,
        values: checked_range(value_start, value_length, values)?,
    })
}

fn parsed_directory(bytes: &[u8], heads: u64, values: u64, rows: u32) -> Result<Vec<ColumnField>, Damaged> {
    let mut reader = Reader::new(bytes);
    let blocks = rows.div_ceil(COLUMN_ROWS);
    let count = reader.number()?;
    let mut fields: Vec<ColumnField> = Vec::new();
    for _ in 0..count {
        let field = read_field(&mut reader, blocks, heads, values)?;
        if fields.last().is_some_and(|before| before.name >= field.name) {
            return Err(Damaged);
        }
        fields.push(field);
    }
    if reader.is_empty() { Ok(fields) } else { Err(Damaged) }
}

impl Columns {
    pub(crate) fn open(io: Io<'_>, container: Arc<Container>) -> Result<Self, Failure> {
        if container.length("columns") == 0 {
            if container.length("column-heads") > 0 || container.length("column-values") > 0 {
                return Err(container.damaged());
            }
            return Ok(Self { container, rows: 0, fields: Vec::new() });
        }
        let bytes = container.whole(io, "columns")?;
        let counts = container.whole(io, "counts")?;
        let rows = Reader::new(&counts).small().map_err(|Damaged| container.damaged())?;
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
    pub fn holds(&self, name: &str) -> Option<bool> {
        find_field(&self.fields, name).map(|field| field.distinct > 0)
    }

    #[must_use]
    pub fn kind_name(&self, name: &str) -> Option<&'static str> {
        find_field(&self.fields, name).map(|field| field.kind.name())
    }

    pub fn present(&self, io: Io<'_>, name: &str) -> Result<Option<RowSet>, Failure> {
        let Some(field) = find_field(&self.fields, name) else { return Ok(None) };
        let mut found = RowSet::empty(self.rows);
        let mut start = 0_u32;
        for block in field_blocks(self, io, field)? {
            if block.class != ColumnClass::Empty {
                let values = block_values(self, io, &block)?;
                let rows = (0..).zip(values).filter(|(_, held)| !held.is_empty());
                rows.for_each(|(local, _)| found.insert(start.saturating_add(thin(local))));
            }
            start = start.saturating_add(block.rows);
        }
        Ok(Some(found))
    }

    pub fn matching(&self, io: Io<'_>, name: &str, op: Op, wanted: &Operand) -> Result<Option<RowSet>, Failure> {
        let Some(field) = find_field(&self.fields, name) else { return Ok(None) };
        let mut found = RowSet::empty(self.rows);
        let mut start = 0_u32;
        for block in field_blocks(self, io, field)? {
            if block_needed(&block, op, wanted) {
                let values = block_values(self, io, &block)?;
                mark_passing(&mut found, &values, start, op, wanted);
            }
            start = start.saturating_add(block.rows);
        }
        Ok(Some(found))
    }

    pub fn each_value(&self, io: Io<'_>, name: &str, visit: &mut dyn FnMut(&str)) -> Result<(), Failure> {
        let Some(field) = find_field(&self.fields, name) else { return Ok(()) };
        for block in field_blocks(self, io, field)? {
            if block.class == ColumnClass::Empty {
                continue;
            }
            visit_block(&block_values(self, io, &block)?, visit);
        }
        Ok(())
    }

    pub(crate) fn for_each_row(
        &self,
        io: Io<'_>,
        name: &str,
        visit: &mut dyn FnMut(&[String]) -> Result<(), Failure>,
    ) -> Result<(), Failure> {
        let Some(field) = find_field(&self.fields, name) else { return Ok(()) };
        for block in field_blocks(self, io, field)? {
            for row in block_values(self, io, &block)? {
                visit(&row)?;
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
    let (mut start, mut total) = (field.values.start, 0_u32);
    for _ in 0..field.blocks {
        let held = reader.small()?;
        if held == 0 || held > COLUMN_ROWS {
            return Err(Damaged);
        }
        let class = ColumnClass::of(reader.byte()?)?;
        let offset = reader.number()?;
        let length = reader.number()?;
        let min = reader.text()?.to_owned();
        let max = reader.text()?.to_owned();
        let end = offset.checked_add(length).ok_or(Damaged)?;
        if offset != start || end > field.values.end {
            return Err(Damaged);
        }
        start = end;
        total = total.checked_add(held).ok_or(Damaged)?;
        found.push(ColumnBlock { rows: held, class, values: offset..end, min, max });
    }
    if !reader.is_empty() || total != rows || start != field.values.end {
        return Err(Damaged);
    }
    Ok(found)
}

fn block_values(columns: &Columns, io: Io<'_>, block: &ColumnBlock) -> Result<Vec<Vec<String>>, Failure> {
    let bytes = columns.container.read(io, "column-values", block.values.clone())?;
    decoded_rows(&bytes, block.rows).map_err(|Damaged| columns.container.damaged())
}

fn mark_passing(found: &mut RowSet, values: &[Vec<String>], start: u32, op: Op, wanted: &Operand) {
    for (local, row) in values.iter().enumerate() {
        if row.iter().any(|held| passes(op, held, wanted)) {
            found.insert(start.saturating_add(thin(local)));
        }
    }
}

fn visit_block(values: &[Vec<String>], visit: &mut dyn FnMut(&str)) {
    for row in values {
        for value in row {
            visit(value);
        }
    }
}

fn decoded_rows(bytes: &[u8], rows: u32) -> Result<Vec<Vec<String>>, Damaged> {
    let mut reader = Reader::new(bytes);
    let mut found = Vec::with_capacity(at(rows));
    for _ in 0..rows {
        let count = reader.small()?;
        let mut values = Vec::new();
        for _ in 0..count {
            values.push(reader.text()?.to_owned());
        }
        found.push(values);
    }
    if reader.is_empty() { Ok(found) } else { Err(Damaged) }
}

fn class_of(value: &str) -> ColumnClass {
    match value_kind(value) {
        ValueKind::Decimal => ColumnClass::Decimal,
        ValueKind::Float => ColumnClass::Float,
        ValueKind::Date => ColumnClass::Date,
        ValueKind::Text => ColumnClass::Text,
    }
}

fn block_needed(block: &ColumnBlock, op: Op, wanted: &Operand) -> bool {
    if block.class == ColumnClass::Empty {
        return false;
    }
    match wanted {
        Operand::Quoted(text) => match block.class {
            ColumnClass::Text | ColumnClass::Mixed => {
                range_allows(op, block.min.as_str().cmp(text), block.max.as_str().cmp(text))
            }
            ColumnClass::Empty | ColumnClass::Decimal | ColumnClass::Float | ColumnClass::Date => true,
        },
        Operand::Written(text) => {
            if op == Op::Is && text.contains('*') {
                return true;
            }
            let class = class_of(text);
            if block.class != class || class == ColumnClass::Mixed {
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
