use serde_json::{Map, Value};

use crate::formula::{bounded, fault, field, file, object, quoted, recipe_of, refuse_repeats};
use crate::json;
use crate::unfit::Unfit;

pub const READING_KIND: &str = "reading";
const READING_KEYS: [&str; 13] = [
    "kind",
    "vocabulary",
    "most_words",
    "layers",
    "hidden",
    "kv_heads",
    "head_dim",
    "patch",
    "merge",
    "side",
    "least_pixels",
    "most_pixels",
    "files",
];
const READER_FILE_KEYS: [&str; 4] = ["tokenizer", "reference", "gpu", "cpu"];
const PART_KEYS: [&str; 8] = ["decoder", "fold", "seat", "blank", "stack", "weights", "sight", "sight_weights"];
pub(crate) const MOST_READER_WORDS: u64 = 1 << 24;
pub(crate) const MOST_WRITTEN: u64 = 1 << 16;
pub(crate) const MOST_READER_DEPTH: u64 = 256;
pub(crate) const MOST_READER_WIDTH: u64 = 1 << 14;
pub(crate) const MOST_PATCH_SIDE: u64 = 64;
const MOST_GRID_SIDE: u64 = 1 << 10;
const MOST_PICTURE_AREA: u64 = 1 << 28;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReaderParts {
    pub decoder: String,
    pub fold: String,
    pub seat: String,
    pub blank: String,
    pub stack: String,
    pub weights: String,
    pub sight: String,
    pub sight_weights: String,
}

impl ReaderParts {
    #[must_use]
    pub fn all(&self) -> [&str; 8] {
        let graphs = [&self.decoder, &self.fold, &self.seat, &self.blank, &self.stack];
        let [decoder, fold, seat, blank, stack] = graphs.map(String::as_str);
        [decoder, fold, seat, blank, stack, &self.weights, &self.sight, &self.sight_weights]
    }

    fn text(&self) -> String {
        let named = PART_KEYS.iter().zip(self.all()).map(|(key, name)| format!("{}:{}", quoted(key), quoted(name)));
        format!("{{{}}}", named.collect::<Vec<String>>().join(","))
    }

    fn read(map: &Map<String, Value>, key: &str) -> Result<Self, Unfit> {
        let inner = object(field(map, key)?, &format!("`{key}`"), &PART_KEYS)?;
        Ok(Self {
            decoder: file(inner, "decoder")?,
            fold: file(inner, "fold")?,
            seat: file(inner, "seat")?,
            blank: file(inner, "blank")?,
            stack: file(inner, "stack")?,
            weights: file(inner, "weights")?,
            sight: file(inner, "sight")?,
            sight_weights: file(inner, "sight_weights")?,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReaderNames {
    pub tokenizer: String,
    pub reference: String,
    pub gpu: ReaderParts,
    pub cpu: ReaderParts,
}

impl ReaderNames {
    pub(crate) fn read(value: &Value) -> Result<Self, Unfit> {
        let names = object(value, "`files`", &READER_FILE_KEYS)?;
        Ok(Self {
            tokenizer: file(names, "tokenizer")?,
            reference: file(names, "reference")?,
            gpu: ReaderParts::read(names, "gpu")?,
            cpu: ReaderParts::read(names, "cpu")?,
        })
    }

    pub(crate) fn listed(&self) -> Vec<&str> {
        let own = [self.tokenizer.as_str(), self.reference.as_str()];
        own.into_iter().chain(self.gpu.all()).chain(self.cpu.all()).collect()
    }

    pub(crate) fn text(&self) -> String {
        format!(
            "{{\"tokenizer\":{},\"reference\":{},\"gpu\":{},\"cpu\":{}}}",
            quoted(&self.tokenizer),
            quoted(&self.reference),
            self.gpu.text(),
            self.cpu.text()
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadingRecipe {
    pub vocabulary: u32,
    pub most_words: u32,
    pub layers: u32,
    pub hidden: u32,
    pub kv_heads: u32,
    pub head_dim: u32,
    pub patch: u32,
    pub merge: u32,
    pub side: u32,
    pub least_pixels: u32,
    pub most_pixels: u32,
    pub files: ReaderNames,
}

impl ReadingRecipe {
    pub fn read(bytes: &[u8]) -> Result<Self, Unfit> {
        let parsed = json::parsed(bytes, fault)?;
        let map = recipe_of(&parsed, &READING_KEYS, READING_KIND, "a reading model's")?;
        let files = ReaderNames::read(field(map, "files")?)?;
        let recipe = Self {
            vocabulary: bounded(map, "vocabulary", MOST_READER_WORDS)?,
            most_words: bounded(map, "most_words", MOST_WRITTEN)?,
            layers: bounded(map, "layers", MOST_READER_DEPTH)?,
            hidden: bounded(map, "hidden", MOST_READER_WIDTH)?,
            kv_heads: bounded(map, "kv_heads", MOST_READER_DEPTH)?,
            head_dim: bounded(map, "head_dim", MOST_READER_WIDTH)?,
            patch: bounded(map, "patch", MOST_PATCH_SIDE)?,
            merge: bounded(map, "merge", MOST_PATCH_SIDE)?,
            side: bounded(map, "side", MOST_GRID_SIDE)?,
            least_pixels: bounded(map, "least_pixels", MOST_PICTURE_AREA)?,
            most_pixels: bounded(map, "most_pixels", MOST_PICTURE_AREA)?,
            files,
        };
        recipe.sound()?;
        Ok(recipe)
    }

    fn sound(&self) -> Result<(), Unfit> {
        if self.least_pixels > self.most_pixels {
            let (least, most) = (self.least_pixels, self.most_pixels);
            return Err(fault(format!("has `least_pixels` of {least}, more than its `most_pixels` of {most}")));
        }
        refuse_repeats(&self.listed())
    }

    #[must_use]
    pub fn listed(&self) -> Vec<&str> {
        self.files.listed()
    }

    #[must_use]
    pub fn text(&self) -> String {
        let numbers = [
            self.vocabulary,
            self.most_words,
            self.layers,
            self.hidden,
            self.kv_heads,
            self.head_dim,
            self.patch,
            self.merge,
            self.side,
            self.least_pixels,
            self.most_pixels,
        ];
        let keyed = READING_KEYS.iter().skip(1).zip(numbers).map(|(key, number)| format!("{}:{number}", quoted(key)));
        let stated = keyed.collect::<Vec<String>>().join(",");
        format!("{{\"kind\":{},{stated},\"files\":{}}}", quoted(READING_KIND), self.files.text())
    }
}
