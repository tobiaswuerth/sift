use crate::recited::{Angles, applied, dot, placed, shared_out};
use crate::tiny_reader::{
    SIGHT_BASE, SIGHT_COLOURS, SIGHT_EPS, SIGHT_HEADS, SIGHT_HIDDEN, SIGHT_JOIN_EPS, SIGHT_LAYERS, SIGHT_MERGE,
    SIGHT_PATCH, SIGHT_SIDE, TinyReader,
};

const HALF_RANGE: f32 = 127.5;
const SIGHT_HEAD: usize = SIGHT_HIDDEN / SIGHT_HEADS;
const TANH_RISE: f32 = 0.797_884_6;
const TANH_CUBE: f32 = 0.044_715;
const ERF_REACH: f32 = 0.327_591_1;
const ERF_SHARES: [f32; 5] = [0.254_829_6, -0.284_496_74, 1.421_413_7, -1.453_152, 1.061_405_4];

pub struct PictureGiven<'a> {
    pub rows: usize,
    pub columns: usize,
    pub pixels: &'a [u8],
}

pub(crate) fn count(value: usize) -> f32 {
    f32::from(u16::try_from(value).unwrap_or(u16::MAX))
}

fn biased(reader: &TinyReader, part: &str, input: &[f32]) -> Vec<f32> {
    let weight = reader.weight(&format!("{part}.weight"));
    let bias = reader.weight(&format!("{part}.bias"));
    applied(weight, input).iter().zip(bias).map(|(value, bias)| value + bias).collect()
}

fn evened(reader: &TinyReader, part: &str, input: &[f32], eps: f32) -> Vec<f32> {
    let mean = input.iter().sum::<f32>() / count(input.len());
    let spread = input.iter().map(|value| (value - mean) * (value - mean)).sum::<f32>() / count(input.len());
    let root = (spread + eps).sqrt();
    let scale = reader.weight(&format!("{part}.weight"));
    let bias = reader.weight(&format!("{part}.bias"));
    input
        .iter()
        .zip(scale.iter().zip(bias))
        .map(|(value, (scale, bias))| (value - mean) / root * scale + bias)
        .collect()
}

fn gelu_tanh(value: f32) -> f32 {
    0.5 * value * (1.0 + (TANH_RISE * (TANH_CUBE * value * value).mul_add(value, value)).tanh())
}

fn erf(value: f32) -> f32 {
    let reach = ERF_REACH.mul_add(value.abs(), 1.0).recip();
    let series = ERF_SHARES.iter().rev().fold(0.0, |total, share| (total + share) * reach);
    series.mul_add(-(-value * value).exp(), 1.0).copysign(value)
}

pub(crate) fn gelu_erf(value: f32) -> f32 {
    0.5 * value * (1.0 + erf(value * std::f32::consts::FRAC_1_SQRT_2))
}

fn patch(picture: &PictureGiven<'_>, row: usize, column: usize) -> Vec<f32> {
    let width = picture.columns.saturating_mul(SIGHT_PATCH);
    let steps = || (0..SIGHT_PATCH).flat_map(|down| (0..SIGHT_PATCH).map(move |along| [down, along]));
    let value = |colour: usize, [down, along]: [usize; 2]| {
        let line = row.saturating_mul(SIGHT_PATCH).saturating_add(down);
        let dot = column.saturating_mul(SIGHT_PATCH).saturating_add(along);
        let at = line.saturating_mul(width).saturating_add(dot).saturating_mul(SIGHT_COLOURS);
        f32::from(picture.pixels.get(at.saturating_add(colour)).copied().unwrap_or(0)) / HALF_RANGE - 1.0
    };
    (0..SIGHT_COLOURS).flat_map(|colour| steps().map(move |step| value(colour, step))).collect()
}

struct GridTap {
    at: usize,
    share: f32,
}

fn grid_taps(index: usize, extent: usize) -> [GridTap; 2] {
    let across = i64::try_from(SIGHT_SIDE).unwrap_or(1);
    let (index, extent) = (i64::try_from(index).unwrap_or(0), i64::try_from(extent).unwrap_or(1));
    let doubled = extent.saturating_mul(2).max(1);
    let over = index.saturating_mul(2).saturating_add(1).saturating_mul(across).saturating_sub(extent);
    let (whole, rest) = (over.div_euclid(doubled), over.rem_euclid(doubled));
    let part = count(usize::try_from(rest).unwrap_or(0)) / count(usize::try_from(doubled).unwrap_or(1));
    let held = |tap: i64| usize::try_from(tap.clamp(0, across.saturating_sub(1))).unwrap_or(0);
    [GridTap { at: held(whole), share: 1.0 - part }, GridTap { at: held(whole.saturating_add(1)), share: part }]
}

fn position(reader: &TinyReader, picture: &PictureGiven<'_>, row: usize, column: usize) -> Vec<f32> {
    let table = reader.weight("visual.vision_model.embeddings.position_embedding.weight");
    let mut total = vec![0.0; SIGHT_HIDDEN];
    for down in grid_taps(row, picture.rows) {
        for along in grid_taps(column, picture.columns) {
            let at = down.at.saturating_mul(SIGHT_SIDE).saturating_add(along.at).saturating_mul(SIGHT_HIDDEN);
            let held = table.get(at..at.saturating_add(SIGHT_HIDDEN)).unwrap_or(&[]);
            total.iter_mut().zip(held).for_each(|(sum, value)| *sum += down.share * along.share * value);
        }
    }
    total
}

