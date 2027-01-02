use sift_model::formula::TOKEN_INPUT;
use sift_model::published_reader::DecoderShape;
use sift_model::weights::Layout;

use crate::pack::PackFault;
use crate::pack::graph::{self, Builder, Built, output_at};
use crate::pack::ops::{
    self, SliceSpan, best_place, binary, cast_half, chosen, concat_values, linear, reduce_max, rms_norm, scalar_f32,
    scalar_i64, scalar_wide, shared_out, sliced_span, unsqueeze, vector_i64, widened,
};
use crate::pack::precision::Precision;
use crate::pack::weights::STREAM_DIVISOR;
use crate::session::decoding::{
    CHOSEN_OUTPUT, FEATURES_INPUT, PICTURED_INPUT, POSITIONS_INPUT, ROOM_WANTED, ROWS_WANTED, SURE_OUTPUT, cache_name,
};
use crate::signals::{ReaderDims, blank_signals, decoder_signals, stack_signals};

mod turns;
mod seen;
mod layer;
pub(crate) mod attending;
pub(crate) mod sight;
pub(crate) mod tower;
pub(crate) mod reseat;

use layer::ReaderLayer;
use seen::{CacheNames, reader_lengths, reader_seen};
use turns::reader_turns;

pub(crate) struct DecoderManner {
    body: &'static str,
    head: &'static str,
    asks_normed: bool,
}

pub(crate) const READER_MANNER: DecoderManner =
    DecoderManner { body: "model.", head: "lm_head.weight", asks_normed: false };
pub(crate) const DESCRIBER_MANNER: DecoderManner = DecoderManner {
    body: "language_model.model.",
    head: "language_model.model.embed_tokens.weight",
    asks_normed: true,
};

impl DecoderManner {
    fn tied(&self) -> bool {
        self.head.starts_with(self.body)
    }
}

#[derive(Clone, Copy)]
pub(crate) struct DecoderPlan<'a> {
    pub(crate) shape: &'a DecoderShape,
    pub(crate) manner: &'static DecoderManner,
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

fn write_head(builder: &mut Builder, states: &str, manner: &DecoderManner, eps: f32) -> Result<(), PackFault> {
    let from = vector_i64(builder, "the_last", &[-1]);
    let end = vector_i64(builder, "to_the_last", &[i64::MAX]);
    let last = sliced_span(builder, states, &SliceSpan { from: &from, until: &end, axis: 1 });
    let norm_weight = builder.weight_body("norm.weight")?;
    let normed = rms_norm(builder, &last, &norm_weight, eps);
    let head = builder.weight_plain(manner.head)?;
    let scores = linear(builder, &normed, &head);
    let mut wide = widened(builder, &scores);
    if manner.tied() && builder.precision().is_half() {
        let whole = scalar_wide(builder, "table_share", STREAM_DIVISOR);
        wide = binary(builder, "Mul", &wide, &whole);
    }
    let best = best_place(builder, &wide);
    output_at(builder, &best, CHOSEN_OUTPUT);
    let shares = shared_out(builder, &wide);
    let sure = reduce_max(builder, &shares);
    output_at(builder, &sure, SURE_OUTPUT);
    Ok(())
}

pub(crate) fn written(plan: DecoderPlan<'_>, layout: &Layout, precision: Precision) -> Result<Built, PackFault> {
    let DecoderPlan { shape, manner } = plan;
    let layout = layout.narrowed(|name| name.starts_with(manner.body) || name == manner.head);
    let mut builder = Builder::new(layout, precision);
    let eps = ops::stream_eps(&builder, shape.eps)?;
    let mut states = worded(&mut builder)?;
    let turns = reader_turns(&mut builder, POSITIONS_INPUT, shape);
    let (old_keys, recent_keys) = (cache_name("o", "k", 0), cache_name("r", "k", 0));
    let names = CacheNames { ids: TOKEN_INPUT, old_keys: &old_keys, recent_keys: &recent_keys };
    let lengths = reader_lengths(&mut builder, &names);
    let seen = reader_seen(&mut builder, &lengths);
    let layer =
        ReaderLayer { shape, asks_normed: manner.asks_normed, turns: &turns, seen: &seen, lengths: &lengths, eps };
    for number in 0..shape.layers {
        states = layer.written(&mut builder, &states, number)?;
    }
    write_head(&mut builder, &states, manner, eps)?;
    let signals = decoder_signals(ReaderDims::of(shape), precision.element());
    builder.finish(signals.inputs, signals.outputs)
}

pub(crate) fn stacked(shape: &DecoderShape, layout: &Layout, precision: Precision) -> Result<Built, PackFault> {
    let mut builder = Builder::new(layout.narrowed(|_| false), precision);
    for number in 0..shape.layers {
        let both = |part: &str| [cache_name("o", part, number), cache_name("f", part, number)];
        let keys = concat_values(&mut builder, &both("k"), 0);
        let values = concat_values(&mut builder, &both("v"), 0);
        output_at(&mut builder, &keys, &format!("{}_out", cache_name("o", "k", number)));
        output_at(&mut builder, &values, &format!("{}_out", cache_name("o", "v", number)));
    }
    let signals = stack_signals(ReaderDims::of(shape), precision.element());
    builder.finish(signals.inputs, signals.outputs)
}

pub(crate) fn blanked(shape: &DecoderShape, layout: &Layout, precision: Precision) -> Result<Built, PackFault> {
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
    let signals = blank_signals(ReaderDims::of(shape), precision.element());
    builder.finish(signals.inputs, signals.outputs)
}
