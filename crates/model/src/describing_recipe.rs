use crate::formula::{bounded, fault, field, quoted, recipe_of, refuse_repeats};
use crate::json;
use crate::reading_recipe::{
    MOST_PATCH_SIDE, MOST_READER_DEPTH, MOST_READER_WIDTH, MOST_READER_WORDS, MOST_WRITTEN, ReaderNames,
};
use crate::unfit::Unfit;

pub const DESCRIBING_KIND: &str = "describing";
const SIZES_FROM: usize = 2;
const DESCRIBING_KEYS: [&str; 11] = [
    "kind",
    "files",
    "vocabulary",
    "most_words",
    "layers",
    "hidden",
    "kv_heads",
    "head_dim",
    "patch",
    "merge",
    "longest",
];
const MOST_EDGE: u64 = 4096;
const MOST_SIZES: [u64; 9] = [
    MOST_READER_WORDS,
    MOST_WRITTEN,
    MOST_READER_DEPTH,
    MOST_READER_WIDTH,
    MOST_READER_DEPTH,
    MOST_READER_WIDTH,
    MOST_PATCH_SIDE,
    MOST_PATCH_SIDE,
    MOST_EDGE,
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DescribingRecipe {
    pub files: ReaderNames,
    pub vocabulary: u32,
    pub most_words: u32,
    pub layers: u32,
    pub hidden: u32,
    pub kv_heads: u32,
    pub head_dim: u32,
    pub patch: u32,
    pub merge: u32,
    pub longest: u32,
}

impl DescribingRecipe {
    pub fn read(bytes: &[u8]) -> Result<Self, Unfit> {
        let parsed = json::parsed(bytes, fault)?;
        let map = recipe_of(&parsed, &DESCRIBING_KEYS, DESCRIBING_KIND, "a describing model's")?;
        let mut sizes = [0; MOST_SIZES.len()];
        for (size, (key, most)) in sizes.iter_mut().zip(DESCRIBING_KEYS.iter().skip(SIZES_FROM).zip(MOST_SIZES)) {
            *size = bounded(map, key, most)?;
        }
        let [vocabulary, most_words, layers, hidden, kv_heads, head_dim, patch, merge, longest] = sizes;
        let files = ReaderNames::read(field(map, "files")?)?;
        let recipe = Self { files, vocabulary, most_words, layers, hidden, kv_heads, head_dim, patch, merge, longest };
        refuse_repeats(&recipe.listed())?;
        Ok(recipe)
    }

    const fn sizes(&self) -> [u32; MOST_SIZES.len()] {
        [
            self.vocabulary,
            self.most_words,
            self.layers,
            self.hidden,
            self.kv_heads,
            self.head_dim,
            self.patch,
            self.merge,
            self.longest,
        ]
    }

    #[must_use]
    pub fn listed(&self) -> Vec<&str> {
        self.files.listed()
    }

    #[must_use]
    pub fn text(&self) -> String {
        let keyed = DESCRIBING_KEYS
            .iter()
            .skip(SIZES_FROM)
            .zip(self.sizes())
            .map(|(key, size)| format!("{}:{size}", quoted(key)));
        let sizes: Vec<String> = keyed.collect();
        format!("{{\"kind\":{},{},\"files\":{}}}", quoted(DESCRIBING_KIND), sizes.join(","), self.files.text())
    }
}
