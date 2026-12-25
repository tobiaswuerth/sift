use sift_model::formula::TOKEN_INPUT;
use sift_model::onnx::{Dimension, Element, ValueInfo};
use sift_model::published_reader::ReaderShape;
use sift_model::weights::Layout;

use crate::pack::PackFault;
use crate::pack::graph::{self, Builder, Built, output_at};
use crate::pack::ops::{
    self, SliceSpan, best_place, binary, cast_half, chosen, concat_values, linear, reduce_max, rms_norm, scalar_f32,
    scalar_i64, shared_out, sliced_span, unsqueeze, vector_i64, widened,
};
use crate::pack::precision::Precision;
use crate::pack::weights::STREAM_DIVISOR;
use crate::prompting::PLACE_NUMBERS;
use crate::session::decoding::{
    AT_INPUT, CHOSEN_OUTPUT, FEATURES_INPUT, PICTURED_INPUT, POSITIONS_INPUT, REAL_INPUT, ROOM_WANTED, ROWS_WANTED,
    SURE_OUTPUT, cache_name,
};

mod turns;
mod seen;
mod layer;
pub(crate) mod sight;

use layer::ReaderLayer;
use seen::{CacheNames, reader_lengths, reader_seen};
use turns::reader_turns;

const HEAD_WEIGHT: &str = "lm_head.weight";
const ROWS_SIDE: &str = "rows";

fn named(name: &str) -> Dimension {
    Dimension::Named(name.to_owned())
}

