use std::collections::BTreeSet;

use serde_json::{Map, Value};

use crate::json;
use crate::unfit::{Unfit, piece};

pub const TOKEN_INPUT: &str = "input_ids";
pub const MASK_INPUT: &str = "attention_mask";
pub(crate) const MOST_TOKENS: u64 = 8192;
pub const RANKING_TOKENS: u32 = 512;
pub const EMBEDDING_ROWS: u32 = 64;
pub const EMBEDDING_TOKENS: u32 = 4096;
pub const RANKING_ROWS: u32 = 100;
pub(crate) const MOST_WIDTH: u64 = 1024;
const MOST_VOCABULARY: u64 = 1 << 24;
pub(crate) const RECIPE_FILE: &str = "package.json";
pub(crate) const MOST_PREFIX: usize = 1024;
const MOST_LETTERS: usize = 128;
const MOST_INPUTS: usize = 8;
const FORMULA_KEYS: &[&str] =
    &["kind", "width", "most_tokens", "vocabulary", "query", "passage", "inputs", "output", "files", "cosine"];
const FILE_KEYS: &[&str] = &["tokenizer", "reference", "gpu", "cpu"];
const PAIR_KEYS: &[&str] = &["graph", "weights"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    Embedding,
    Ranking,
}

impl Purpose {
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::Embedding => "embedding",
            Self::Ranking => "ranking",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pair {
    pub graph: String,
    pub weights: String,
}

impl Pair {
    fn text(&self) -> String {
        format!("{{\"graph\":{},\"weights\":{}}}", quoted(&self.graph), quoted(&self.weights))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Names {
    pub tokenizer: String,
    pub reference: String,
    pub gpu: Pair,
    pub cpu: Pair,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Formula {
    pub kind: Purpose,
    pub width: u32,
    pub most_tokens: u32,
    pub vocabulary: u32,
    pub query: String,
    pub passage: String,
    pub inputs: Vec<String>,
    pub output: String,
    pub files: Names,
    pub cosine: f64,
}

impl Formula {
    #[must_use]
    pub const fn most_rows(&self) -> u32 {
        match self.kind {
            Purpose::Embedding => EMBEDDING_ROWS,
            Purpose::Ranking => RANKING_ROWS,
        }
    }

    #[must_use]
    pub const fn longest_row(&self) -> u32 {
        match self.kind {
            Purpose::Embedding if self.most_tokens > EMBEDDING_TOKENS => EMBEDDING_TOKENS,
            Purpose::Embedding | Purpose::Ranking => self.most_tokens,
        }
    }

    pub fn read(bytes: &[u8]) -> Result<Self, Unfit> {
        let parsed = json::parsed(bytes, fault)?;
        let map = object(&parsed, "the recipe", FORMULA_KEYS)?;
        let kind = kind(map)?;
        let width = bounded(map, "width", MOST_WIDTH)?;
        if kind == Purpose::Ranking && width != 1 {
            return Err(fault("is of the kind ranking, which needs a width of 1"));
        }
        let formula = Self {
            kind,
            width,
            most_tokens: bounded(map, "most_tokens", MOST_TOKENS)?,
            vocabulary: bounded(map, "vocabulary", MOST_VOCABULARY)?,
            query: prefix(map, "query")?,
            passage: prefix(map, "passage")?,
            inputs: inputs(map)?,
            output: name(map, "output")?,
            files: names(field(map, "files")?)?,
            cosine: cosine(map)?,
        };
        formula.files.distinct()?;
        distinguish(&formula.inputs, &formula.output)?;
        Ok(formula)
    }

    #[must_use]
    pub fn text(&self) -> String {
        let inputs: Vec<String> = self.inputs.iter().map(|input| quoted(input)).collect();
        format!(
            "{{\"kind\":{},\"width\":{},\"most_tokens\":{},\"vocabulary\":{},\"query\":{},\"passage\":{},\
             \"inputs\":[{}],\"output\":{},\"files\":{},\"cosine\":{}}}",
            quoted(self.kind.word()),
            self.width,
            self.most_tokens,
            self.vocabulary,
            quoted(&self.query),
            quoted(&self.passage),
            inputs.join(","),
            quoted(&self.output),
            self.files.text(),
            self.cosine
        )
    }
}

pub(crate) fn quoted(text: &str) -> String {
    Value::from(text).to_string()
}

impl Names {
    fn all(&self) -> [&str; 6] {
        [&self.tokenizer, &self.reference, &self.gpu.graph, &self.gpu.weights, &self.cpu.graph, &self.cpu.weights]
    }

    fn text(&self) -> String {
        format!(
            "{{\"tokenizer\":{},\"reference\":{},\"gpu\":{},\"cpu\":{}}}",
            quoted(&self.tokenizer),
            quoted(&self.reference),
            self.gpu.text(),
            self.cpu.text()
        )
    }

    fn distinct(&self) -> Result<(), Unfit> {
        refuse_repeats(&self.all())
    }
}

pub(crate) fn refuse_repeats(names: &[&str]) -> Result<(), Unfit> {
    let mut seen = BTreeSet::new();
    let twice = names.iter().find(|name| !seen.insert(**name));
    twice.map_or(Ok(()), |name| Err(fault(format!("names the file `{name}` twice"))))
}

fn require_recipe_kind(map: &Map<String, Value>, kind: &str, whose: &str) -> Result<(), Unfit> {
    let found = text(map, "kind")?;
    if found == kind {
        return Ok(());
    }
    Err(fault(format!("has the kind `{}`, where {whose} is `{kind}`", piece(&found))))
}

pub(crate) fn recipe_of<'a>(
    parsed: &'a Value,
    keys: &[&str],
    kind: &str,
    whose: &str,
) -> Result<&'a Map<String, Value>, Unfit> {
    let map = object(parsed, "the recipe", keys)?;
    require_recipe_kind(map, kind, whose)?;
    Ok(map)
}

pub(crate) fn listing<'a>(map: &'a Map<String, Value>, key: &str, most: usize) -> Result<&'a [Value], Unfit> {
    let found = field(map, key)?.as_array().ok_or_else(|| fault(format!("has `{key}` that are not a list")))?;
    if found.len() > most {
        return Err(fault(format!("lists {} `{key}`, more than {most}", found.len())));
    }
    Ok(found)
}

