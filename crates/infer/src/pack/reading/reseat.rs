use sift_model::published_reader::DecoderShape;
use sift_model::weights::Layout;

use crate::pack::PackFault;
use crate::pack::graph::{Builder, Built, OutputNode, integer, write_output};
use crate::pack::ops::{binary, concat_values, scalar_f32, shape_of, shape_part, vector_i64};
use crate::pack::precision::Precision;
use crate::session::decoding::{DROPPED_INPUT, PADDING_OLD_INPUT, cache_name};
use crate::session::reseating::{PADDING_FRESH_INPUT, SEATS_INPUT};
use crate::signals::{ReaderDims, fold_signals, seat_signals};

const CACHE_LENGTHS: [CacheLength; 2] = [CacheLength { part: "k", axis: 3 }, CacheLength { part: "v", axis: 2 }];

#[derive(Clone, Copy)]
struct CacheLength {
    part: &'static str,
    axis: i64,
}

struct CacheFilling {
    nothing: String,
    shared: String,
    width: String,
    rows: String,
    padding: String,
}

fn counted(graph: &mut Builder, input: &str) -> String {
    let sides = shape_of(graph, input);
    shape_part(graph, &sides, 0)
}

impl CacheFilling {
    fn of(builder: &mut Builder, shape: &DecoderShape, rows: &str, padding: &str) -> Result<Self, PackFault> {
        let whole = |size: usize| i64::try_from(size).unwrap_or(i64::MAX);
        Ok(Self {
            nothing: scalar_f32(builder, "nothing", 0.0)?,
            shared: vector_i64(builder, "shared", &[whole(shape.kv_heads)]),
            width: vector_i64(builder, "width", &[whole(shape.head_dim)]),
            rows: counted(builder, rows),
            padding: counted(builder, padding),
        })
    }

    fn zeros(&self, builder: &mut Builder, axis: i64) -> String {
        let [rows, shared, width, padding] = [&self.rows, &self.shared, &self.width, &self.padding].map(String::clone);
        let sides =
            if axis == CACHE_LENGTHS[0].axis { [rows, shared, width, padding] } else { [rows, shared, padding, width] };
        let wanted = concat_values(builder, &sides, 0);
        binary(builder, "Expand", &self.nothing, &wanted)
    }
}

pub(crate) fn folded(shape: &DecoderShape, layout: &Layout, precision: Precision) -> Result<Built, PackFault> {
    let mut builder = Builder::new(layout.narrowed(|_| false), precision);
    let filling = CacheFilling::of(&mut builder, shape, &cache_name("o", "k", 0), PADDING_OLD_INPUT)?;
    let far = vector_i64(&mut builder, "far", &[i64::MAX]);
    let dropped = counted(&mut builder, DROPPED_INPUT);
    let zeros = CACHE_LENGTHS.map(|length| filling.zeros(&mut builder, length.axis));
    for number in 0..shape.layers {
        for (CacheLength { part, axis }, before) in CACHE_LENGTHS.iter().zip(&zeros) {
            let old = cache_name("o", part, number);
            let along = vector_i64(&mut builder, "length_axis", &[*axis]);
            let kept = builder.operator("Slice", &[&old, &dropped, &far, &along], Vec::new());
            let recent = cache_name("r", part, number);
            let joined = [before.as_str(), &kept, &recent];
            let node = OutputNode { operator: "Concat", inputs: &joined, attributes: vec![integer("axis", *axis)] };
            write_output(&mut builder, node, &format!("{old}_out"));
        }
    }
    let signals = fold_signals(ReaderDims::of(shape), precision.element());
    builder.finish(signals.inputs, signals.outputs)
}

pub(crate) fn seated(shape: &DecoderShape, layout: &Layout, precision: Precision) -> Result<Built, PackFault> {
    let mut builder = Builder::new(layout.narrowed(|_| false), precision);
    let filling = CacheFilling::of(&mut builder, shape, &cache_name("f", "k", 0), PADDING_FRESH_INPUT)?;
    let zeros = CACHE_LENGTHS.map(|length| filling.zeros(&mut builder, length.axis));
    for number in 0..shape.layers {
        for (CacheLength { part, axis }, ahead) in CACHE_LENGTHS.iter().zip(&zeros) {
            let old = cache_name("o", part, number);
            let wide = concat_values(&mut builder, &[ahead.clone(), cache_name("f", part, number)], *axis);
            let seated = [old.as_str(), SEATS_INPUT, &wide];
            let node = OutputNode { operator: "ScatterND", inputs: &seated, attributes: Vec::new() };
            write_output(&mut builder, node, &format!("{old}_out"));
        }
    }
    let signals = seat_signals(ReaderDims::of(shape), precision.element());
    builder.finish(signals.inputs, signals.outputs)
}
