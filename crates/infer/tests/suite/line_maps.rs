use sift_infer::lines::detected::{DetectorMaps, TextLine, closer_plan, text_lines};
use sift_infer::lines::grey::GreyPage;
use sift_infer::lines::sheet::{DetectorSheet, Print, SheetPlan};
use sift_testkit::seeded::Seeded;

use crate::Tested;
use crate::line_pages::{plan, toned};

const SURE: f32 = 5.0;
const NOTHING: f32 = -5.0;

struct Grid {
    height: usize,
    width: usize,
    seg: Vec<f32>,
    dist: Vec<f32>,
}

impl Grid {
    fn new(height: usize, width: usize) -> Self {
        let cells = height.saturating_mul(width);
        Self { height, width, seg: vec![NOTHING; cells], dist: vec![0.0; cells.saturating_mul(2)] }
    }

    fn cell(mut self, [row, column]: [usize; 2], logit: f32, [up, down]: [f32; 2]) -> Self {
        let place = row.saturating_mul(self.width).saturating_add(column);
        let below = place.saturating_add(self.seg.len());
        self.seg.splice(place..=place, [logit]);
        self.dist.splice(place..=place, [up]);
        self.dist.splice(below..=below, [down]);
        self
    }

    fn block(self, rows: std::ops::Range<usize>, columns: std::ops::Range<usize>, reach: [f32; 2]) -> Self {
        let cells = rows.flat_map(|row| columns.clone().map(move |column| [row, column]));
        cells.fold(self, |grid, cell| grid.cell(cell, SURE, reach))
    }

    const fn maps(&self) -> DetectorMaps<'_> {
        DetectorMaps { seg: self.seg.as_slice(), dist: self.dist.as_slice() }
    }

    fn lines_on(&self, page: &GreyPage, print: Print) -> Vec<TextLine> {
        let size = plan(self.height.saturating_mul(2), self.width.saturating_mul(2), print);
        text_lines(page, &DetectorSheet::laid(page, size), &self.maps())
    }

    fn lines(&self) -> Vec<TextLine> {
        self.lines_on(&blank(self.height.saturating_mul(2), self.width.saturating_mul(2)), Print::Usual)
    }

    fn bounds(&self) -> Vec<[f64; 4]> {
        self.lines().iter().map(|line| line.bounds).collect()
    }
}

fn blank(height: usize, width: usize) -> GreyPage {
    toned(height, width, |_, _| 255)
}

fn corners(grid: &Grid) -> Vec<[[f64; 2]; 4]> {
    let rounded = |line: &TextLine| line.corners.map(|corner| corner.map(|value| (value * 1e4).round() / 1e4));
    grid.lines().iter().map(rounded).collect()
}

fn closer(page: &GreyPage, count: usize, reach: [f32; 2]) -> Option<SheetPlan> {
    let grid = Grid::new(20, 60).block(0..count.div_euclid(50), 0..50, reach);
    let rest = grid.block(19..20, 0..count.rem_euclid(50), reach);
    closer_plan(page, &DetectorSheet::laid(page, SheetPlan::usual(page)), &rest.maps())
}

#[test]
fn small_print_gets_a_closer_look_at_the_size_it_needs() {
    let page = blank(2010, 1500);
    assert_eq!(closer(&page, 51, [2.0, 2.0]), Some(plan(2560, 1920, Print::Dense)));
    assert_eq!(closer(&page, 50, [2.0, 2.0]), None);
    assert_eq!(closer(&page, 60, [2.5, 2.25]), Some(plan(1952, 1472, Print::Usual)));
    assert_eq!(closer(&page, 60, [2.25, 2.25]), Some(plan(2048, 1536, Print::Usual)));
    assert_eq!(closer(&page, 60, [2.9, 3.0]), Some(plan(1568, 1184, Print::Usual)));
    assert_eq!(closer(&page, 60, [3.0, 3.0]), None);
    assert_eq!([0.1, -1.0].map(|reach| closer(&page, 60, [reach; 2])), [Some(plan(2560, 1920, Print::Dense)); 2]);
}

#[test]
fn a_page_already_looked_at_closer_is_not_laid_again() {
    let page = blank(2010, 1500);
    let grid = Grid::new(20, 60).block(0..2, 0..50, [2.0, 2.0]);
    let again = |plan: SheetPlan| closer_plan(&page, &DetectorSheet::laid(&page, plan), &grid.maps());
    let closer = again(SheetPlan::usual(&page));
    assert_eq!((closer, closer.and_then(again)), (Some(plan(2560, 1920, Print::Dense)), None));
}

