use std::cmp::Ordering;
use std::collections::BTreeMap;

use crate::lines::detected::TextLine;
use sift_core::page_bounds::PageBounds;

use crate::page_regions::PageRegion;

const LEAST_INSIDE: f64 = 0.6;
const ROW_SHARE: f64 = 0.5;
const PIECE_BREAK: &str = " ";
const ROW_BREAK: &str = "\n";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegionText {
    pub region: Option<usize>,
    pub text: String,
}

struct RegionPlace {
    region: usize,
    sure: f32,
    area: PageBounds,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Beside {
    Before,
    Inside,
    After,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct TextPlace {
    turn: usize,
    beside: Beside,
}

fn holding(places: &[RegionPlace], line: &PageBounds) -> Option<usize> {
    let shares = || places.iter().map(|place| line.share_in(&place.area)).enumerate();
    let place = |turn: usize| places.get(turn);
    let closer = |one: &usize, other: &usize| {
        let (Some(one), Some(other)) = (place(*one), place(*other)) else { return Ordering::Equal };
        one.area.size().total_cmp(&other.area.size()).then(other.sure.total_cmp(&one.sure))
    };
    let inside = shares().filter(|(_, share)| *share >= LEAST_INSIDE).map(|(turn, _)| turn).min_by(closer);
    let touched = shares().filter(|(_, share)| *share > 0.0);
    inside.or_else(|| touched.rev().max_by(|one, other| one.1.total_cmp(&other.1)).map(|(turn, _)| turn))
}

fn nearest(places: &[RegionPlace], line: &PageBounds) -> TextPlace {
    let apart = |place: &RegionPlace| line.apart(&place.area);
    let found = places.iter().enumerate().min_by(|one, other| apart(one.1).total_cmp(&apart(other.1)));
    found.map_or(TextPlace { turn: 0, beside: Beside::After }, |(turn, place)| {
        let above = line.level() < place.area.level();
        TextPlace { turn, beside: if above { Beside::Before } else { Beside::After } }
    })
}

struct LinePiece<'a> {
    text: &'a str,
    left: f64,
    middle: [f64; 2],
    height: f64,
    slope: f64,
    width: f64,
}

impl<'a> LinePiece<'a> {
    fn of(line: &TextLine, text: &'a str) -> Self {
        let [[left, top], [right, end], [_, bottom], [_, under]] = line.corners;
        let width = right - left;
        Self {
            text,
            left,
            middle: [f64::midpoint(left, right), f64::midpoint(top, bottom)],
            height: under - top,
            slope: if width > 0.0 { (end - top) / width } else { 0.0 },
            width,
        }
    }

    fn level(&self, slope: f64) -> f64 {
        let [along, below] = self.middle;
        slope.mul_add(-along, below)
    }

    fn beside(&self, other: &Self, slope: f64) -> bool {
        let apart = (self.level(slope) - other.level(slope)).abs();
        let shared = f64::midpoint(self.height, other.height) - apart;
        shared >= ROW_SHARE * self.height.min(other.height)
    }
}

fn joined(mut pieces: Vec<LinePiece<'_>>) -> String {
    let longest = pieces.iter().max_by(|one, other| one.width.total_cmp(&other.width));
    let slope = longest.map_or(0.0, |piece| piece.slope);
    pieces.sort_by(|one, other| one.level(slope).total_cmp(&other.level(slope)));
    let rows = pieces.chunk_by_mut(|one, other| one.beside(other, slope)).map(|row| {
        row.sort_by(|one, other| one.left.total_cmp(&other.left));
        row.iter().map(|piece| piece.text).collect::<Vec<&str>>().join(PIECE_BREAK)
    });
    rows.collect::<Vec<String>>().join(ROW_BREAK)
}

#[must_use]
pub fn region_texts(regions: &[PageRegion], lines: &[TextLine], texts: &[String]) -> Vec<RegionText> {
    let mut order: Vec<usize> = (0..regions.len()).collect();
    order.sort_by_key(|region| regions.get(*region).map(|held| held.rank));
    let seen = |region: usize| {
        let held = regions.get(region)?;
        Some(RegionPlace { region, sure: held.sure, area: PageBounds::of_corners(&held.corners) })
    };
    let places: Vec<RegionPlace> = order.into_iter().filter_map(seen).collect();
    let mut found: BTreeMap<TextPlace, Vec<LinePiece<'_>>> = BTreeMap::new();
    for (line, text) in lines.iter().zip(texts).filter(|(_, text)| !text.is_empty()) {
        let area = PageBounds::of_sides(line.bounds);
        let inside = holding(&places, &area).map(|turn| TextPlace { turn, beside: Beside::Inside });
        found.entry(inside.unwrap_or_else(|| nearest(&places, &area))).or_default().push(LinePiece::of(line, text));
    }
    let region = |place: TextPlace| {
        let held = places.get(place.turn).filter(|_| place.beside == Beside::Inside);
        held.map(|held| held.region)
    };
    found.into_iter().map(|(place, pieces)| RegionText { region: region(place), text: joined(pieces) }).collect()
}
