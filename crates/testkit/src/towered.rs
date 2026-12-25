use crate::recited::{Angles, applied, dot, normed_by, placed, shared_out, silu};
use crate::sighted::{PictureGiven, count, gelu_erf};
use crate::tiny_describer::{
    TOWER_BASE, TOWER_HEADS, TOWER_HIDDEN, TOWER_LAYERS, TOWER_MERGE, TOWER_MIDDLE, TOWER_PATCH, TOWER_SPREAD,
};
use crate::tiny_reader::TinyReader;

const TOWER_HEAD: usize = TOWER_HIDDEN / TOWER_HEADS;
const TOWER_EVENNESS: f32 = 1.0e-5;

struct TowerPatch {
    place: [usize; 2],
    state: Vec<f32>,
}

struct TowerAsking {
    queries: Vec<Vec<f32>>,
    keys: Vec<Vec<f32>>,
    values: Vec<Vec<f32>>,
}

fn weighed(reader: &TinyReader, part: &str, input: &[f32]) -> Vec<f32> {
    applied(reader.weight(&format!("{part}.weight")), input)
}

fn evened(reader: &TinyReader, part: &str, input: &[f32], eps: f32) -> Vec<f32> {
    normed_by(input, reader.weight(&format!("{part}.weight")), eps)
}

const fn within(block: usize, each: usize, step: usize) -> usize {
    block.saturating_mul(each).saturating_add(step)
}

fn corners(place: [usize; 2], each: usize) -> impl Iterator<Item = [usize; 2]> {
    let [row, column] = place;
    let steps = (0..each).flat_map(move |down| (0..each).map(move |along| [down, along]));
    steps.map(move |[down, along]| [within(row, each, down), within(column, each, along)])
}

fn dots(picture: &PictureGiven<'_>, place: [usize; 2]) -> Vec<f32> {
    let width = picture.columns.saturating_mul(TOWER_PATCH);
    let byte = |[line, dot]: [usize; 2], colour: usize| {
        let at = within(within(line, width, dot), 3, colour);
        f32::from(picture.pixels.get(at).copied().unwrap_or(0))
    };
    let mut values = Vec::new();
    for (colour, (middle, spread)) in TOWER_MIDDLE.iter().zip(TOWER_SPREAD).enumerate() {
        values.extend(corners(place, TOWER_PATCH).map(|spot| (byte(spot, colour) / 255.0 - middle) / spread));
    }
    values
}

fn turned([row, column]: [usize; 2]) -> Angles {
    let turns = || (0..TOWER_HEAD.div_euclid(2)).step_by(2);
    let turning =
        |place: usize, power: usize| count(place) / TOWER_BASE.powf(count(power.saturating_mul(2)) / count(TOWER_HEAD));
    let by_row = turns().map(|turn| turning(row, turn));
    let by_column = turns().map(|turn| turning(column, turn.saturating_add(1)));
    let angles: Vec<f32> = by_row.chain(by_column).collect();
    Angles {
        cos: angles.iter().map(|angle| angle.cos()).collect(),
        sin: angles.iter().map(|angle| angle.sin()).collect(),
    }
}

fn heads(flat: &[f32]) -> Vec<Vec<f32>> {
    flat.as_chunks::<TOWER_HEAD>().0.iter().map(|head| head.to_vec()).collect()
}

fn asking(reader: &TinyReader, part: &str, inner: &[f32], turned: &Angles) -> TowerAsking {
    let made = |name: &str| heads(&weighed(reader, &format!("{part}.{name}"), inner));
    let lying = |all: Vec<Vec<f32>>| all.iter().map(|head| placed(head, turned)).collect();
    TowerAsking { queries: lying(made("q_proj")), keys: lying(made("k_proj")), values: made("v_proj") }
}