pub(crate) fn texts(listed: &[Value]) -> Option<Vec<String>> {
    listed.iter().map(|text| text.as_str().map(str::to_owned)).collect()
}

pub(crate) fn fault(what: impl Into<String>) -> Unfit {
    Unfit::part(RECIPE_FILE, what)
}

pub(crate) fn object<'a>(value: &'a Value, place: &str, keys: &[&str]) -> Result<&'a Map<String, Value>, Unfit> {
    json::object(value, place, keys, fault)
}

pub(crate) fn field<'a>(map: &'a Map<String, Value>, key: &str) -> Result<&'a Value, Unfit> {
    json::field(map, key, fault)
}

pub(crate) fn text(map: &Map<String, Value>, key: &str) -> Result<String, Unfit> {
    let found = field(map, key)?;
    found.as_str().map(str::to_owned).ok_or_else(|| fault(format!("has a `{key}` that is not text")))
}

pub(crate) fn bounded(map: &Map<String, Value>, key: &str, most: u64) -> Result<u32, Unfit> {
    json::bounded(map, key, most, fault)
}

fn kind(map: &Map<String, Value>) -> Result<Purpose, Unfit> {
    let named = text(map, "kind")?;
    let kinds = [Purpose::Embedding, Purpose::Ranking];
    let known = kinds.into_iter().find(|kind| kind.word() == named);
    known.ok_or_else(|| fault(format!("has the kind `{}`, which must be `embedding` or `ranking`", piece(&named))))
}

fn prefix(map: &Map<String, Value>, key: &str) -> Result<String, Unfit> {
    let found = text(map, key)?;
    if found.len() > MOST_PREFIX {
        return Err(fault(format!("has a `{key}` of more than {MOST_PREFIX} bytes")));
    }
    Ok(found)
}

fn plain(name: &str) -> bool {
    (1..=MOST_LETTERS).contains(&name.len()) && name.chars().all(|letter| letter.is_ascii_graphic())
}

fn name(map: &Map<String, Value>, key: &str) -> Result<String, Unfit> {
    let found = text(map, key)?;
    if plain(&found) {
        return Ok(found);
    }
    Err(fault(format!("has an `{key}` name that is not 1 to {MOST_LETTERS} printable characters without spaces")))
}

fn distinguish(inputs: &[String], output: &str) -> Result<(), Unfit> {
    if inputs.iter().any(|input| input == output) {
        return Err(fault(format!("names its `output` `{output}` like one of its `inputs`")));
    }
    Ok(())
}

