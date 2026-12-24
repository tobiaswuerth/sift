use sift_core::num::{far, thin};

use crate::formula::MOST_PREFIX;
use crate::unfit::{Unfit, piece};

pub(crate) const POOLING_FILE: &str = "1_Pooling/config.json";
pub(crate) const PROMPTS_FILE: &str = "config_sentence_transformers.json";
pub(crate) const MODULES_FILE: &str = "modules.json";
pub(crate) const TOKENS_FILE: &str = "tokenizer_config.json";
pub(crate) const SIMILARITY: &str = "similarity_fn_name";
pub(crate) const CUT_SIDE: &str = "truncation_side";
pub(crate) const EMBEDDED_WIDTH: &str = "embedding_dimension";
pub(crate) const OLDER_WIDTH: &str = "word_embedding_dimension";
pub(crate) const PROMPT_POOLED: &str = "include_prompt";
pub(crate) const QUERY_PROMPT: &str = "query";
pub(crate) const PASSAGE_PROMPT: &str = "document";
pub(crate) const OTHER_PASSAGE: &str = "passage";
pub(crate) const DEFAULT_PROMPT: &str = "default_prompt_name";
const SIDES: [&[&str]; 2] = [&[QUERY_PROMPT], &[PASSAGE_PROMPT, OTHER_PASSAGE]];
const MEAN: [&str; 2] = ["pooling_mode_mean_tokens", "mean"];
const NORMALIZING: &str = "Normalize";
const KNOWN_STEPS: [&str; 3] = ["Transformer", "Pooling", NORMALIZING];
const COSINE: &str = "cosine";
const DOT: &str = "dot";
const RIGHT: &str = "right";

#[derive(Default)]
pub(crate) struct Prompts {
    pub(crate) query: String,
    pub(crate) passage: String,
}

pub(crate) fn setting(name: &'static str, what: impl Into<String>) -> Unfit {
    Unfit::Setting { name, what: what.into() }
}

pub(crate) fn pooled_by_mean(ways: &[&str]) -> Result<(), Unfit> {
    if ways.is_empty() {
        return Err(Unfit::Unpooled);
    }
    let other: Vec<&str> = ways.iter().copied().filter(|way| !MEAN.contains(way)).collect();
    if other.is_empty() { Ok(()) } else { Err(Unfit::Pooled(piece(&other.join(" and ")))) }
}

pub(crate) fn no_width(key: &str, found: &str) -> Unfit {
    let needed = "where a whole number without quotes or a point is needed";
    setting(POOLING_FILE, format!("has a `{key}` of {}, {needed}", piece(found)))
}

pub(crate) fn agreed_width(newer: Option<u64>, older: Option<u64>) -> Result<Option<u32>, Unfit> {
    if let Some((named, before)) = newer.zip(older).filter(|(named, before)| named != before) {
        let both = format!("an `{EMBEDDED_WIDTH}` of {named} and a `{OLDER_WIDTH}` of {before}");
        return Err(setting(POOLING_FILE, format!("states {both}, which must be the same")));
    }
    Ok(newer.or(older).map(|width| thin(far(width))))
}

pub(crate) fn held_prompt(key: &str, text: Option<&str>) -> Result<String, Unfit> {
    let Some(text) = text else {
        return Err(setting(PROMPTS_FILE, format!("has a prompt `{key}` that is not text")));
    };
    if text.len() > MOST_PREFIX {
        let what = format!("has a prompt `{key}` of {} bytes, more than the {MOST_PREFIX} a package holds", text.len());
        return Err(setting(PROMPTS_FILE, what));
    }
    Ok(text.to_owned())
}

pub(crate) fn agreed_passage(document: Option<String>, passage: Option<String>) -> Result<String, Unfit> {
    let [document, passage] = [document, passage].map(|prompt| prompt.filter(|text| !text.is_empty()));
    if document.is_some() && passage.is_some() && document != passage {
        let both = format!("a prompt `{PASSAGE_PROMPT}` and another prompt `{OTHER_PASSAGE}`");
        return Err(setting(PROMPTS_FILE, format!("has {both} for the same texts")));
    }
    Ok(document.or(passage).unwrap_or_default())
}

pub(crate) struct Prompting<'a> {
    pub(crate) stated: Vec<&'a str>,
    pub(crate) worded: Vec<&'a str>,
    pub(crate) chosen: Option<&'a str>,
}

pub(crate) fn require_sides(named: &Prompting<'_>) -> Result<(), Unfit> {
    let Prompting { stated, worded, chosen } = named;
    let silent = |side: &&&[&str]| !side.iter().any(|name| worded.contains(name));
    let Some(side) = SIDES.iter().find(silent) else { return Ok(()) };
    let without = format!("gives no words to a prompt `{}`", side.join("` or `"));
    if let Some(name) = chosen.filter(|name| worded.contains(name) || !stated.contains(name)) {
        let what = format!("sets `{DEFAULT_PROMPT}` to `{}` and {without}", piece(name));
        return Err(setting(PROMPTS_FILE, format!("{what}, so that sift would put none where the model does")));
    }
    let foreign = |name: &&&str| !SIDES.concat().contains(name);
    let Some(name) = worded.iter().find(foreign) else { return Ok(()) };
    let what = format!("{without}, and its prompt `{}` would stand before no text", piece(name));
    Err(setting(PROMPTS_FILE, what))
}

pub(crate) fn require_no_prompts(prompts: &Prompts, left_out: Unfit) -> Result<(), Unfit> {
    if prompts.query.is_empty() && prompts.passage.is_empty() { Ok(()) } else { Err(left_out) }
}

pub(crate) fn prompts_of_a_ranker() -> Unfit {
    setting(PROMPTS_FILE, "names prompts, which sift does not put before the texts a ranking model compares")
}

pub(crate) fn prompts_not_averaged() -> Unfit {
    setting(POOLING_FILE, format!("sets `{PROMPT_POOLED}` to false, where sift averages the tokens of a prompt too"))
}

pub(crate) fn require_step(step: &str) -> Result<(), Unfit> {
    let known = KNOWN_STEPS.contains(&step.rsplit('.').next().unwrap_or_default());
    if known { Ok(()) } else { Err(Unfit::Module(piece(step))) }
}

pub(crate) fn require_cosine(similarity: Option<&str>, steps: &[&str]) -> Result<(), Unfit> {
    let Some(named) = similarity.filter(|named| *named != COSINE) else { return Ok(()) };
    let normalizes = |step: &&str| step.rsplit('.').next() == Some(NORMALIZING);
    if named == DOT && steps.iter().any(normalizes) {
        return Ok(());
    }
    let what = format!("sets `{SIMILARITY}` to `{}`, where sift compares vectors by their angle alone", piece(named));
    Err(setting(PROMPTS_FILE, what))
}

pub(crate) fn require_right_side(side: Option<&str>) -> Result<(), Unfit> {
    let Some(named) = side.filter(|named| *named != RIGHT) else { return Ok(()) };
    let what =
        format!("sets `{CUT_SIDE}` to `{}`, where sift keeps the beginning of a text that is too long", piece(named));
    Err(setting(TOKENS_FILE, what))
}
