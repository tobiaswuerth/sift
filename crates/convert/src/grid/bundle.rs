use std::collections::BTreeSet;
use std::iter;
use std::mem;

use super::merges::{Area, Merges};
use super::reference::Spot;
use crate::fault::ConvertFault;
use crate::table::{Cell, Table, filled};

#[derive(Clone, Debug)]
pub(crate) struct Datum {
    pub(crate) column: u32,
    pub(crate) text: String,
}

#[derive(Clone, Debug)]
pub(crate) struct Shown {
    pub(crate) row: u32,
    pub(crate) values: Vec<Datum>,
}

struct Spanning {
    area: Area,
    wide: usize,
    tall: usize,
}

pub(crate) struct Tabled {
    pub(crate) text: String,
    pub(crate) first: u32,
    pub(crate) last: u32,
}

#[derive(Default)]
pub(crate) struct Bundle {
    header: Option<Shown>,
    header_bytes: usize,
    rows: Vec<Shown>,
    bytes: usize,
    cited: bool,
}

impl Bundle {
    pub(crate) fn add(&mut self, shown: Shown, merges: &Merges) -> Result<Vec<Tabled>, ConvertFault> {
        let cost = shown.values.iter().fold(0_usize, |total, datum| total.saturating_add(datum.text.len()));
        if self.header.is_none() {
            self.header = Some(shown);
            self.header_bytes = cost;
            self.bytes = cost;
            return Ok(Vec::new());
        }
        let full = !self.rows.is_empty() && filled(self.rows.len(), self.bytes.saturating_add(cost));
        let tables = if full { self.cut(merges)? } else { Vec::new() };
        if full {
            self.bytes = self.header_bytes;
        }
        self.bytes = self.bytes.saturating_add(cost);
        self.rows.push(shown);
        Ok(tables)
    }

    pub(crate) fn finish(mut self, merges: &Merges) -> Result<Vec<Tabled>, ConvertFault> {
        self.cut(merges)
    }

    fn cut(&mut self, merges: &Merges) -> Result<Vec<Tabled>, ConvertFault> {
        let Some(header) = &self.header else { return Ok(Vec::new()) };
        let rows = mem::take(&mut self.rows);
        let below = rows.first().map_or(header.row, |shown| shown.row);
        let first = if self.cited { below } else { header.row };
        let last = rows.last().map_or(header.row, |shown| shown.row);
        self.cited = true;
        let texts = tables(header, rows, merges)?;
        Ok(texts.into_iter().map(|text| Tabled { text, first, last }).collect())
    }
}

fn tables(header: &Shown, rows: Vec<Shown>, merges: &Merges) -> Result<Vec<String>, ConvertFault> {
    let mut table = Table::default();
    let mut found = Vec::new();
    for cells in laid(header, rows, merges) {
        found.extend(table.push(cells)?);
    }
    found.extend(table.finish()?);
    Ok(found)
}

fn laid(header: &Shown, rows: Vec<Shown>, merges: &Merges) -> Vec<Vec<Cell>> {
    let lines = || iter::once(header).chain(rows.iter());
    let columns: Vec<u32> = lines()
        .flat_map(|line| line.values.iter().map(|datum| datum.column))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let numbers: Vec<u32> = lines().map(|line| line.row).collect();
    let spans: Vec<Spanning> = lines().flat_map(|line| spans(line.row, &columns, &numbers, merges)).collect();
    let mut laid = vec![cells(header.row, header.values.clone(), &columns, &spans)];
    laid.extend(rows.into_iter().map(|line| cells(line.row, line.values, &columns, &spans)));
    laid
}

fn spans(row: u32, columns: &[u32], numbers: &[u32], merges: &Merges) -> Vec<Spanning> {
    let shown = |area: &&Area| columns.binary_search(&area.first.column).is_ok();
    let spanning = |area: &Area| Spanning {
        area: *area,
        wide: within(columns, area.first.column, area.last.column),
        tall: within(numbers, area.first.row, area.last.row),
    };
    merges.anchored(row).iter().filter(shown).map(spanning).collect()
}

fn within(sorted: &[u32], first: u32, last: u32) -> usize {
    sorted.partition_point(|value| *value <= last).saturating_sub(sorted.partition_point(|value| *value < first))
}

fn cells(row: u32, values: Vec<Datum>, columns: &[u32], spans: &[Spanning]) -> Vec<Cell> {
    let mut covering: Vec<&Spanning> =
        spans.iter().filter(|span| span.area.first.row <= row && row <= span.area.last.row).collect();
    covering.sort_unstable_by_key(|span| span.area.first.column);
    let mut covering = covering.into_iter().peekable();
    let mut values = values.into_iter().peekable();
    let mut cells = Vec::with_capacity(columns.len());
    for column in columns {
        while covering.next_if(|span| span.area.last.column < *column).is_some() {}
        while values.next_if(|datum| datum.column < *column).is_some() {}
        let text = values.next_if(|datum| datum.column == *column).map_or_else(String::new, |datum| datum.text);
        let spot = Spot { row, column: *column };
        match covering.peek().filter(|span| span.area.first.column <= *column) {
            Some(span) if span.area.first == spot => cells.push(Cell { text, wide: span.wide, tall: span.tall }),
            Some(_) => {}
            None => cells.push(Cell { text, wide: 1, tall: 1 }),
        }
    }
    cells
}
