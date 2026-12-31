use sift_model::published_layout::LayoutShape;

use crate::pack::PackFault;
use crate::pack::graph::Builder;
use crate::pack::layout::net::biased;
use crate::pack::maths::square_root;
use crate::pack::ops::{binary, reduce_sum, scalar_f32, transposed, unary};

const SELF_BAR: f32 = 10_000.0;

pub(crate) struct OrderLogits {
    pub(crate) relative: String,
    pub(crate) successor: String,
}

fn real(value: usize) -> f32 {
    f32::from(u16::try_from(value).unwrap_or(u16::MAX))
}

fn pointed(builder: &mut Builder, content: &str, names: [&str; 2], shape: &LayoutShape) -> Result<String, PackFault> {
    let [head, pointer] = names;
    let last = shape.layers.saturating_sub(1);
    let led = biased(builder, content, &format!("{head}.{last}"))?;
    let asking = biased(builder, &led, &format!("{pointer}.q_proj"))?;
    let asked = biased(builder, &led, &format!("{pointer}.k_proj"))?;
    let turned = transposed(builder, &asked, &[0, 2, 1]);
    let met = binary(builder, "MatMul", &asking, &turned);
    let scale = scalar_f32(builder, "pointer_scale", square_root(real(shape.pointer)).recip())?;
    Ok(binary(builder, "Mul", &met, &scale))
}

fn closure(builder: &mut Builder, successor: &str, own: &str, shape: &LayoutShape) -> Result<String, PackFault> {
    let one = scalar_f32(builder, "one", 1.0)?;
    let others = binary(builder, "Sub", &one, own);
    let likely = unary(builder, "Sigmoid", successor);
    let likely = binary(builder, "Mul", &likely, &others);
    let total = reduce_sum(builder, &likely, &[-1], 1);
    let total = binary(builder, "Max", &total, &one);
    let step = binary(builder, "Div", &likely, &total);
    let damping = scalar_f32(builder, "damping", shape.damping)?;
    let (mut reached, mut power) = (step.clone(), step.clone());
    for _ in 1..shape.fusion_steps {
        let further = binary(builder, "MatMul", &step, &power);
        power = binary(builder, "Mul", &further, &damping);
        reached = binary(builder, "Add", &reached, &power);
    }
    let back = transposed(builder, &reached, &[0, 2, 1]);
    Ok(binary(builder, "Sub", &reached, &back))
}

pub(crate) fn ordered(builder: &mut Builder, content: &str, shape: &LayoutShape) -> Result<OrderLogits, PackFault> {
    let queries = shape.queries;
    let diagonal = |place: usize| if place.checked_rem(queries.saturating_add(1)) == Some(0) { 1.0 } else { 0.0 };
    let own: Vec<f32> = (0..queries.saturating_mul(queries)).map(diagonal).collect();
    let side = u64::try_from(queries).unwrap_or(u64::MAX);
    let own = builder.constant_float("own", vec![1, side, side], &own)?;
    let follows = pointed(builder, content, ["decoder_roor_order_head", "decoder_roor_global_pointer"], shape)?;
    let bar = scalar_f32(builder, "self_bar", SELF_BAR)?;
    let barred = binary(builder, "Mul", &own, &bar);
    let successor = binary(builder, "Sub", &follows, &barred);
    let before = pointed(builder, content, ["decoder_order_head", "decoder_global_pointer"], shape)?;
    let back = transposed(builder, &before, &[0, 2, 1]);
    let plain = binary(builder, "Sub", &before, &back);
    let chained = closure(builder, &successor, &own, shape)?;
    let weight = builder.weight_body("s2r_fusion.a")?;
    let weighed = binary(builder, "Mul", &chained, &weight);
    Ok(OrderLogits { relative: binary(builder, "Add", &weighed, &plain), successor })
}
