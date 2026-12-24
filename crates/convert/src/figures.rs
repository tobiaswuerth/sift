use std::cmp::Reverse;
use std::ops::RangeInclusive;

use sift_core::page::{AREA_PARTS, PageArea};

use crate::painting::Patch;
use crate::paragraphs::LinePlace;

const SHEET_ROWS: usize = 128;
const MARK_REACH: usize = 2;
const PANEL_REACH: usize = 5;
const LEAST_SHAPES: u32 = 3;
const LEAST_CELLS: u32 = 164;
const LEAST_SIDE: u8 = 4;
const MARGIN: u8 = 2;

type CellRows = [u128; SHEET_ROWS];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DrawnMark {
    Picture,
    Trace,
    Shape,
    Block,
    Plain,
}

pub(crate) struct FigureSheet {
    page: Patch,
    drawn: CellRows,
    pictured: CellRows,
    shaped: CellRows,
    written: CellRows,
}

impl FigureSheet {
    pub(crate) const fn of(page: Patch) -> Self {
        Self {
            page,
            drawn: [0; SHEET_ROWS],
            pictured: [0; SHEET_ROWS],
            shaped: [0; SHEET_ROWS],
            written: [0; SHEET_ROWS],
        }
    }

    pub(crate) fn write(&mut self, letter: LinePlace) {
        let across = cells(self.page.left..=self.page.right, letter.left..=letter.left);
        let up = cells(self.page.bottom..=self.page.top, letter.baseline..=letter.baseline);
        fill(&mut self.written, across, up);
    }

    pub(crate) fn mark(&mut self, mark: DrawnMark, patch: &Patch) {
        let across = cells(self.page.left..=self.page.right, patch.left..=patch.right);
        let up = cells(self.page.bottom..=self.page.top, patch.bottom..=patch.top);
        fill(&mut self.drawn, across, up);
        match mark {
            DrawnMark::Picture | DrawnMark::Trace => fill(&mut self.pictured, across, up),
            DrawnMark::Block if holds(&self.written, across, up) => {}
            DrawnMark::Shape | DrawnMark::Block => {
                fill(&mut self.shaped, across.isolate_lowest_one(), up.isolate_lowest_one());
            }
            DrawnMark::Plain => {}
        }
    }

    pub(crate) fn figures(&self) -> Vec<PageArea> {
        let drawn = groups(&self.drawn, MARK_REACH);
        let mut figures: Vec<PageArea> =
            drawn.iter().filter(|group| self.is_figure(group)).filter_map(around).collect();
        let mut apart = usize::MAX;
        while figures.len() < apart {
            apart = figures.len();
            figures = joined(&figures);
        }
        figures.retain(|area| area.wide().min(area.high()) >= LEAST_SIDE && area.size() >= LEAST_CELLS);
        figures.sort_unstable_by_key(|area| (Reverse(area.top()), area.left()));
        figures.iter().map(|area| area.widened(MARGIN)).collect()
    }

    fn is_figure(&self, group: &CellRows) -> bool {
        shared(group, &self.pictured) > 0 || shared(group, &self.shaped) >= LEAST_SHAPES
    }
}

fn cells(page: RangeInclusive<f32>, patch: RangeInclusive<f32>) -> u128 {
    let step = (page.end() - page.start()) / f32::from(AREA_PARTS);
    let edge = |cell: u8| f32::from(cell).mul_add(step, *page.start());
    let reached = |cell: &u8| edge(*cell) <= *patch.end() && edge(cell.saturating_add(1)) >= *patch.start();
    (0..AREA_PARTS).filter(reached).fold(0, |cells, cell| cells | bit(cell))
}

fn bit(cell: u8) -> u128 {
    1_u128.rotate_left(u32::from(cell))
}

fn fill(rows: &mut CellRows, across: u128, up: u128) {
    for (_, row) in (0..AREA_PARTS).zip(rows).filter(|(cell, _)| up & bit(*cell) != 0) {
        *row |= across;
    }
}

fn holds(rows: &CellRows, across: u128, up: u128) -> bool {
    (0..AREA_PARTS).zip(rows).any(|(cell, row)| up & bit(cell) != 0 && row & across != 0)
}

fn shared(one: &CellRows, other: &CellRows) -> u32 {
    one.iter().zip(other).map(|(one, other)| (one & other).count_ones()).sum()
}

fn groups(drawn: &CellRows, reach: usize) -> Vec<CellRows> {
    let (mut left, mut groups) = (*drawn, Vec::new());
    while let Some(first) = first_cell(&left) {
        let (mut group, mut grown) = (first, spread(&first, reach, &left));
        while grown != group {
            group = grown;
            grown = spread(&group, reach, &left);
        }
        for (row, taken) in left.iter_mut().zip(&group) {
            *row &= !taken;
        }
        groups.push(group);
    }
    groups
}

fn first_cell(rows: &CellRows) -> Option<CellRows> {
    let first = rows.iter().position(|row| *row != 0)?;
    let mut lone = *rows;
    for (at, row) in lone.iter_mut().enumerate() {
        *row = if at == first { row.isolate_lowest_one() } else { 0 };
    }
    Some(lone)
}

fn spread(group: &CellRows, reach: usize, within: &CellRows) -> CellRows {
    let wider = group.map(|row| (0..reach).fold(row, |row, _| row | row << 1 | row >> 1));
    let mut spread = *within;
    for (at, row) in spread.iter_mut().enumerate() {
        let beside = at.min(reach).saturating_add(reach).saturating_add(1);
        let near = wider.iter().skip(at.saturating_sub(reach)).take(beside);
        *row &= near.fold(0, |all, one| all | one);
    }
    spread
}

fn joined(figures: &[PageArea]) -> Vec<PageArea> {
    let mut boxes = [0; SHEET_ROWS];
    for area in figures {
        fill(&mut boxes, between(area.left(), area.right()), between(area.bottom(), area.top()));
    }
    groups(&boxes, PANEL_REACH).iter().filter_map(around).collect()
}

fn between(from: u8, until: u8) -> u128 {
    (from..until).fold(0, |cells, cell| cells | bit(cell))
}

fn around(group: &CellRows) -> Option<PageArea> {
    let across = group.iter().fold(0, |all, row| all | row);
    let up = (0..AREA_PARTS).zip(group).filter(|(_, row)| **row != 0).fold(0, |up, (cell, _)| up | bit(cell));
    PageArea::new(first(across), first(up), end(across), end(up))
}

fn first(cells: u128) -> u8 {
    u8::try_from(cells.trailing_zeros()).unwrap_or(AREA_PARTS)
}

fn end(cells: u128) -> u8 {
    AREA_PARTS.saturating_sub(u8::try_from(cells.leading_zeros()).unwrap_or(AREA_PARTS))
}
