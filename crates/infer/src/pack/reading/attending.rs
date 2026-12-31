use crate::pack::PackFault;
use crate::pack::graph::Builder;
use crate::pack::maths::square_root;
use crate::pack::ops::{binary, chosen, precise, scalar_f32, scalar_i64, shared_out, transposed, unsqueeze};
use crate::pack::reading::seen::shut;
use crate::pack::reading::turns::{ReaderTurns, turned_by};
use crate::pack::shapes::{headed, joined};
use crate::session::decoding::REAL_INPUT;

pub(crate) fn whole(value: usize) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

pub(crate) struct LayerManner {
    pub(crate) layers: &'static str,
    pub(crate) before: &'static str,
    pub(crate) attention: &'static str,
    pub(crate) spoken: &'static str,
    pub(crate) after: &'static str,
    pub(crate) project: fn(&mut Builder, &str, &str) -> Result<String, PackFault>,
    pub(crate) even: fn(&mut Builder, &str, &str, f32) -> Result<String, PackFault>,
    pub(crate) feed: fn(&mut Builder, &str, &str) -> Result<String, PackFault>,
}

pub(crate) struct LayerSizes {
    pub(crate) layers: usize,
    pub(crate) hidden: usize,
    pub(crate) heads: usize,
    pub(crate) eps: f32,
}

struct PatchLayer<'a> {
    manner: &'a LayerManner,
    sizes: &'a LayerSizes,
    turns: &'a ReaderTurns,
    seen: &'a str,
}

impl PatchLayer<'_> {
    fn head(&self) -> usize {
        self.sizes.hidden.checked_div(self.sizes.heads).unwrap_or(0)
    }

    fn split(&self, builder: &mut Builder, inner: &str, part: &str) -> Result<String, PackFault> {
        let flat = (self.manner.project)(builder, inner, part)?;
        Ok(headed(builder, &flat, self.sizes.heads, self.head()))
    }

    fn heard(&self, builder: &mut Builder, inner: &str, part: &str) -> Result<String, PackFault> {
        let query = self.split(builder, inner, &format!("{part}.q_proj"))?;
        let query = turned_by(builder, &query, self.turns);
        let key = self.split(builder, inner, &format!("{part}.k_proj"))?;
        let key = turned_by(builder, &key, self.turns);
        let value = self.split(builder, inner, &format!("{part}.v_proj"))?;
        let size = f32::from(u16::try_from(self.head()).unwrap_or(u16::MAX));
        let scale = scalar_f32(builder, "attention_scale", square_root(size).recip())?;
        let query = binary(builder, "Mul", &query, &scale);
        let key = transposed(builder, &key, &[0, 1, 3, 2]);
        let scores = binary(builder, "MatMul", &query, &key);
        let shut = shut(builder)?;
        let masked = chosen(builder, self.seen, &scores, &shut);
        let weights = precise(builder, [&masked], |builder, [wide]| shared_out(builder, &wide));
        let mixed = binary(builder, "MatMul", &weights, &value);
        Ok(joined(builder, &mixed, self.sizes.hidden))
    }

    fn written(&self, builder: &mut Builder, states: &str, layer: &str) -> Result<String, PackFault> {
        let LayerManner { before, attention, spoken, after, project, even, feed, .. } = self.manner;
        let inner = even(builder, states, &format!("{layer}.{before}"), self.sizes.eps)?;
        let heard = self.heard(builder, &inner, &format!("{layer}.{attention}"))?;
        let said = project(builder, &heard, &format!("{layer}.{attention}.{spoken}"))?;
        let summed = binary(builder, "Add", states, &said);
        let normed = even(builder, &summed, &format!("{layer}.{after}"), self.sizes.eps)?;
        let fed = feed(builder, &normed, layer)?;
        Ok(binary(builder, "Add", &summed, &fed))
    }
}

pub(crate) fn attended(
    builder: &mut Builder,
    embedded: String,
    turns: &ReaderTurns,
    sizes: &LayerSizes,
    manner: &LayerManner,
) -> Result<String, PackFault> {
    let zero = scalar_i64(builder, "zero", 0);
    let real = binary(builder, "Greater", REAL_INPUT, &zero);
    let seen = unsqueeze(builder, &real, &[1, 2]);
    let layer = PatchLayer { manner, sizes, turns, seen: &seen };
    let mut states = embedded;
    for number in 0..sizes.layers {
        states = layer.written(builder, &states, &format!("{}.{number}", manner.layers))?;
    }
    Ok(states)
}
