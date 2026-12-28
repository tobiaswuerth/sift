use sift_model::published_layout::BOX_NUMBERS;

use crate::reading_order::{OrderScores, ranks};

pub const USUAL_LEAST_SURE: f32 = 0.5;
pub use sift_core::page_bounds::CORNER_NUMBERS;
const CENTRE_PAIR: usize = 2;

pub struct PageAnswer<'a> {
    pub logits: &'a [f32],
    pub boxes: &'a [f32],
    pub relative: &'a [f32],
    pub successor: &'a [f32],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PageFrame {
    pub kinds: usize,
    pub height: usize,
    pub width: usize,
    pub least_sure: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PageRegion {
    pub kind: usize,
    pub sure: f32,
    pub corners: [f32; CORNER_NUMBERS],
    pub rank: usize,
}

impl PageRegion {
    #[must_use]
    pub fn label<'a>(&self, labels: &'a [String]) -> &'a str {
        labels.get(self.kind).map_or("", String::as_str)
    }
}

struct KeptPair {
    query: usize,
    kind: usize,
    sure: f32,
}

fn real(value: usize) -> f32 {
    f32::from(u16::try_from(value).unwrap_or(u16::MAX))
}

fn kept(answer: &PageAnswer<'_>, asked: &PageFrame) -> Vec<KeptPair> {
    let kinds = asked.kinds.max(1);
    let scored = answer.logits.iter().enumerate().map(|(flat, logit)| KeptPair {
        query: flat.div_euclid(kinds),
        kind: flat.rem_euclid(kinds),
        sure: 1.0 / (1.0 + (-logit).exp()),
    });
    let mut pairs: Vec<KeptPair> = scored.filter(|pair| pair.sure >= asked.least_sure).collect();
    pairs.sort_by(|one, other| other.sure.total_cmp(&one.sure));
    pairs.truncate(answer.logits.len().div_euclid(kinds));
    pairs
}

fn corners(numbers: &[f32], asked: &PageFrame) -> [f32; CORNER_NUMBERS] {
    let number = |place: usize| numbers.get(place).copied().unwrap_or(0.0);
    let sides = [real(asked.width), real(asked.height)];
    let mut made = [0.0; CORNER_NUMBERS];
    for (place, held) in made.iter_mut().enumerate() {
        let axis = place.rem_euclid(CENTRE_PAIR);
        let offset = number(place.saturating_add(CENTRE_PAIR)) - 0.5;
        *held = (number(axis) + offset) * sides.get(axis).copied().unwrap_or(0.0);
    }
    made
}

#[must_use]
pub fn page_regions(answer: &PageAnswer<'_>, asked: &PageFrame) -> Vec<PageRegion> {
    let pairs = kept(answer, asked);
    let mut queries: Vec<usize> = pairs.iter().map(|pair| pair.query).collect();
    queries.sort_unstable();
    queries.dedup();
    let total = answer.logits.len().div_euclid(asked.kinds.max(1));
    let picked = |values: &[f32]| -> Vec<f32> {
        let cells = queries.iter().flat_map(|row| queries.iter().map(move |column| (row, column)));
        cells
            .map(|(row, column)| values.get(row.saturating_mul(total).saturating_add(*column)).copied().unwrap_or(0.0))
            .collect()
    };
    let (relative, successor) = (picked(answer.relative), picked(answer.successor));
    let ranked = ranks(&OrderScores { count: queries.len(), relative: &relative, successor: &successor });
    let rank_of = |query: usize| {
        let place = queries.iter().position(|held| *held == query);
        place.and_then(|place| ranked.get(place)).copied().unwrap_or(0)
    };
    let numbers = |query: usize| answer.boxes.chunks(BOX_NUMBERS).nth(query).unwrap_or(&[]);
    let region = |pair: &KeptPair| PageRegion {
        kind: pair.kind,
        sure: pair.sure,
        corners: corners(numbers(pair.query), asked),
        rank: rank_of(pair.query),
    };
    let mut regions: Vec<PageRegion> = pairs.iter().map(region).collect();
    regions.sort_by_key(|found| found.rank);
    regions
}
