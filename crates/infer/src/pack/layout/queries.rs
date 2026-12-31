use sift_model::published_layout::{BOX_NUMBERS, LayoutShape};

use crate::pack::PackFault;
use crate::pack::graph::{Builder, integer, paired};
use crate::pack::layout::hybrid::projected;
use crate::pack::layout::net::{biased, evened, mlp};
use crate::pack::maths::logarithm;
use crate::pack::ops::{binary, concat_values, reduce_max, reshaped, transposed, unsqueeze, vector_i64};
use crate::pack::precision::narrowed;

const GRID_SHARE: f32 = 0.05;
const VALID_EDGE: f32 = 0.01;
const FAR_OUT: f32 = 1.0e4;
const BOX_HEAD_DEPTH: usize = 3;

pub(crate) struct QueriesPicked {
    pub(crate) source: String,
    pub(crate) content: String,
    pub(crate) boxes: String,
}

fn whole(value: usize) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

fn real(value: usize) -> f32 {
    f32::from(u16::try_from(value).unwrap_or(u16::MAX))
}

struct Anchors {
    places: Vec<f32>,
    valid: Vec<f32>,
}

fn logit(share: f32) -> f32 {
    let share = f64::from(share);
    narrowed(logarithm(share / (1.0 - share)))
}

fn anchors(shape: &LayoutShape) -> Anchors {
    let mut made = Anchors { places: Vec::new(), valid: Vec::new() };
    let mut reach = GRID_SHARE / 2.0;
    for stride in &shape.strides {
        let side = shape.side.checked_div(*stride).unwrap_or(0);
        let (low, high) = (0.5 - reach, 0.5 + reach);
        let corners = [low, low, high, low, high, high, low, high];
        for (row, column) in (0..side).flat_map(|row| (0..side).map(move |column| (row, column))) {
            let centre = [(real(column) + 0.5) / real(side), (real(row) + 0.5) / real(side)];
            let numbers = || centre.into_iter().chain(corners);
            let valid = numbers().all(|number| number > VALID_EDGE && number < 1.0 - VALID_EDGE);
            made.places.extend(numbers().map(|number| if valid { logit(number) } else { FAR_OUT }));
            made.valid.push(if valid { 1.0 } else { 0.0 });
        }
        reach *= 2.0;
    }
    made
}

fn sources(builder: &mut Builder, levels: &[String], shape: &LayoutShape) -> Result<String, PackFault> {
    let projections = projected(builder, levels, "decoder_input_proj")?;
    let flat = vector_i64(builder, "flat", &[0, whole(shape.hidden), -1]);
    let mut lined = Vec::with_capacity(projections.len());
    for level in &projections {
        let rows = reshaped(builder, level, &flat);
        lined.push(transposed(builder, &rows, &[0, 2, 1]));
    }
    Ok(concat_values(builder, &lined, 1))
}

pub(crate) fn queried(
    builder: &mut Builder,
    levels: &[String],
    shape: &LayoutShape,
) -> Result<QueriesPicked, PackFault> {
    let source = sources(builder, levels, shape)?;
    let Anchors { places, valid } = anchors(shape);
    let cells = u64::try_from(valid.len()).unwrap_or(u64::MAX);
    let numbers = u64::try_from(BOX_NUMBERS).unwrap_or(u64::MAX);
    let placed = builder.constant_float("anchors", vec![1, cells, numbers], &places)?;
    let kept = builder.constant_float("valid", vec![1, cells, 1], &valid)?;
    let memory = binary(builder, "Mul", &source, &kept);
    let widened = biased(builder, &memory, "enc_output.0")?;
    let held = evened(builder, &widened, "enc_output.1")?;
    let classes = biased(builder, &held, "enc_score_head")?;
    let offsets = mlp(builder, &held, "enc_bbox_head", BOX_HEAD_DEPTH)?;
    let boxes = binary(builder, "Add", &offsets, &placed);
    let scores = reduce_max(builder, &classes);
    let count = vector_i64(builder, "queries", &[whole(shape.queries)]);
    let attributes = vec![integer("axis", 1), integer("largest", 1), integer("sorted", 1)];
    let [_, picked] = paired(builder, "TopK", &[&scores, &count], attributes);
    let picks = unsqueeze(builder, &picked, &[-1]);
    let content = builder.operator("GatherND", &[&held, &picks], vec![integer("batch_dims", 1)]);
    let boxes = builder.operator("GatherND", &[&boxes, &picks], vec![integer("batch_dims", 1)]);
    Ok(QueriesPicked { source, content, boxes })
}
