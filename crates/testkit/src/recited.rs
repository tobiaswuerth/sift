use crate::tiny_reader::{
    READER_HEAD, READER_HEADS, READER_HIDDEN, READER_LAYERS, READER_SECTIONS, READER_SHARED, READER_THETA, TinyReader,
};

#[derive(Clone, Debug, PartialEq)]
pub enum TokenSight {
    Word(u32),
    Picture(Vec<f32>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct PromptToken {
    pub sight: TokenSight,
    pub place: [u32; 3],
}

pub(crate) struct Angles {
    pub(crate) cos: Vec<f32>,
    pub(crate) sin: Vec<f32>,
}

pub(crate) fn applied(weight: &[f32], input: &[f32]) -> Vec<f32> {
    weight
        .chunks_exact(input.len().max(1))
        .map(|row| row.iter().zip(input).map(|(left, right)| left * right).sum())
        .collect()
}

fn normed(reader: &TinyReader, input: &[f32], scale: &[f32]) -> Vec<f32> {
    normed_by(input, scale, reader.manner.eps)
}

pub(crate) fn normed_by(input: &[f32], scale: &[f32], eps: f32) -> Vec<f32> {
    let squares: f32 = input.iter().map(|value| value * value).sum();
    let count = f32::from(u16::try_from(input.len()).unwrap_or(u16::MAX));
    let root = (squares / count + eps).sqrt();
    input.iter().zip(scale).map(|(value, scale)| value / root * scale).collect()
}

fn turning(place: [u32; 3]) -> Angles {
    let sections = READER_SECTIONS.iter().zip(place).flat_map(|(count, number)| std::iter::repeat_n(number, *count));
    let angles: Vec<f32> = sections
        .zip(0_u16..)
        .map(|(number, turn)| {
            let power = f32::from(turn.saturating_mul(2)) / f32::from(u16::try_from(READER_HEAD).unwrap_or(u16::MAX));
            f32::from(u16::try_from(number).unwrap_or(u16::MAX)) / READER_THETA.powf(power)
        })
        .collect();
    Angles {
        cos: angles.iter().map(|angle| angle.cos()).collect(),
        sin: angles.iter().map(|angle| angle.sin()).collect(),
    }
}

pub(crate) fn placed(head: &[f32], turned: &Angles) -> Vec<f32> {
    let (first, second) = head.split_at(head.len().div_euclid(2));
    let pairs = || first.iter().zip(second).zip(turned.cos.iter().zip(&turned.sin));
    let front = pairs().map(|((near, far), (cos, sin))| near * cos - far * sin);
    let back = pairs().map(|((near, far), (cos, sin))| far * cos + near * sin);
    front.chain(back).collect()
}

fn heads_placed(reader: &TinyReader, flat: &[f32], scale: Option<&[f32]>, turned: &Angles) -> Vec<Vec<f32>> {
    let even = |head: &[f32]| scale.map_or_else(|| head.to_vec(), |scale| normed(reader, head, scale));
    flat.as_chunks::<READER_HEAD>().0.iter().map(|head| placed(&even(head), turned)).collect()
}

pub(crate) fn dot(left: &[f32], right: &[f32]) -> f32 {
    left.iter().zip(right).map(|(left, right)| left * right).sum()
}

pub(crate) fn shared_out(scores: &[f32]) -> Vec<f32> {
    let most = scores.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let raised: Vec<f32> = scores.iter().map(|score| (score - most).exp()).collect();
    let total: f32 = raised.iter().sum();
    raised.iter().map(|value| value / total).collect()
}

struct Recalled {
    keys: Vec<Vec<Vec<f32>>>,
    values: Vec<Vec<Vec<f32>>>,
}

fn heard_by(query: &[f32], heard: &Recalled, group: usize) -> Vec<f32> {
    let scale = f32::from(u16::try_from(READER_HEAD).unwrap_or(u16::MAX)).sqrt().recip();
    let mut out = Vec::new();
    for (number, head) in query.as_chunks::<READER_HEAD>().0.iter().enumerate() {
        let source = number.div_euclid(group.max(1));
        let keys = heard.keys.iter().filter_map(|token| token.get(source));
        let scores: Vec<f32> = keys.map(|key| dot(head, key) * scale).collect();
        let weights = shared_out(&scores);
        let values = heard.values.iter().filter_map(|token| token.get(source));
        let mut mixed = vec![0.0_f32; READER_HEAD];
        for (weight, value) in weights.iter().zip(values) {
            mixed.iter_mut().zip(value).for_each(|(sum, part)| *sum += weight * part);
        }
        out.extend(mixed);
    }
    out
}

pub(crate) fn silu(value: f32) -> f32 {
    value / (1.0 + (-value).exp())
}

fn layered(reader: &TinyReader, number: usize, states: &[Vec<f32>], turns: &[Angles]) -> Vec<Vec<f32>> {
    let named = |name: &str| reader.weight(&format!("{}.layers.{number}.{name}.weight", reader.manner.body));
    let scale = |name: &str| reader.manner.asks_normed.then(|| named(name));
    let group = READER_HEADS.div_euclid(READER_SHARED);
    let mut heard = Recalled { keys: Vec::new(), values: Vec::new() };
    let mut out = Vec::new();
    for (state, turned) in states.iter().zip(turns) {
        let inner = normed(reader, state, named("input_layernorm"));
        let query =
            heads_placed(reader, &applied(named("self_attn.q_proj"), &inner), scale("self_attn.q_norm"), turned)
                .concat();
        heard.keys.push(heads_placed(
            reader,
            &applied(named("self_attn.k_proj"), &inner),
            scale("self_attn.k_norm"),
            turned,
        ));
        let value = applied(named("self_attn.v_proj"), &inner);
        heard.values.push(value.as_chunks::<READER_HEAD>().0.iter().map(|head| head.to_vec()).collect());
        let spoken = applied(named("self_attn.o_proj"), &heard_by(&query, &heard, group));
        let summed: Vec<f32> = state.iter().zip(&spoken).map(|(state, spoken)| state + spoken).collect();
        let after = normed(reader, &summed, named("post_attention_layernorm"));
        let gate = applied(named("mlp.gate_proj"), &after);
        let up = applied(named("mlp.up_proj"), &after);
        let both: Vec<f32> = gate.iter().zip(&up).map(|(gate, up)| silu(*gate) * up).collect();
        let down = applied(named("mlp.down_proj"), &both);
        out.push(summed.iter().zip(&down).map(|(summed, down)| summed + down).collect());
    }
    out
}

fn worded(reader: &TinyReader, sight: &TokenSight) -> Vec<f32> {
    match sight {
        TokenSight::Picture(features) => features.clone(),
        TokenSight::Word(id) => {
            let table = reader.weight(&format!("{}.embed_tokens.weight", reader.manner.body));
            let row = usize::try_from(*id).unwrap_or(usize::MAX);
            table.as_chunks::<READER_HIDDEN>().0.get(row).map_or_else(Vec::new, |row| row.to_vec())
        }
    }
}

fn scored(reader: &TinyReader, tokens: &[PromptToken]) -> Option<Vec<f32>> {
    let turns: Vec<Angles> = tokens.iter().map(|token| turning(token.place)).collect();
    let mut states: Vec<Vec<f32>> = tokens.iter().map(|token| worded(reader, &token.sight)).collect();
    for number in 0..READER_LAYERS {
        states = layered(reader, number, &states, &turns);
    }
    let last = normed(reader, states.last()?, reader.weight(&format!("{}.norm.weight", reader.manner.body)));
    Some(applied(reader.weight(&format!("{}.weight", reader.manner.head)), &last))
}

#[must_use]
pub fn next_word(reader: &TinyReader, tokens: &[PromptToken]) -> Option<u32> {
    let scores = scored(reader, tokens)?;
    let best = scores.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    scores.iter().position(|score| *score >= best).and_then(|word| u32::try_from(word).ok())
}

#[must_use]
pub fn next_share(reader: &TinyReader, tokens: &[PromptToken]) -> f32 {
    scored(reader, tokens).map_or(0.0, |scores| shared_out(&scores).into_iter().fold(0.0, f32::max))
}

#[must_use]
pub fn recited(reader: &TinyReader, prompt: &[PromptToken], count: usize) -> Vec<u32> {
    let mut tokens = prompt.to_vec();
    let mut written = Vec::new();
    let mut place = prompt.iter().flat_map(|token| token.place).max().unwrap_or(0);
    for _ in 0..count {
        let Some(word) = next_word(reader, &tokens) else { break };
        place = place.saturating_add(1);
        written.push(word);
        tokens.push(PromptToken { sight: TokenSight::Word(word), place: [place; 3] });
    }
    written
}
