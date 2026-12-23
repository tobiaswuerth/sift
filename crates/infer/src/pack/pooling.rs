use crate::pack::graph::Builder;
use crate::pack::masks::present;
use crate::pack::ops::{binary, cast_float, chosen, precise, reduce_sum, scalar_wide, unsqueeze};

pub(crate) fn mean_states(builder: &mut Builder, states: &str, attention_mask: &str) -> String {
    precise(builder, [states], |builder, [states]| {
        let weights = cast_float(builder, attention_mask);
        let counts = reduce_sum(builder, &weights, &[1], 1);
        let present = present(builder, attention_mask);
        let shown = unsqueeze(builder, &present, &[2]);
        let nothing = scalar_wide(builder, "absent", 0.0);
        let kept = chosen(builder, &shown, &states, &nothing);
        let total = reduce_sum(builder, &kept, &[1], 0);
        binary(builder, "Div", &total, &counts)
    })
}
