use std::collections::HashMap;

use crate::lines::column_rules::column_rules;
use crate::lines::grey::GreyPage;
use crate::lines::sheet::{DetectorSheet, LONGEST_SHEET_SIDE, Print, SheetPlan, SheetSize};
use crate::lines::spans::{floored, measure};
use crate::lines::spots::{CellRun, SpotBounds, runs, spots};

const GRID_STEP: usize = 2;
const GRID_SCALE: f64 = 2.0;
const USUAL_LOGIT: f32 = 0.0;
const DENSE_LOGIT: f32 = 0.405_465_1;
const LEAST_PRINTED: usize = 51;
const DENSE_PRINT: f64 = 9.0;
const SMALL_PRINT: f64 = 12.0;
const DENSE_WANTED: f64 = 22.0;
const SMALL_WANTED: f64 = 18.0;
const SHEET_BLOCK: f64 = 32.0;
const LEAST_SPOT: usize = 3;
const TALL_CELLS: usize = 6;
const TALL_SHARE: usize = 3;
const TALL_CORE: f64 = 0.4;
const TALL_LEAST: f64 = 2.5;
const LEAST_SLOPED: usize = 4;
const STEEPEST: f64 = 0.6;
const LINE_END_ROOM: f64 = 0.15;
const TENTHS: f64 = 10.0;
const RULE_BESIDE: usize = 1;
const RULE_BEYOND: usize = 2;

pub struct DetectorMaps<'a> {
    pub seg: &'a [f32],
    pub dist: &'a [f32],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextLine {
    pub bounds: [f64; 4],
    pub corners: [[f64; 2]; 4],
}

impl DetectorMaps<'_> {
    fn reach(&self, place: usize) -> [f64; 2] {
        let below = place.saturating_add(self.seg.len());
        [place, below].map(|at| self.dist.get(at).copied().map_or(0.0, f64::from))
    }
}

fn middle(mut values: Vec<f64>) -> f64 {
    values.sort_unstable_by(f64::total_cmp);
    let half = values.len().div_euclid(2);
    let upper = values.get(half).copied().unwrap_or(0.0);
    if values.len().is_multiple_of(2) {
        let lower = values.get(half.saturating_sub(1)).copied().unwrap_or(0.0);
        return f64::midpoint(lower, upper);
    }
    upper
}

#[must_use]
pub fn closer_plan(page: &GreyPage, sheet: &DetectorSheet, maps: &DetectorMaps<'_>) -> Option<SheetPlan> {
    let printed = maps.seg.iter().enumerate().filter(|(_, logit)| **logit > USUAL_LOGIT);
    let heights: Vec<f64> = printed.map(|(place, _)| maps.reach(place).iter().sum::<f64>() * GRID_SCALE).collect();
    if heights.len() < LEAST_PRINTED || sheet.plan != SheetPlan::usual(page) {
        return None;
    }
    let (height, longer) = (middle(heights), page.height().max(page.width()));
    if height >= SMALL_PRINT {
        return None;
    }
    let print = if height < DENSE_PRINT { Print::Dense } else { Print::Usual };
    let wanted = if print == Print::Dense { DENSE_WANTED } else { SMALL_WANTED };
    let closer =
        (measure(LONGEST_SHEET_SIDE) / measure(longer)).min(wanted / height.max(1.0) * sheet.scale) / sheet.scale;
    let side = |own: usize| floored((measure(own) * sheet.scale * closer / SHEET_BLOCK).ceil() * SHEET_BLOCK);
    Some(SheetPlan { size: SheetSize { height: side(page.height()), width: side(page.width()) }, print })
}

fn cut_rule(mask: &mut [bool], grid: usize, scale: f64, rule: &CellRun) {
    let first = |place: usize, more: usize| floored(measure(place) * scale / GRID_SCALE).saturating_sub(more);
    let until = |place: usize, more: usize| floored((measure(place) * scale / GRID_SCALE).ceil()).saturating_add(more);
    let columns = first(rule.row, RULE_BESIDE)..until(rule.row.saturating_add(1), RULE_BESIDE).min(grid);
    let top = first(rule.from, RULE_BEYOND);
    let height = until(rule.until, RULE_BEYOND).saturating_sub(top);
    for line in mask.chunks_mut(grid.max(1)).skip(top).take(height) {
        let Some(cells) = line.get_mut(columns.clone()) else { continue };
        cells.fill(false);
    }
}

