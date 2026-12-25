use crate::laid::maps::{FeatureMap, MapKernel};
use crate::laid::refined::sigmoid;
use crate::laid::rows::{TokenRows, real};
use crate::laid::trunk::{dense, relu};
use crate::recited::shared_out;
use crate::tiny_layout::{PLAN_DAMPING, PLAN_FUSION_STEPS, PLAN_LAYERS, PLAN_POINTER, PLAN_WARP_BINS, TinyLayout};

const OWN_BAR: f32 = 10_000.0;
const WARP_STEPS: [usize; 3] = [1, 2, 4];
const SEEN_QUARTERS: usize = 4;
const SEEN_QUARTER: f32 = 90.0;
const SEEN_EIGHTH: f32 = 45.0;
const SEEN_HALF: f32 = 180.0;
const SEEN_FULL: f32 = 360.0;

struct QuerySquare {
    side: usize,
    values: Vec<f32>,
}

impl QuerySquare {
    fn made(side: usize, cell: impl Fn(usize, usize) -> f32) -> Self {
        let cells = (0..side).flat_map(|row| (0..side).map(move |column| (row, column)));
        Self { side, values: cells.map(|(row, column)| cell(row, column)).collect() }
    }

    fn at(&self, row: usize, column: usize) -> f32 {
        self.values.get(row.saturating_mul(self.side).saturating_add(column)).copied().unwrap_or(0.0)
    }

    fn times(&self, other: &Self) -> Self {
        Self::made(self.side, |row, column| {
            (0..self.side).map(|middle| self.at(row, middle) * other.at(middle, column)).sum()
        })
    }
}

fn pointed(model: &TinyLayout, content: &TokenRows, names: [&str; 2]) -> QuerySquare {
    let [head, pointer] = names;
    let last = PLAN_LAYERS.saturating_sub(1);
    let led = content.linear(&dense(model, &format!("{head}.{last}")));
    let asking = led.linear(&dense(model, &format!("{pointer}.q_proj")));
    let asked = led.linear(&dense(model, &format!("{pointer}.k_proj")));
    let scale = real(PLAN_POINTER).sqrt().recip();
    let met = asking.rows().flat_map(|one| {
        asked.rows().map(move |other| one.iter().zip(other).map(|(left, right)| left * right).sum::<f32>() * scale)
    });
    QuerySquare { side: asking.rows().count(), values: met.collect() }
}

pub(crate) struct OrderSeen {
    pub(crate) relative: Vec<f32>,
    pub(crate) successor: Vec<f32>,
}

pub(crate) fn ordered(model: &TinyLayout, content: &TokenRows) -> OrderSeen {
    let follows = pointed(model, content, ["decoder_roor_order_head", "decoder_roor_global_pointer"]);
    let side = follows.side;
    let barred = |row: usize, column: usize| follows.at(row, column) - if row == column { OWN_BAR } else { 0.0 };
    let successor = QuerySquare::made(side, barred);
    let before = pointed(model, content, ["decoder_order_head", "decoder_global_pointer"]);
    let likely =
        QuerySquare::made(side, |row, column| if row == column { 0.0 } else { sigmoid(successor.at(row, column)) });
    let total = |row: usize| (0..side).map(|column| likely.at(row, column)).sum::<f32>().max(1.0);
    let step = QuerySquare::made(side, |row, column| likely.at(row, column) / total(row));
    let mut power = QuerySquare { side, values: step.values.clone() };
    let mut reached = QuerySquare { side, values: step.values.clone() };
    for _ in 1..PLAN_FUSION_STEPS {
        let further = step.times(&power);
        power = QuerySquare::made(side, |row, column| further.at(row, column) * PLAN_DAMPING);
        reached = QuerySquare::made(side, |row, column| reached.at(row, column) + power.at(row, column));
    }
    let weight = model.weight("s2r_fusion.a").first().copied().unwrap_or(0.0);
    let fused = |row: usize, column: usize| {
        let chained = reached.at(row, column) - reached.at(column, row);
        chained.mul_add(weight, before.at(row, column) - before.at(column, row))
    };
    OrderSeen { relative: QuerySquare::made(side, fused).values, successor: successor.values }
}

fn numbers(model: &TinyLayout, maps: &FeatureMap) -> Vec<f32> {
    let cells = maps.side.saturating_mul(maps.side).max(1);
    let mut planes = maps.values.chunks(cells);
    let heed = shared_out(planes.next().unwrap_or(&[]));
    let pooled: Vec<f32> =
        planes.map(|plane| plane.iter().zip(&heed).map(|(value, share)| value * share).sum()).collect();
    let number = |place: usize| pooled.get(place).copied().unwrap_or(0.0);
    let quads = shared_out(pooled.get(..SEEN_QUARTERS).unwrap_or(&[]));
    let sure = quads.iter().copied().fold(f32::MIN, f32::max);
    let quarter = quads.iter().position(|share| *share >= sure).unwrap_or(0);
    let turned = real(quarter).mul_add(SEEN_QUARTER, number(SEEN_QUARTERS) * SEEN_EIGHTH);
    let roll = (turned + SEEN_HALF).rem_euclid(SEEN_FULL) - SEEN_HALF;
    let centres = model.weight("deform_head.bin_centers");
    let bent = |first: usize| {
        let bins: Vec<f32> = pooled.iter().skip(first).take(PLAN_WARP_BINS).copied().collect();
        shared_out(&bins).iter().zip(centres).map(|(share, centre)| share * centre).sum::<f32>()
    };
    let fine = SEEN_QUARTERS.saturating_add(2);
    let shear = number(SEEN_QUARTERS.saturating_add(1)) * SEEN_EIGHTH;
    vec![roll, sure, shear, bent(fine), bent(fine.saturating_add(PLAN_WARP_BINS))]
}

pub(crate) fn warped(model: &TinyLayout, level: &FeatureMap) -> Vec<f32> {
    let side = level.side;
    let step = |place: usize| -1.0 + 2.0 * real(place) / real(side.saturating_sub(1).max(1));
    let across = (0..side).flat_map(|_row| (0..side).map(step));
    let down = (0..side).flat_map(|row| (0..side).map(move |_column| step(row)));
    let places = FeatureMap { channels: 2, side, values: across.chain(down).collect() };
    let mut held = level.beside(&places);
    for (place, dilation) in WARP_STEPS.iter().copied().chain([0]).enumerate() {
        let key = format!("deform_head.body.{}", place.saturating_mul(2));
        let bias = model.weight(&format!("{key}.bias"));
        let weight = model.weight(&format!("{key}.weight"));
        let width = if dilation > 0 { 3 } else { 1 };
        let kernel = MapKernel {
            weight,
            bias,
            outputs: bias.len(),
            side: width,
            stride: 1,
            groups: 1,
            dilation: dilation.max(1),
        };
        held = held.convolved(&kernel);
        if dilation > 0 {
            held = held.fired(relu);
        }
    }
    numbers(model, &held)
}
