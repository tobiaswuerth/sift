use std::path::{Path, PathBuf};

use sift_core::hash::ContentHash;
use sift_core::time::Deadline;
use sift_store::files::Files;

use crate::formula::{RECIPE_FILE, bounded as counted, fault, field, object};
use crate::json;
use crate::package::{Device, MOST_RECIPE, Trust, bounded, named, named_by_contents, of_file, unpacked};
use crate::reading::within;
use crate::reading_recipe::{READING_KIND, ReaderParts, ReadingRecipe};
use crate::tokens::{MOST_TOKENIZER, Tokens};
use crate::unfit::Unfit;

const MOST_READING_REFERENCE: u64 = 1 << 20;
const REFERENCE_KEYS: [&str; 4] = ["height", "width", "words", "sure"];
pub const SURE_SLACK: f64 = 0.03;
const MOST_REFERENCE_SIDE: u64 = 4096;
const MOST_REFERENCE_WORDS: usize = 4096;
const PIXEL_STEP: usize = 37;
const PIXEL_START: usize = 11;
const PIXEL_SPAN: usize = 251;
const PIXEL_COLOURS: usize = 3;

#[derive(Clone, Debug, PartialEq)]
pub struct ReadingReference {
    pub height: u32,
    pub width: u32,
    pub words: Vec<u32>,
    pub sure: Vec<f64>,
}

fn listed<'a>(
    map: &'a serde_json::Map<String, serde_json::Value>,
    key: &str,
) -> Result<&'a [serde_json::Value], Unfit> {
    let found = field(map, key)?.as_array().ok_or_else(|| fault(format!("has `{key}` that are not a list")))?;
    if found.len() > MOST_REFERENCE_WORDS {
        return Err(fault(format!("lists {} `{key}`, more than {MOST_REFERENCE_WORDS}", found.len())));
    }
    Ok(found)
}

impl ReadingReference {
    pub fn read(bytes: &[u8]) -> Result<Self, Unfit> {
        let parsed = json::parsed(bytes, fault)?;
        let map = object(&parsed, "the reference", &REFERENCE_KEYS)?;
        let word = |value: &serde_json::Value| {
            let fitting = value.as_u64().filter(|word| u32::try_from(*word).is_ok());
            fitting.map(|word| u32::try_from(word).unwrap_or(u32::MAX))
        };
        let words: Option<Vec<u32>> = listed(map, "words")?.iter().map(word).collect();
        let words = words.ok_or_else(|| fault("has a word that is not a whole number"))?;
        let share = |value: &serde_json::Value| value.as_f64().filter(|share| (0.0..=1.0).contains(share));
        let sure: Option<Vec<f64>> = listed(map, "sure")?.iter().map(share).collect();
        let sure = sure.ok_or_else(|| fault("has in `sure` what is no share between 0 and 1"))?;
        if sure.len() != words.len() {
            return Err(fault(format!("lists {} `sure` for {} `words`", sure.len(), words.len())));
        }
        let height = counted(map, "height", MOST_REFERENCE_SIDE)?;
        Ok(Self { height, width: counted(map, "width", MOST_REFERENCE_SIDE)?, words, sure })
    }

    #[must_use]
    pub fn text(&self) -> String {
        let words: Vec<String> = self.words.iter().map(ToString::to_string).collect();
        let sure: Vec<String> = self.sure.iter().map(|share| format!("{share:.4}")).collect();
        let sizes = format!("\"height\":{},\"width\":{}", self.height, self.width);
        format!("{{{sizes},\"words\":[{}],\"sure\":[{}]}}", words.join(","), sure.join(","))
    }

    #[must_use]
    pub fn unlike(&self, read: &Self) -> Option<usize> {
        if self.words.len() != read.words.len() || read.sure.len() != read.words.len() {
            return Some(self.words.len().min(read.words.len()));
        }
        let own = self.words.iter().zip(&self.sure);
        for (place, ((word, sure), (other, found))) in own.zip(read.words.iter().zip(&read.sure)).enumerate() {
            let near = (sure - found).abs() <= SURE_SLACK;
            if !near {
                return Some(place);
            }
            if word != other {
                return None;
            }
        }
        None
    }

