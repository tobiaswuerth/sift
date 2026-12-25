use sift_model::onnx::{Dimension, Element, ValueInfo};
use sift_model::published_layout::{BOX_NUMBERS, LayoutShape};
use sift_model::weights::Layout;

use crate::pack::PackFault;
use crate::pack::graph::{Builder, Built, output_at};
use crate::pack::ops::{binary, cast_half, scalar_wide, widened};
use crate::pack::precision::Precision;
use crate::pack::reading::GraphSignals;
use crate::session::outlining::{
    BOXES_OUTPUT, LOGITS_OUTPUT, PIXELS_INPUT, RELATIVE_OUTPUT, SUCCESSOR_OUTPUT, WARP_OUTPUT,
};

mod net;
mod backbone;
mod hybrid;
mod queries;
mod decoder;
mod order;
mod warp;

const BYTE_SHARE: f32 = 1.0 / 255.0;
const PICTURE_COLOURS: u64 = 3;
const WARP_NUMBERS: usize = 5;
const LAYOUT_USED: [&str; 14] = [
    "model.backbone.",
    "model.encoder_input_proj.",
    "model.encoder.",
    "model.decoder_input_proj.",
    "model.enc_output.",
    "model.enc_score_head.",
    "model.enc_bbox_head.",
    "model.decoder.",
    "model.decoder_order_head.",
    "model.decoder_global_pointer.",
    "model.decoder_roor_order_head.",
    "model.decoder_roor_global_pointer.",
    "model.s2r_fusion.",
    "model.deform_head.",
];
const LAST_ONLY: [&str; 3] =
    ["model.decoder.class_embed.", "model.decoder_order_head.", "model.decoder_roor_order_head."];
const UNUSED_ENDING: &str = ".num_batches_tracked";

fn sized(side: usize) -> Dimension {
    Dimension::Fixed(u64::try_from(side).unwrap_or(u64::MAX))
}

fn used(name: &str, last: usize) -> bool {
    let listed = LAYOUT_USED.iter().any(|part| name.starts_with(part)) && !name.ends_with(UNUSED_ENDING);
    let earlier = |part: &str| name.strip_prefix(part).is_some_and(|rest| !rest.starts_with(&format!("{last}.")));
    listed && !LAST_ONLY.iter().any(|part| earlier(part))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct LayoutSizes {
    pub(crate) side: usize,
    pub(crate) queries: usize,
    pub(crate) kinds: usize,
}

pub(crate) fn layout_signals(asked: &LayoutSizes) -> GraphSignals {
    let batch = || Dimension::Named(String::from("batch"));
    let count = sized(asked.queries);
    let rows = |name: &str, width: usize| ValueInfo {
        name: name.to_owned(),
        element: Element::Float,
        shape: vec![batch(), count.clone(), sized(width)],
    };
    let warp =
        ValueInfo { name: WARP_OUTPUT.to_owned(), element: Element::Float, shape: vec![batch(), sized(WARP_NUMBERS)] };
    let outputs = vec![
        rows(LOGITS_OUTPUT, asked.kinds),
        rows(BOXES_OUTPUT, BOX_NUMBERS),
        rows(RELATIVE_OUTPUT, asked.queries),
        rows(SUCCESSOR_OUTPUT, asked.queries),
        warp,
    ];
    let side = sized(asked.side);
    let sides = vec![batch(), Dimension::Fixed(PICTURE_COLOURS), side.clone(), side];
    let given = ValueInfo { name: PIXELS_INPUT.to_owned(), element: Element::Float, shape: sides };
    GraphSignals { inputs: vec![given], outputs }
}

pub(crate) fn written(shape: &LayoutShape, layout: &Layout, precision: Precision) -> Result<Built, PackFault> {
    let last = shape.layers.saturating_sub(1);
    let mut builder = Builder::new(layout.narrowed(|name| used(name, last)), precision);
    let unit = scalar_wide(&mut builder, "byte_share", BYTE_SHARE);
    let shares = binary(&mut builder, "Mul", PIXELS_INPUT, &unit);
    let picture = if precision.is_half() { cast_half(&mut builder, &shares) } else { shares };
    let levels = backbone::levels(&mut builder, &picture, shape)?;
    let levels = hybrid::projected(&mut builder, &levels, "encoder_input_proj")?;
    let levels = hybrid::pyramid(&mut builder, &levels, shape)?;
    let queried = queries::queried(&mut builder, &levels, shape)?;
    let decoded = decoder::decoded(&mut builder, &queried, shape)?;
    let ordered = order::ordered(&mut builder, &decoded.content, shape)?;
    let middle = levels.get(1).map_or("", String::as_str);
    let warped = warp::warped(&mut builder, middle, shape)?;
    let results = [
        (&decoded.logits, LOGITS_OUTPUT),
        (&decoded.boxes, BOXES_OUTPUT),
        (&ordered.relative, RELATIVE_OUTPUT),
        (&ordered.successor, SUCCESSOR_OUTPUT),
        (&warped, WARP_OUTPUT),
    ];
    for (value, name) in results {
        let wide = widened(&mut builder, value);
        output_at(&mut builder, &wide, name);
    }
    let sizes = LayoutSizes { side: shape.side, queries: shape.queries, kinds: shape.labels.len() };
    let GraphSignals { inputs, outputs } = layout_signals(&sizes);
    builder.finish(inputs, outputs)
}