fn heard(all: &[TowerAsking], own: &TowerAsking) -> Vec<f32> {
    let mut spoken = Vec::new();
    for (head, query) in own.queries.iter().enumerate() {
        let keys = all.iter().filter_map(|other| other.keys.get(head));
        let shares = shared_out(&keys.map(|key| dot(query, key) / count(TOWER_HEAD).sqrt()).collect::<Vec<f32>>());
        let mut mixed = vec![0.0; TOWER_HEAD];
        for (value, share) in all.iter().filter_map(|other| other.values.get(head)).zip(shares) {
            mixed.iter_mut().zip(value).for_each(|(sum, value)| *sum += share * value);
        }
        spoken.extend(mixed);
    }
    spoken
}

fn added(one: &[f32], other: &[f32]) -> Vec<f32> {
    one.iter().zip(other).map(|(one, other)| one + other).collect()
}

fn pass_layer(reader: &TinyReader, number: usize, patches: &mut [TowerPatch]) {
    let part = |name: &str| format!("model.vision_encoder.transformer.layers.{number}.{name}");
    let ask = |patch: &TowerPatch| {
        let inner = evened(reader, &part("attention_norm"), &patch.state, TOWER_EVENNESS);
        asking(reader, &part("attention"), &inner, &turned(patch.place))
    };
    let all: Vec<TowerAsking> = patches.iter().map(ask).collect();
    for (patch, own) in patches.iter_mut().zip(&all) {
        let summed = added(&patch.state, &weighed(reader, &part("attention.o_proj"), &heard(&all, own)));
        let after = evened(reader, &part("ffn_norm"), &summed, TOWER_EVENNESS);
        let gate = weighed(reader, &part("feed_forward.gate_proj"), &after);
        let up = weighed(reader, &part("feed_forward.up_proj"), &after);
        let both: Vec<f32> = gate.iter().zip(&up).map(|(gate, up)| silu(*gate) * up).collect();
        patch.state = added(&summed, &weighed(reader, &part("feed_forward.down_proj"), &both));
    }
}

fn merged(reader: &TinyReader, patches: &[TowerPatch], block: [usize; 2]) -> Vec<f32> {
    let part = |name: &str| format!("model.vision_projection.{name}");
    let state = |place: [usize; 2]| patches.iter().find(|patch| patch.place == place).map(|patch| &patch.state);
    let held = corners(block, TOWER_MERGE).filter_map(state);
    let held: Vec<Vec<f32>> = held.map(|corner| evened(reader, &part("norm"), corner, reader.manner.eps)).collect();
    let by_value = |at: usize| held.iter().filter_map(move |corner| corner.get(at).copied());
    let wide: Vec<f32> = (0..TOWER_HIDDEN).flat_map(by_value).collect();
    let joined = weighed(reader, &part("patch_merger.merging_layer"), &wide);
    let risen: Vec<f32> = weighed(reader, &part("linear_1"), &joined).into_iter().map(gelu_erf).collect();
    weighed(reader, &part("linear_2"), &risen)
}

#[must_use]
pub fn towered(reader: &TinyReader, picture: &PictureGiven<'_>) -> Vec<Vec<f32>> {
    let grid =
        |rows: usize, columns: usize| (0..rows).flat_map(move |row| (0..columns).map(move |column| [row, column]));
    let seen = |place: [usize; 2]| {
        let embedded = weighed(reader, "model.vision_encoder.patch_conv", &dots(picture, place));
        TowerPatch { place, state: evened(reader, "model.vision_encoder.ln_pre", &embedded, TOWER_EVENNESS) }
    };
    let mut patches: Vec<TowerPatch> = grid(picture.rows, picture.columns).map(seen).collect();
    for number in 0..TOWER_LAYERS {
        pass_layer(reader, number, &mut patches);
    }
    let blocks = grid(picture.rows.div_euclid(TOWER_MERGE), picture.columns.div_euclid(TOWER_MERGE));
    blocks.map(|block| merged(reader, &patches, block)).collect()
}