    #[must_use]
    pub fn pixels(&self) -> Vec<u8> {
        let side = |side: u32| usize::try_from(side).unwrap_or(usize::MAX);
        let count = side(self.height).saturating_mul(side(self.width)).saturating_mul(PIXEL_COLOURS);
        let byte = |at: usize| at.saturating_mul(PIXEL_STEP).saturating_add(PIXEL_START).checked_rem(PIXEL_SPAN);
        (0..count).map(|at| byte(at).map_or(0, |byte| u8::try_from(byte).unwrap_or(0))).collect()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReaderPieces {
    pub decoder: PathBuf,
    pub join: PathBuf,
    pub blank: PathBuf,
    pub stack: PathBuf,
    pub sight: PathBuf,
}

#[derive(Clone)]
pub struct ReadingPackage {
    folder: PathBuf,
    name: ContentHash,
    recipe: ReadingRecipe,
    tokenizer: Vec<u8>,
    reference: ReadingReference,
}

fn stated(files: &dyn Files, folder: &Path, deadline: Deadline) -> Result<Vec<u8>, Unfit> {
    let larger = || Unfit::part(RECIPE_FILE, format!("is larger than {} KiB", MOST_RECIPE >> 10));
    within(files, &folder.join(RECIPE_FILE), MOST_RECIPE, deadline)?.ok_or_else(larger)
}

fn recipe(files: &dyn Files, folder: &Path, deadline: Deadline) -> Result<ReadingRecipe, Unfit> {
    ReadingRecipe::read(&stated(files, folder, deadline)?)
}

impl ReadingPackage {
    pub fn open(files: &dyn Files, folder: &Path, trust: Trust, deadline: Deadline) -> Result<Self, Unfit> {
        let name = named(folder).map_err(|unnamed| unpacked(files, folder).unwrap_or(unnamed))?;
        let recipe = recipe(files, folder, deadline)?;
        for file in recipe.listed() {
            if files.length(&folder.join(file))? == 0 {
                return Err(Unfit::part(file, "is empty"));
            }
        }
        let tokenizer = bounded(files, folder, &recipe.files.tokenizer, MOST_TOKENIZER, deadline)?;
        if let Some(unknown) = Tokens::load(&tokenizer, recipe.most_words)?.token_beyond(recipe.vocabulary) {
            return Err(Unfit::part(&recipe.files.tokenizer, unknown));
        }
        let held = bounded(files, folder, &recipe.files.reference, MOST_READING_REFERENCE, deadline)?;
        let reference = ReadingReference::read(&held).map_err(|unfit| of_file(&recipe.files.reference, unfit))?;
        if trust == Trust::Contents {
            let found = Self::identity(files, folder, deadline)?;
            if found != name {
                return Err(Unfit::Altered { named: name.to_string(), found: found.to_string() });
            }
        }
        Ok(Self { folder: folder.to_owned(), name, recipe, tokenizer, reference })
    }

    pub fn is_one(files: &dyn Files, folder: &Path, deadline: Deadline) -> Result<bool, Unfit> {
        let parsed = json::parsed(&stated(files, folder, deadline)?, fault)?;
        Ok(parsed.get("kind").and_then(serde_json::Value::as_str) == Some(READING_KIND))
    }

    pub fn identity(files: &dyn Files, folder: &Path, deadline: Deadline) -> Result<ContentHash, Unfit> {
        let recipe = recipe(files, folder, deadline)?;
        named_by_contents(files, folder, &recipe.listed(), deadline)
    }

    #[must_use]
    pub const fn name(&self) -> ContentHash {
        self.name
    }

    #[must_use]
    pub const fn recipe(&self) -> &ReadingRecipe {
        &self.recipe
    }

    #[must_use]
    pub const fn reference(&self) -> &ReadingReference {
        &self.reference
    }

    #[must_use]
    pub fn tokenizer(&self) -> &[u8] {
        &self.tokenizer
    }

    #[must_use]
    pub fn files(&self, device: Device) -> ReaderPieces {
        let parts: &ReaderParts = match device {
            Device::Gpu => &self.recipe.files.gpu,
            Device::Cpu => &self.recipe.files.cpu,
        };
        let held = |name: &str| self.folder.join(name);
        ReaderPieces {
            decoder: held(&parts.decoder),
            join: held(&parts.join),
            blank: held(&parts.blank),
            stack: held(&parts.stack),
            sight: held(&parts.sight),
        }
    }
}