#[test]
fn the_height_of_print_is_the_middle_of_all_its_cells() {
    let page = blank(2010, 1500);
    let mixed = |low: usize, high: usize| {
        let grid = Grid::new(4, 60).block(0..1, 0..low, [2.0, 2.0]).block(2..3, 0..high, [4.0, 4.0]);
        closer_plan(&page, &DetectorSheet::laid(&page, SheetPlan::usual(&page)), &grid.maps()).map(|plan| plan.print)
    };
    assert_eq!(mixed(30, 31), None);
    assert_eq!(mixed(31, 30), Some(Print::Dense));
    assert_eq!(mixed(30, 30), None);
    let grid = Grid::new(4, 60).block(0..1, 0..30, [2.0, 2.0]).block(2..3, 0..30, [2.75, 2.75]);
    let even = closer_plan(&page, &DetectorSheet::laid(&page, SheetPlan::usual(&page)), &grid.maps());
    assert_eq!(even.map(|plan| plan.print), Some(Print::Usual));
}

#[test]
fn a_level_line_reaches_as_far_as_its_distances_say_and_a_little_over_its_ends() {
    let grid = Grid::new(20, 40).block(4..6, 5..15, [1.5, 2.0]);
    assert_eq!(corners(&grid), [[[8.95, 7.0], [31.05, 7.0], [31.05, 14.0], [8.95, 14.0]]]);
    assert_eq!(grid.bounds(), [[9.0, 7.0, 31.0, 14.0]]);
    let flat = Grid::new(20, 40).block(4..6, 5..15, [0.25, 0.25]);
    assert_eq!(corners(&flat), [[[9.7, 9.5], [30.3, 9.5], [30.3, 10.5], [9.7, 10.5]]]);
    let half = grid.lines_on(&blank(20, 40), Print::Usual);
    assert_eq!(half.iter().map(|line| line.bounds).collect::<Vec<_>>(), [[4.5, 3.5, 15.5, 7.0]]);
}

#[test]
fn a_slanted_line_follows_its_cells_up_to_the_steepest_slope() {
    let stairs = Grid::new(20, 40).block(4..5, 10..12, [1.0, 1.0]).block(5..6, 12..14, [1.0, 1.0]);
    let wanted = [[19.4429, 6.1772], [28.5571, 9.8228], [28.5571, 13.8228], [19.4429, 10.1772]];
    assert_eq!(corners(&stairs), [wanted]);
    assert_eq!(stairs.bounds(), [[19.4, 6.2, 28.6, 13.8]]);
    let short = Grid::new(20, 40).block(4..5, 10..12, [1.0, 1.0]).block(5..6, 12..13, [1.0, 1.0]);
    assert_eq!(short.bounds(), [[19.4, 7.7, 26.6, 11.7]]);
    let steep = (0..8).fold(Grid::new(20, 40), |grid, step| grid.cell([step + 2, step + 10], SURE, [1.0, 1.0]));
    let falling = (0..8).fold(Grid::new(20, 40), |grid, step| grid.cell([9 - step, step + 10], SURE, [1.0, 1.0]));
    let slope = |grid: &Grid| {
        let lines = grid.lines();
        let ends = lines.iter().map(|line| (line.corners, line.bounds));
        ends.map(|([[left, top], [right, end], ..], _)| ((end - top) / (right - left) * 1e6).round())
            .collect::<Vec<_>>()
    };
    assert_eq!([slope(&steep), slope(&falling)], [[600_000.0], [-600_000.0]]);
}

#[test]
fn a_tall_line_stands_upright_when_it_reaches_far_enough() {
    let tall = Grid::new(40, 20).block(4..16, 6..8, [6.5, 6.0]);
    assert_eq!(corners(&tall), [[[9.0, 7.0], [19.0, 7.0], [19.0, 32.0], [9.0, 32.0]]]);
    let close = Grid::new(40, 20).block(4..16, 6..8, [6.0, 6.0]);
    assert_eq!(corners(&close), [[[8.4, 8.0], [19.6, 8.0], [19.6, 32.0], [8.4, 32.0]]]);
    let widths = |grid: Grid| {
        grid.lines().iter().map(|line| line.bounds).map(|[left, _, right, _]| right - left).collect::<Vec<_>>()
    };
    let low = widths(Grid::new(40, 20).block(4..9, 6..7, [6.5, 6.5]));
    let broad = widths(Grid::new(40, 40).block(4..12, 6..9, [12.0, 12.0]));
    let upright = widths(Grid::new(40, 40).block(4..13, 6..9, [12.0, 12.0]));
    assert_eq!(
        [low, broad, upright].concat().iter().map(|width| (width * 10.0).round()).collect::<Vec<_>>(),
        [98.0, 204.0, 150.0]
    );
}

