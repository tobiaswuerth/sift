use sift_model::formula::TOKEN_INPUT;
use sift_model::onnx::{Dimension, Element, ValueInfo};
use sift_model::published_reader::DecoderShape;

use crate::lines::strips::STRIP_HEIGHT;
use crate::patches::{PLACE_AXES, RASTER_COLOURS, TAPS_EACH};
use crate::prompting::PLACE_NUMBERS;
use crate::session::decoding::{
    AT_INPUT, CHOSEN_OUTPUT, DROPPED_INPUT, FEATURES_INPUT, PADDING_OLD_INPUT, PICTURED_INPUT, POSITIONS_INPUT,
    REAL_INPUT, ROOM_WANTED, ROWS_WANTED, SURE_OUTPUT, cache_name,
};
use crate::session::lining::{PICTURE_INPUT, REACH_OUTPUT, SPOTS_OUTPUT, WIDTHS_INPUT};
use crate::session::reseating::{PADDING_FRESH_INPUT, SEATS_INPUT};
use crate::session::viewing::{PATCHES_INPUT, PLACES_INPUT, SHARES_INPUT, TAPS_INPUT};

pub(crate) const ROWS_SIDE: &str = "rows";
pub(crate) const FRESH_SIDE: &str = "fresh";
pub(crate) const GATHERED_SIDE: &str = "gathered";
const STACKED_SIDE: &str = "stacked";
pub(crate) const TOKENS_SIDE: &str = "tokens";
pub(crate) const OLD_SIDE: &str = "old";
pub(crate) const RECENT_SIDE: &str = "recent";
pub(crate) const HELD_SIDE: &str = "held";
pub(crate) const PATCHES_SIDE: &str = "patches";
const BLOCKS_SIDE: &str = "blocks";

pub(crate) struct GraphSignals {
    pub(crate) inputs: Vec<ValueInfo>,
    pub(crate) outputs: Vec<ValueInfo>,
}

fn named(name: &str) -> Dimension {
    Dimension::Named(name.to_owned())
}

fn fixed(size: usize) -> Dimension {
    Dimension::Fixed(u64::try_from(size).unwrap_or(u64::MAX))
}

fn given(name: &str, element: Element, shape: Vec<Dimension>) -> ValueInfo {
    ValueInfo { name: name.to_owned(), element, shape }
}

