use std::collections::{BTreeMap, BTreeSet};

use crate::fault::ConvertFault;
use crate::table::{Cell, Vertical};

const MOST_SHEET_COLUMNS: usize = 1 << 10;
const TOO_WIDE: &str = "a table holds more rows or columns than the converter reads";

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Spot {
    pub(crate) row: usize,
    pub(crate) column: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SheetAxis {
    Row,
    Column,
}

#[derive(Clone, Copy)]
struct ColumnRange {
    first: usize,
    last: usize,
}

#[derive(Clone, Copy)]
pub(crate) struct MergedRange {
    pub(crate) first: Spot,
    pub(crate) last: Spot,
}

#[derive(Clone, Copy)]
struct CellSpan {
    width: usize,
    height: usize,
}

struct CellLayout {
    spans: BTreeMap<Spot, CellSpan>,
    covered: BTreeSet<Spot>,
}

impl CellLayout {
    const fn new() -> Self {
        Self { spans: BTreeMap::new(), covered: BTreeSet::new() }
    }
}

pub(crate) struct SheetData {
    cells: BTreeMap<Spot, String>,
    hidden_rows: BTreeSet<usize>,
    hidden_columns: Vec<ColumnRange>,
    merges: Vec<MergedRange>,
}

impl SheetData {
    pub(crate) const fn new() -> Self {
        Self { cells: BTreeMap::new(), hidden_rows: BTreeSet::new(), hidden_columns: Vec::new(), merges: Vec::new() }
    }

    pub(crate) fn add_cell(&mut self, spot: Spot, text: String) {
        self.cells.insert(spot, text);
    }

    pub(crate) fn hide_row(&mut self, row: usize) {
        self.hidden_rows.insert(row);
    }

    pub(crate) fn hide_column(&mut self, first: usize, last: usize) {
        self.hidden_columns.push(ColumnRange { first, last });
    }

    pub(crate) fn add_merge(&mut self, first: Spot, last: Spot) {
        self.merges.push(MergedRange { first, last });
    }

    pub(crate) fn build(self) -> Result<Vec<Vec<Cell>>, ConvertFault> {
        let columns = coordinates(&self, SheetAxis::Column);
        if columns.len() > MOST_SHEET_COLUMNS {
            return Err(ConvertFault::Refused(TOO_WIDE.to_owned()));
        }
        let rows = coordinates(&self, SheetAxis::Row);
        let layout = layout(&self, &rows, &columns);
        Ok(grid(&self, &rows, &columns, &layout))
    }
}

fn hidden_column(data: &SheetData, column: usize) -> bool {
    for range in &data.hidden_columns {
        if column >= range.first && column <= range.last {
            return true;
        }
    }
    false
}

fn exposed(data: &SheetData, spot: Spot) -> bool {
    !data.hidden_rows.contains(&spot.row) && !hidden_column(data, spot.column)
}

fn anchor_shown(data: &SheetData, range: &MergedRange) -> bool {
    exposed(data, range.first)
}

const fn coordinate(axis: SheetAxis, spot: Spot) -> usize {
    match axis {
        SheetAxis::Row => spot.row,
        SheetAxis::Column => spot.column,
    }
}

fn hidden_axis(data: &SheetData, axis: SheetAxis, value: usize) -> bool {
    match axis {
        SheetAxis::Row => data.hidden_rows.contains(&value),
        SheetAxis::Column => hidden_column(data, value),
    }
}

fn coordinates(data: &SheetData, axis: SheetAxis) -> Vec<usize> {
    let mut found = BTreeSet::new();
    for spot in data.cells.keys() {
        if exposed(data, *spot) {
            found.insert(coordinate(axis, *spot));
        }
    }
    for range in &data.merges {
        if !anchor_shown(data, range) {
            continue;
        }
        let first = coordinate(axis, range.first);
        let last = coordinate(axis, range.last);
        for value in first..=last {
            if !hidden_axis(data, axis, value) {
                found.insert(value);
            }
        }
    }
    found.into_iter().collect()
}

fn chosen(values: &[usize], first: usize, last: usize) -> Vec<usize> {
    let mut found = Vec::new();
    for (index, value) in values.iter().enumerate() {
        if *value >= first && *value <= last {
            found.push(index);
        }
    }
    found
}

fn layout(data: &SheetData, rows: &[usize], columns: &[usize]) -> CellLayout {
    let mut result = CellLayout::new();
    for range in &data.merges {
        if !anchor_shown(data, range) {
            continue;
        }
        let chosen_rows = chosen(rows, range.first.row, range.last.row);
        let chosen_columns = chosen(columns, range.first.column, range.last.column);
        let anchor = Spot {
            row: chosen_rows.first().copied().unwrap_or(0),
            column: chosen_columns.first().copied().unwrap_or(0),
        };
        result.spans.insert(anchor, CellSpan { width: chosen_columns.len(), height: chosen_rows.len() });
        for &row in &chosen_rows {
            cover(&mut result.covered, anchor, row, &chosen_columns);
        }
    }
    result
}

fn cover(covered: &mut BTreeSet<Spot>, anchor: Spot, row: usize, columns: &[usize]) {
    for &column in columns {
        let spot = Spot { row, column };
        if spot != anchor {
            covered.insert(spot);
        }
    }
}

fn grid(data: &SheetData, rows: &[usize], columns: &[usize], layout: &CellLayout) -> Vec<Vec<Cell>> {
    let mut found = Vec::new();
    for (row_index, &row) in rows.iter().enumerate() {
        let mut cells = Vec::new();
        for (column_index, &column) in columns.iter().enumerate() {
            let spot = Spot { row: row_index, column: column_index };
            if layout.covered.contains(&spot) {
                continue;
            }
            let span = layout.spans.get(&spot).copied().unwrap_or(CellSpan { width: 1, height: 1 });
            let text = data.cells.get(&Spot { row, column }).cloned().unwrap_or_default();
            cells.push(Cell { text, span: span.width, tall: span.height, vertical: Vertical::None });
        }
        if !cells.is_empty() {
            found.push(cells);
        }
    }
    found
}