fn inputs(map: &Map<String, Value>) -> Result<Vec<String>, Unfit> {
    let listed = field(map, "inputs")?.as_array().ok_or_else(|| fault("has `inputs` that are not a list"))?;
    if !(1..=MOST_INPUTS).contains(&listed.len()) {
        return Err(fault(format!("lists {} `inputs`, but between 1 and {MOST_INPUTS} are needed", listed.len())));
    }
    let mut seen = BTreeSet::new();
    let mut names = Vec::new();
    for item in listed {
        let found = item.as_str().filter(|found| plain(found));
        let Some(found) = found else {
            return Err(fault(format!("has an `inputs` name that is not 1 to {MOST_LETTERS} printable characters")));
        };
        if !seen.insert(found) {
            return Err(fault(format!("lists the `inputs` name `{found}` twice")));
        }
        names.push(found.to_owned());
    }
    if names != [TOKEN_INPUT, MASK_INPUT] {
        return Err(fault(format!("names other `inputs` than `{TOKEN_INPUT}` and `{MASK_INPUT}`, in this order")));
    }
    Ok(names)
}

fn cosine(map: &Map<String, Value>) -> Result<f64, Unfit> {
    let value = field(map, "cosine")?.as_f64().ok_or_else(|| fault("has a `cosine` that is not a number"))?;
    if value > 0.0 && value <= 1.0 {
        return Ok(value);
    }
    Err(fault("has a `cosine` that is not above 0 and at most 1"))
}

pub(crate) fn relative(name: &str) -> bool {
    let letters = name.chars().all(|letter| letter.is_ascii_graphic() && letter != '\\' && letter != ':');
    let steps = name.split('/').all(|step| !step.is_empty() && step != "." && step != "..");
    (1..=MOST_LETTERS).contains(&name.len()) && letters && steps
}

pub(crate) fn file(map: &Map<String, Value>, key: &str) -> Result<String, Unfit> {
    let found = text(map, key)?;
    if relative(&found) { Ok(found) } else { Err(Unfit::Outside(piece(&found))) }
}

fn pair(map: &Map<String, Value>, key: &str) -> Result<Pair, Unfit> {
    let inner = object(field(map, key)?, &format!("`{key}`"), PAIR_KEYS)?;
    Ok(Pair { graph: file(inner, "graph")?, weights: file(inner, "weights")? })
}

fn names(value: &Value) -> Result<Names, Unfit> {
    let map = object(value, "`files`", FILE_KEYS)?;
    Ok(Names {
        tokenizer: file(map, "tokenizer")?,
        reference: file(map, "reference")?,
        gpu: pair(map, "gpu")?,
        cpu: pair(map, "cpu")?,
    })
}

pub(crate) struct NumbersAsked<'a> {
    pub(crate) key: &'a str,
    pub(crate) most: usize,
    pub(crate) fits: fn(f64) -> bool,
}

pub(crate) fn fitting_numbers(map: &Map<String, Value>, asked: &NumbersAsked<'_>) -> Result<Option<Vec<f64>>, Unfit> {
    let fitting = |value: &Value| value.as_f64().filter(|number| (asked.fits)(*number));
    Ok(listing(map, asked.key, asked.most)?.iter().map(fitting).collect())
}

fn share(number: f64) -> bool {
    (0.0..=1.0).contains(&number)
}

pub(crate) struct ScoredAsked<'a> {
    pub(crate) key: &'a str,
    pub(crate) one: &'a str,
    pub(crate) most: usize,
}

pub(crate) struct ScoredLists {
    pub(crate) whole: Vec<u32>,
    pub(crate) sure: Vec<f64>,
}

pub(crate) fn scored(map: &Map<String, Value>, asked: &ScoredAsked<'_>) -> Result<ScoredLists, Unfit> {
    let fitting = |value: &Value| {
        let small = value.as_u64().filter(|number| u32::try_from(*number).is_ok());
        small.map(|number| u32::try_from(number).unwrap_or(u32::MAX))
    };
    let whole: Option<Vec<u32>> = listing(map, asked.key, asked.most)?.iter().map(fitting).collect();
    let whole = whole.ok_or_else(|| fault(format!("has a {} that is not a whole number", asked.one)))?;
    let sure = fitting_numbers(map, &NumbersAsked { key: "sure", most: asked.most, fits: share })?;
    let sure = sure.ok_or_else(|| fault("has in `sure` what is no share between 0 and 1"))?;
    Ok(ScoredLists { whole, sure })
}