fn turning(row: usize, column: usize) -> Angles {
    let rates = SIGHT_HEAD.div_euclid(4);
    let rate = |turn: usize| SIGHT_BASE.powf(count(turn.saturating_mul(2)) / count(SIGHT_HEAD.div_euclid(2))).recip();
    let angles: Vec<f32> =
        [row, column].iter().flat_map(|place| (0..rates).map(move |turn| count(*place) * rate(turn))).collect();
    Angles {
        cos: angles.iter().map(|angle| angle.cos()).collect(),
        sin: angles.iter().map(|angle| angle.sin()).collect(),
    }
}

fn headed(flat: &[f32], turned: Option<&Angles>) -> Vec<Vec<f32>> {
    let (heads, _) = flat.as_chunks::<SIGHT_HEAD>();
    heads.iter().map(|head| turned.map_or_else(|| head.to_vec(), |turned| placed(head, turned))).collect()
}

struct PatchAsking {
    queries: Vec<Vec<f32>>,
    keys: Vec<Vec<f32>>,
    values: Vec<Vec<f32>>,
}

fn attended(asking: &[PatchAsking], own: &PatchAsking) -> Vec<f32> {
    let scale = count(SIGHT_HEAD).sqrt().recip();
    let mut heard = Vec::with_capacity(SIGHT_HIDDEN);
    for (head, query) in own.queries.iter().enumerate() {
        let key = |other: &PatchAsking| other.keys.get(head).map_or(0.0, |key| dot(query, key) * scale);
        let shares = shared_out(&asking.iter().map(key).collect::<Vec<f32>>());
        let mut mixed = vec![0.0; SIGHT_HEAD];
        for (other, share) in asking.iter().zip(&shares) {
            let value = other.values.get(head).map_or(&[][..], Vec::as_slice);
            mixed.iter_mut().zip(value).for_each(|(sum, value)| *sum += share * value);
        }
        heard.extend(mixed);
    }
    heard
}

fn layered(reader: &TinyReader, number: usize, states: &[Vec<f32>], turns: &[Angles]) -> Vec<Vec<f32>> {
    let part = |name: &str| format!("visual.vision_model.encoder.layers.{number}.{name}");
    let asking: Vec<PatchAsking> = states
        .iter()
        .zip(turns)
        .map(|(state, turned)| {
            let inner = evened(reader, &part("layer_norm1"), state, SIGHT_EPS);
            PatchAsking {
                queries: headed(&biased(reader, &part("self_attn.q_proj"), &inner), Some(turned)),
                keys: headed(&biased(reader, &part("self_attn.k_proj"), &inner), Some(turned)),
                values: headed(&biased(reader, &part("self_attn.v_proj"), &inner), None),
            }
        })
        .collect();
    states
        .iter()
        .zip(&asking)
        .map(|(state, own)| {
            let spoken = biased(reader, &part("self_attn.out_proj"), &attended(&asking, own));
            let summed: Vec<f32> = state.iter().zip(&spoken).map(|(held, added)| held + added).collect();
            let inner = evened(reader, &part("layer_norm2"), &summed, SIGHT_EPS);
            let risen: Vec<f32> = biased(reader, &part("mlp.fc1"), &inner).into_iter().map(gelu_tanh).collect();
            let fallen = biased(reader, &part("mlp.fc2"), &risen);
            summed.iter().zip(&fallen).map(|(held, added)| held + added).collect()
        })
        .collect()
}

fn joined(reader: &TinyReader, picture: &PictureGiven<'_>, states: &[Vec<f32>]) -> Vec<Vec<f32>> {
    let corners = || (0..SIGHT_MERGE).flat_map(|down| (0..SIGHT_MERGE).map(move |along| [down, along]));
    let blocks = (0..picture.rows.div_euclid(SIGHT_MERGE))
        .flat_map(|row| (0..picture.columns.div_euclid(SIGHT_MERGE)).map(move |column| [row, column]));
    let block = |[block_row, block_column]: [usize; 2]| {
        let state = |[down, along]: [usize; 2]| {
            let row = block_row.saturating_mul(SIGHT_MERGE).saturating_add(down);
            let column = block_column.saturating_mul(SIGHT_MERGE).saturating_add(along);
            states.get(row.saturating_mul(picture.columns).saturating_add(column)).map_or(&[][..], Vec::as_slice)
        };
        let wide: Vec<f32> = corners().flat_map(state).copied().collect();
        let risen: Vec<f32> = biased(reader, "mlp_AR.linear_1", &wide).into_iter().map(gelu_erf).collect();
        biased(reader, "mlp_AR.linear_2", &risen)
    };
    blocks.map(block).collect()
}

#[must_use]
pub fn sighted(reader: &TinyReader, picture: &PictureGiven<'_>) -> Vec<Vec<f32>> {
    let places = (0..picture.rows).flat_map(|row| (0..picture.columns).map(move |column| [row, column]));
    let places: Vec<[usize; 2]> = places.collect();
    let turns: Vec<Angles> = places.iter().map(|[row, column]| turning(*row, *column)).collect();
    let mut states: Vec<Vec<f32>> = places
        .iter()
        .map(|[row, column]| {
            let embedded =
                biased(reader, "visual.vision_model.embeddings.patch_embedding", &patch(picture, *row, *column));
            let lying = position(reader, picture, *row, *column);
            embedded.iter().zip(&lying).map(|(value, place)| value + place).collect()
        })
        .collect();
    for number in 0..SIGHT_LAYERS {
        states = layered(reader, number, &states, &turns);
    }
    let evened_twice = |state: &Vec<f32>| {
        let after = evened(reader, "visual.vision_model.post_layernorm", state, SIGHT_EPS);
        evened(reader, "mlp_AR.pre_norm", &after, SIGHT_JOIN_EPS)
    };
    let normed: Vec<Vec<f32>> = states.iter().map(evened_twice).collect();
    joined(reader, picture, &normed)
}