pub(crate) fn tokens_input(name: &str) -> ValueInfo {
    given(name, Element::Int64, vec![named(ROWS_SIDE), named(TOKENS_SIDE)])
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ReaderDims {
    pub(crate) layers: usize,
    pub(crate) hidden: usize,
    pub(crate) kv_heads: usize,
    pub(crate) head_dim: usize,
}

impl ReaderDims {
    pub(crate) const fn of(shape: &DecoderShape) -> Self {
        Self { layers: shape.layers, hidden: shape.hidden, kv_heads: shape.kv_heads, head_dim: shape.head_dim }
    }
}

struct CacheShapes {
    shape: ReaderDims,
    element: Element,
    rows: &'static str,
}

impl CacheShapes {
    fn keys(&self, name: &str, length: &str) -> ValueInfo {
        let (shared, dim) = (fixed(self.shape.kv_heads), fixed(self.shape.head_dim));
        given(name, self.element, vec![named(self.rows), shared, dim, named(length)])
    }

    fn values(&self, name: &str, length: &str) -> ValueInfo {
        let (shared, dim) = (fixed(self.shape.kv_heads), fixed(self.shape.head_dim));
        given(name, self.element, vec![named(self.rows), shared, named(length), dim])
    }

    fn block(&self, block: &str, ending: &str, length: &str) -> Vec<ValueInfo> {
        let pair = |number: usize| {
            let [keys, values] = ["k", "v"].map(|part| format!("{}{ending}", cache_name(block, part, number)));
            [self.keys(&keys, length), self.values(&values, length)]
        };
        (0..self.shape.layers).flat_map(pair).collect()
    }
}

fn decoder_inputs(shape: ReaderDims, element: Element) -> Vec<ValueInfo> {
    let caches = CacheShapes { shape, element, rows: ROWS_SIDE };
    let mut all = vec![
        tokens_input(TOKEN_INPUT),
        given(FEATURES_INPUT, Element::Float, vec![named(ROWS_SIDE), named(TOKENS_SIDE), fixed(shape.hidden)]),
        tokens_input(PICTURED_INPUT),
        given(POSITIONS_INPUT, Element::Int64, vec![fixed(PLACE_NUMBERS), named(ROWS_SIDE), named(TOKENS_SIDE)]),
        given(REAL_INPUT, Element::Int64, vec![named(ROWS_SIDE), named(HELD_SIDE)]),
        given(AT_INPUT, Element::Int64, vec![fixed(1)]),
    ];
    all.extend(caches.block("o", "", OLD_SIDE));
    all.extend(caches.block("r", "", RECENT_SIDE));
    all
}

fn decoder_outputs(shape: ReaderDims, element: Element) -> Vec<ValueInfo> {
    let caches = CacheShapes { shape, element, rows: ROWS_SIDE };
    let one = |name: &str, kind: Element| given(name, kind, vec![named(ROWS_SIDE), fixed(1)]);
    let mut all = vec![one(CHOSEN_OUTPUT, Element::Int64), one(SURE_OUTPUT, Element::Float)];
    all.extend(caches.block("f", "", TOKENS_SIDE));
    all.extend(caches.block("r", "_out", RECENT_SIDE));
    all
}

pub(crate) fn decoder_signals(dims: ReaderDims, element: Element) -> GraphSignals {
    GraphSignals { inputs: decoder_inputs(dims, element), outputs: decoder_outputs(dims, element) }
}

pub(crate) fn stack_signals(dims: ReaderDims, element: Element) -> GraphSignals {
    let sized = |rows: &'static str| CacheShapes { shape: dims, element, rows };
    let mut inputs = sized(GATHERED_SIDE).block("o", "", TOKENS_SIDE);
    inputs.extend(sized(ROWS_SIDE).block("f", "", TOKENS_SIDE));
    GraphSignals { inputs, outputs: sized(STACKED_SIDE).block("o", "_out", TOKENS_SIDE) }
}

pub(crate) fn blank_signals(dims: ReaderDims, element: Element) -> GraphSignals {
    let caches = CacheShapes { shape: dims, element, rows: ROWS_SIDE };
    let mut outputs = caches.block("o", "", OLD_SIDE);
    outputs.extend(caches.block("r", "", RECENT_SIDE));
    let inputs = [ROWS_WANTED, ROOM_WANTED].map(|name| given(name, Element::Int64, vec![fixed(1)])).to_vec();
    GraphSignals { inputs, outputs }
}

fn count(name: &str) -> ValueInfo {
    given(name, Element::Int64, vec![named(name)])
}

pub(crate) fn fold_signals(dims: ReaderDims, element: Element) -> GraphSignals {
    let held = CacheShapes { shape: dims, element, rows: ROWS_SIDE };
    let mut inputs = held.block("o", "", OLD_SIDE);
    inputs.extend(held.block("r", "", RECENT_SIDE));
    inputs.extend([count(PADDING_OLD_INPUT), count(DROPPED_INPUT)]);
    GraphSignals { inputs, outputs: held.block("o", "_out", "joined") }
}

pub(crate) fn seat_signals(dims: ReaderDims, element: Element) -> GraphSignals {
    let held = CacheShapes { shape: dims, element, rows: ROWS_SIDE };
    let fresh = CacheShapes { shape: dims, element, rows: FRESH_SIDE };
    let mut inputs = held.block("o", "", OLD_SIDE);
    inputs.extend(fresh.block("f", "", TOKENS_SIDE));
    inputs.push(count(PADDING_FRESH_INPUT));
    inputs.push(given(SEATS_INPUT, Element::Int64, vec![named(FRESH_SIDE), fixed(1)]));
    GraphSignals { inputs, outputs: held.block("o", "_out", OLD_SIDE) }
}

fn sight_inputs(patch: usize) -> Vec<ValueInfo> {
    let grid = |last: usize| vec![named(ROWS_SIDE), named(PATCHES_SIDE), fixed(last)];
    let pixels = patch.saturating_mul(patch).saturating_mul(RASTER_COLOURS);
    vec![
        given(PATCHES_INPUT, Element::Float, grid(pixels)),
        given(TAPS_INPUT, Element::Int64, grid(TAPS_EACH)),
        given(SHARES_INPUT, Element::Float, grid(TAPS_EACH)),
        given(PLACES_INPUT, Element::Int64, grid(PLACE_AXES)),
        given(REAL_INPUT, Element::Int64, vec![named(ROWS_SIDE), named(PATCHES_SIDE)]),
    ]
}

pub(crate) fn sight_signals(patch: usize, hidden: usize) -> GraphSignals {
    let features = given(FEATURES_INPUT, Element::Float, vec![named(ROWS_SIDE), named(BLOCKS_SIDE), fixed(hidden)]);
    GraphSignals { inputs: sight_inputs(patch), outputs: vec![features] }
}

pub(crate) fn tower_signals(patch: usize, hidden: usize) -> GraphSignals {
    let mut signals = sight_signals(patch, hidden);
    signals.inputs.retain(|input| ![TAPS_INPUT, SHARES_INPUT].contains(&input.name.as_str()));
    signals
}

pub(crate) fn detector_signals() -> GraphSignals {
    let map = |name: &str| given(name, Element::Float, ["pages", "kinds", "rows", "columns"].map(named).to_vec());
    let sheet = vec![named("pages"), fixed(1), named("height"), named("width")];
    GraphSignals {
        inputs: vec![given(PICTURE_INPUT, Element::Float, sheet)],
        outputs: vec![map(SPOTS_OUTPUT), map(REACH_OUTPUT)],
    }
}

pub(crate) fn frame_signals() -> [ValueInfo; 2] {
    [(CHOSEN_OUTPUT, Element::Int64), (SURE_OUTPUT, Element::Float)]
        .map(|(name, element)| given(name, element, vec![named("strips"), named("frames"), fixed(1)]))
}

pub(crate) fn recogniser_signals() -> GraphSignals {
    let strips = vec![named("strips"), fixed(1), fixed(STRIP_HEIGHT), named("width")];
    let widths = given(WIDTHS_INPUT, Element::Int64, vec![named("strips")]);
    GraphSignals {
        inputs: vec![given(PICTURE_INPUT, Element::Float, strips), widths],
        outputs: frame_signals().to_vec(),
    }
}