fn fixed(size: usize) -> Dimension {
    Dimension::Fixed(u64::try_from(size).unwrap_or(u64::MAX))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ReaderDims {
    pub(crate) layers: usize,
    pub(crate) hidden: usize,
    pub(crate) kv_heads: usize,
    pub(crate) head_dim: usize,
}

impl ReaderDims {
    pub(crate) const fn of(shape: &ReaderShape) -> Self {
        Self { layers: shape.layers, hidden: shape.hidden, kv_heads: shape.kv_heads, head_dim: shape.head_dim }
    }
}

pub(crate) struct GraphSignals {
    pub(crate) inputs: Vec<ValueInfo>,
    pub(crate) outputs: Vec<ValueInfo>,
}

struct CacheShapes {
    shape: ReaderDims,
    element: Element,
    rows: &'static str,
}

impl CacheShapes {
    fn keys(&self, name: String, length: &str) -> ValueInfo {
        let (shared, dim) = (fixed(self.shape.kv_heads), fixed(self.shape.head_dim));
        ValueInfo { name, element: self.element, shape: vec![named(self.rows), shared, dim, named(length)] }
    }

    fn values(&self, name: String, length: &str) -> ValueInfo {
        let (shared, dim) = (fixed(self.shape.kv_heads), fixed(self.shape.head_dim));
        ValueInfo { name, element: self.element, shape: vec![named(self.rows), shared, named(length), dim] }
    }

    fn block(&self, block: &str, ending: &str, length: &str) -> Vec<ValueInfo> {
        let pair = |number: usize| {
            let (keys, values) = (cache_name(block, "k", number), cache_name(block, "v", number));
            [self.keys(format!("{keys}{ending}"), length), self.values(format!("{values}{ending}"), length)]
        };
        (0..self.shape.layers).flat_map(pair).collect()
    }
}

fn inputs(shape: ReaderDims, element: Element) -> Vec<ValueInfo> {
    let caches = CacheShapes { shape, element, rows: ROWS_SIDE };
    let int =
        |name: &str, sides: Vec<Dimension>| ValueInfo { name: name.to_owned(), element: Element::Int64, shape: sides };
    let features = vec![named("rows"), named("tokens"), fixed(shape.hidden)];
    let mut all = vec![
        graph::tokens_input(TOKEN_INPUT),
        ValueInfo { name: FEATURES_INPUT.to_owned(), element: Element::Float, shape: features },
        graph::tokens_input(PICTURED_INPUT),
        int(POSITIONS_INPUT, vec![fixed(PLACE_NUMBERS), named("rows"), named("tokens")]),
        int(REAL_INPUT, vec![named("rows"), named("held")]),
        int(AT_INPUT, vec![Dimension::Fixed(1)]),
    ];
    all.extend(caches.block("o", "", "old"));
    all.extend(caches.block("r", "", "recent"));
    all
}

fn outputs(shape: ReaderDims, element: Element) -> Vec<ValueInfo> {
    let caches = CacheShapes { shape, element, rows: ROWS_SIDE };
    let one = |name: &str, kind: Element| ValueInfo {
        name: name.to_owned(),
        element: kind,
        shape: vec![named("rows"), Dimension::Fixed(1)],
    };
    let mut all = vec![one(CHOSEN_OUTPUT, Element::Int64), one(SURE_OUTPUT, Element::Float)];
    all.extend(caches.block("f", "", "tokens"));
    all.extend(caches.block("r", "_out", "recent"));
    all
}

pub(crate) fn decoder_signals(dims: ReaderDims, element: Element) -> GraphSignals {
    GraphSignals { inputs: inputs(dims, element), outputs: outputs(dims, element) }
}

pub(crate) fn join_signals(dims: ReaderDims, element: Element) -> GraphSignals {
    let caches = CacheShapes { shape: dims, element, rows: ROWS_SIDE };
    let mut given = caches.block("o", "", "old");
    given.extend(caches.block("r", "", "recent"));
    GraphSignals { inputs: given, outputs: caches.block("o", "_out", "joined") }
}

pub(crate) fn stack_signals(dims: ReaderDims, element: Element) -> GraphSignals {
    let sized = |rows: &'static str| CacheShapes { shape: dims, element, rows };
    let mut given = sized("gathered").block("o", "", "tokens");
    given.extend(sized(ROWS_SIDE).block("f", "", "tokens"));
    GraphSignals { inputs: given, outputs: sized("stacked").block("o", "_out", "tokens") }
}

fn worded(builder: &mut Builder) -> Result<String, PackFault> {
    let words = graph::token_states(builder, "embed_tokens.weight")?;
    let features = if builder.precision().is_half() {
        let share = scalar_f32(builder, "stream_share", STREAM_DIVISOR.recip())?;
        let narrow = cast_half(builder, FEATURES_INPUT);
        binary(builder, "Mul", &narrow, &share)
    } else {
        FEATURES_INPUT.to_owned()
    };
    let zero = scalar_i64(builder, "zero", 0);
    let pictured = binary(builder, "Greater", PICTURED_INPUT, &zero);
    let pictured = unsqueeze(builder, &pictured, &[-1]);
    Ok(chosen(builder, &pictured, &features, &words))
}

fn write_head(builder: &mut Builder, states: &str, eps: f32) -> Result<(), PackFault> {
    let from = vector_i64(builder, "the_last", &[-1]);
    let end = vector_i64(builder, "to_the_last", &[i64::MAX]);
    let last = sliced_span(builder, states, &SliceSpan { from: &from, until: &end, axis: 1 });
    let norm_weight = builder.weight_body("norm.weight")?;
    let normed = rms_norm(builder, &last, &norm_weight, eps);
    let head = builder.weight_plain(HEAD_WEIGHT)?;
    let scores = linear(builder, &normed, &head);
    let wide = widened(builder, &scores);
    let best = best_place(builder, &wide);
    output_at(builder, &best, CHOSEN_OUTPUT);
    let shares = shared_out(builder, &wide);
    let sure = reduce_max(builder, &shares);
    output_at(builder, &sure, SURE_OUTPUT);
    Ok(())
}

pub(crate) fn written(shape: &ReaderShape, layout: &Layout, precision: Precision) -> Result<Built, PackFault> {
    let layout = layout.narrowed(|name| name.starts_with("model.") || name == HEAD_WEIGHT);
    let mut builder = Builder::new(layout, precision);
    let eps = ops::stream_eps(&builder, shape.eps)?;
    let mut states = worded(&mut builder)?;
    let turns = reader_turns(&mut builder, POSITIONS_INPUT, shape);
    let (old_keys, recent_keys) = (cache_name("o", "k", 0), cache_name("r", "k", 0));
    let names = CacheNames { ids: TOKEN_INPUT, old_keys: &old_keys, recent_keys: &recent_keys };
    let lengths = reader_lengths(&mut builder, &names);
    let seen = reader_seen(&mut builder, &lengths);
    let layer = ReaderLayer { shape, turns: &turns, seen: &seen, lengths: &lengths, eps };
    for number in 0..shape.layers {
        states = layer.written(&mut builder, &states, number)?;
    }
    write_head(&mut builder, &states, eps)?;
    let signals = decoder_signals(ReaderDims::of(shape), precision.element());
    builder.finish(signals.inputs, signals.outputs)
}

struct Joining {
    other: &'static str,
    key_axis: i64,
    value_axis: i64,
}

const ALONG_LENGTH: Joining = Joining { other: "r", key_axis: 3, value_axis: 2 };
const ALONG_ROWS: Joining = Joining { other: "f", key_axis: 0, value_axis: 0 };

fn concatenated(layers: usize, layout: &Layout, precision: Precision, joining: &Joining) -> Builder {
    let mut builder = Builder::new(layout.narrowed(|_| false), precision);
    for number in 0..layers {
        let both = |part: &str| [cache_name("o", part, number), cache_name(joining.other, part, number)];
        let keys = concat_values(&mut builder, &both("k"), joining.key_axis);
        let values = concat_values(&mut builder, &both("v"), joining.value_axis);
        output_at(&mut builder, &keys, &format!("{}_out", cache_name("o", "k", number)));
        output_at(&mut builder, &values, &format!("{}_out", cache_name("o", "v", number)));
    }
    builder
}

pub(crate) fn joined(shape: &ReaderShape, layout: &Layout, precision: Precision) -> Result<Built, PackFault> {
    let signals = join_signals(ReaderDims::of(shape), precision.element());
    concatenated(shape.layers, layout, precision, &ALONG_LENGTH).finish(signals.inputs, signals.outputs)
}

pub(crate) fn stacked(shape: &ReaderShape, layout: &Layout, precision: Precision) -> Result<Built, PackFault> {
    let signals = stack_signals(ReaderDims::of(shape), precision.element());
    concatenated(shape.layers, layout, precision, &ALONG_ROWS).finish(signals.inputs, signals.outputs)
}

pub(crate) fn blanked(shape: &ReaderShape, layout: &Layout, precision: Precision) -> Result<Built, PackFault> {
    let mut builder = Builder::new(layout.narrowed(|_| false), precision);
    let nothing = scalar_f32(&mut builder, "nothing", 0.0)?;
    let shared = vector_i64(&mut builder, "shared", &[i64::try_from(shape.kv_heads).unwrap_or(i64::MAX)]);
    let width = vector_i64(&mut builder, "width", &[i64::try_from(shape.head_dim).unwrap_or(i64::MAX)]);
    let one = vector_i64(&mut builder, "one_column", &[1]);
    let rows = ROWS_WANTED.to_owned();
    for number in 0..shape.layers {
        for (block, length) in [("o", one.clone()), ("r", ROOM_WANTED.to_owned())] {
            let keys = concat_values(&mut builder, &[rows.clone(), shared.clone(), width.clone(), length.clone()], 0);
            let values = concat_values(&mut builder, &[rows.clone(), shared.clone(), length, width.clone()], 0);
            let keys = binary(&mut builder, "Expand", &nothing, &keys);
            let values = binary(&mut builder, "Expand", &nothing, &values);
            output_at(&mut builder, &keys, &cache_name(block, "k", number));
            output_at(&mut builder, &values, &cache_name(block, "v", number));
        }
    }
    let caches = CacheShapes { shape: ReaderDims::of(shape), element: precision.element(), rows: ROWS_SIDE };
    let count =
        |name: &str| ValueInfo { name: name.to_owned(), element: Element::Int64, shape: vec![Dimension::Fixed(1)] };
    let mut made = caches.block("o", "", "old");
    made.extend(caches.block("r", "", "recent"));
    builder.finish(vec![count(ROWS_WANTED), count(ROOM_WANTED)], made)
}