fn line_cells(page: &GreyPage, sheet: &DetectorSheet, maps: &DetectorMaps<'_>, grid: usize) -> Vec<Vec<CellRun>> {
    let least = if sheet.plan.print == Print::Dense { DENSE_LOGIT } else { USUAL_LOGIT };
    let mut mask: Vec<bool> = maps.seg.iter().map(|logit| *logit > least).collect();
    if sheet.plan.print == Print::Dense {
        for rule in column_rules(page) {
            cut_rule(&mut mask, grid, sheet.scale, &rule);
        }
    }
    let cells = |spot: &Vec<CellRun>| spot.iter().map(|run| run.until.saturating_sub(run.from)).sum::<usize>();
    spots(&runs(&mask, grid)).into_iter().filter(|spot| cells(spot) >= LEAST_SPOT).collect()
}

struct LineFit {
    lying: SpotBounds,
    middle: [f64; 2],
    slope: f64,
    up: f64,
    down: f64,
}

impl LineFit {
    fn of(spot: &[CellRun], maps: &DetectorMaps<'_>, grid: usize) -> Self {
        let lying = SpotBounds::of(spot);
        let cells = || spot.iter().flat_map(|run| (run.from..run.until).map(|column| [run.row, column]));
        let count = measure(cells().count());
        let mean = |value: &dyn Fn([usize; 2]) -> f64| cells().map(value).sum::<f64>() / count;
        let reach = |[row, column]: [usize; 2]| maps.reach(row.saturating_mul(grid).saturating_add(column));
        let along = mean(&|[_, column]| measure(column) + 0.5);
        let below = mean(&|[row, _]| measure(row) + 0.5);
        let off = |[row, column]: [usize; 2]| [measure(column) + 0.5 - along, measure(row) + 0.5 - below];
        let spread = mean(&|cell| off(cell).first().map_or(0.0, |ahead| ahead * ahead));
        let lean = mean(&|cell| off(cell).iter().product());
        let sloped = lying.width() >= LEAST_SLOPED;
        Self {
            slope: if sloped { (lean / spread).clamp(-STEEPEST, STEEPEST) } else { 0.0 },
            middle: [along, below],
            up: mean(&|cell| reach(cell).first().copied().unwrap_or(0.0)),
            down: mean(&|cell| reach(cell).last().copied().unwrap_or(0.0)),
            lying,
        }
    }

    fn upright(&self) -> Option<[[f64; 2]; 4]> {
        let [_, below] = self.middle;
        let (width, height) = (self.lying.width(), self.lying.height());
        let thick = measure(width) / TALL_CORE;
        let tall = height >= TALL_CELLS && height >= width.saturating_mul(TALL_SHARE);
        if !tall || self.up + self.down < TALL_LEAST * thick {
            return None;
        }
        let centre = measure(self.lying.left) + measure(width) / 2.0;
        let (left, right) = (centre - thick / 2.0, centre + thick / 2.0);
        let (top, bottom) = (below - self.up, below + self.down);
        Some([[left, top], [right, top], [right, bottom], [left, bottom]])
    }

    fn corners(&self) -> [[f64; 2]; 4] {
        if let Some(corners) = self.upright() {
            return corners;
        }
        let [along, below] = self.middle;
        let ends = ((self.up + self.down) / self.slope.hypot(1.0)).max(1.0) * LINE_END_ROOM;
        let (left, right) = (measure(self.lying.left) - ends, measure(self.lying.right) + ends);
        let at = |place: f64, off: f64| [place, self.slope.mul_add(place - along, below + off)];
        [at(left, -self.up), at(right, -self.up), at(right, self.down), at(left, self.down)]
    }
}

fn placed(page: &GreyPage, corners: [[f64; 2]; 4]) -> TextLine {
    let along = |axis: usize| corners.iter().filter_map(move |corner| corner.get(axis).copied());
    let low = |axis: usize| (along(axis).fold(f64::MAX, f64::min).max(0.0) * TENTHS).round_ties_even() / TENTHS;
    let high = |axis: usize, most: usize| {
        (along(axis).fold(f64::MIN, f64::max).min(measure(most)) * TENTHS).round_ties_even() / TENTHS
    };
    TextLine { bounds: [low(0), low(1), high(0, page.width()), high(1, page.height())], corners }
}

#[must_use]
pub fn text_lines(page: &GreyPage, sheet: &DetectorSheet, maps: &DetectorMaps<'_>) -> Vec<TextLine> {
    let grid = sheet.plan.size.width.div_euclid(GRID_STEP);
    let mut places: HashMap<[u64; 4], usize> = HashMap::new();
    let mut lines: Vec<TextLine> = Vec::new();
    for spot in line_cells(page, sheet, maps, grid) {
        let corners = LineFit::of(&spot, maps, grid).corners();
        let line = placed(page, corners.map(|corner| corner.map(|value| value * GRID_SCALE / sheet.scale)));
        let [left, above, right, below] = line.bounds;
        if left >= right || above >= below {
            continue;
        }
        let place = *places.entry(line.bounds.map(f64::to_bits)).or_insert(lines.len());
        match lines.get_mut(place) {
            Some(held) => *held = line,
            None => lines.push(line),
        }
    }
    lines
}