#[test]
fn cells_that_touch_at_a_corner_are_one_line_and_lines_come_block_by_block() {
    let joined = Grid::new(20, 40).block(4..5, 2..5, [1.0, 1.0]).block(5..6, 5..8, [1.0, 1.0]);
    let gap = Grid::new(20, 40).block(4..5, 2..5, [1.0, 1.0]).block(5..6, 6..9, [1.0, 1.0]);
    let mirrored = Grid::new(20, 40).block(4..5, 5..8, [1.0, 1.0]).block(5..6, 2..5, [1.0, 1.0]);
    assert_eq!([joined.lines().len(), gap.lines().len(), mirrored.lines().len()], [1, 2, 1]);
    let cup = Grid::new(20, 40).block(2..6, 2..4, [1.0; 2]).block(2..6, 8..10, [1.0; 2]).block(6..7, 2..10, [1.0; 2]);
    let comb = cup.block(1..2, 14..16, [1.0; 2]).block(2..3, 13..14, [1.0; 2]).block(2..3, 16..17, [1.0; 2]);
    assert_eq!(comb.lines().len(), 2);
    let small = Grid::new(20, 40).block(4..5, 2..4, [1.0; 2]).block(8..9, 2..5, [1.0; 2]);
    assert_eq!(small.lines().len(), 1);
    let order = Grid::new(20, 40).block(1..2, 4..8, [0.5; 2]).block(0..1, 20..24, [0.5; 2]).block(2..3, 0..3, [0.5; 2]);
    let lefts: Vec<f64> = order.bounds().iter().map(|[left, ..]| *left).collect();
    assert_eq!(lefts, [7.7, 39.7, 0.0]);
}

#[test]
fn a_line_ends_at_the_page_and_one_beyond_it_is_none() {
    let page = blank(20, 40);
    let grid = Grid::new(20, 40).block(0..2, 0..12, [3.0, 1.0]).block(16..18, 2..12, [1.0; 2]);
    let bounds = |found: &Grid| -> Vec<[f64; 4]> {
        let sheet = DetectorSheet { plan: plan(40, 80, Print::Usual), scale: 1.0, ink: Vec::new() };
        text_lines(&page, &sheet, &found.maps()).iter().map(|line| line.bounds).collect()
    };
    assert_eq!(bounds(&grid), [[0.0, 0.0, 25.2, 4.0]]);
    let beside = Grid::new(20, 40).block(2..4, 22..30, [1.0; 2]).block(6..8, 15..24, [1.0; 2]);
    assert_eq!(bounds(&beside), [[29.4, 12.0, 40.0, 16.0]]);
}

#[test]
fn two_spots_with_one_box_are_one_line_that_keeps_the_later_corners() {
    let level = Grid::new(20, 40).block(2..3, 0..40, [20.0, 40.0]);
    let both = (0..40).fold(level, |grid, column| grid.cell([10 + column / 10, column], SURE, [40.0, 40.0]));
    let lines = both.lines_on(&blank(40, 80), Print::Usual);
    let falls =
        |line: &TextLine| line.corners.first().zip(line.corners.get(1)).map(|(left, right)| left.last() < right.last());
    assert_eq!(lines.iter().map(|line| line.bounds).collect::<Vec<_>>(), [[0.0, 0.0, 80.0, 40.0]]);
    assert_eq!(lines.first().and_then(falls), Some(true));
}

#[test]
fn dense_print_asks_for_surer_cells() {
    let logits = [0.0, 0.1, 0.4, 0.41];
    let grid = (0..4).zip(logits).fold(Grid::new(20, 40), |grid, (row, logit)| {
        (4..10).fold(grid, |grid, column| grid.cell([row * 4 + 1, column], logit, [1.0, 1.0]))
    });
    let page = blank(40, 80);
    assert_eq!([Print::Usual, Print::Dense].map(|print| grid.lines_on(&page, print).len()), [3, 1]);
}

#[test]
fn maps_of_noise_give_lines_on_the_page() -> Tested {
    let mut seeded = Seeded::new(43);
    let page = toned(60, 90, |row, column| if (row * 7 + column * 3) % 11 < 4 { 20 } else { 230 });
    let mut met = 0_usize;
    for round in 0..40 {
        let mut grid = Grid::new(30, 45);
        for value in grid.seg.iter_mut().chain(&mut grid.dist) {
            *value = f32::from(u16::try_from(seeded.below(4000))?) / 100.0 - 25.0;
        }
        let odd = [f32::NAN, f32::INFINITY, f32::MIN];
        grid.dist.splice(0..3, odd);
        let lines = grid.lines_on(&page, if round % 2 == 0 { Print::Usual } else { Print::Dense });
        let inside = |line: &&TextLine| {
            let [left, top, right, bottom] = line.bounds;
            left >= 0.0 && top >= 0.0 && right <= 90.0 && bottom <= 60.0 && left < right && top < bottom
        };
        met = met.saturating_add(lines.len());
        assert_eq!(lines.iter().filter(inside).count(), lines.len());
    }
    assert!(met > 400, "{met}");
    Ok(())
}
