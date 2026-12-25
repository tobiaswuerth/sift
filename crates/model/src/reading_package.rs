use std::path::{Path, PathBuf};

use sift_core::hash::ContentHash;
use sift_core::time::Deadline;
use sift_store::files::Files;

use crate::formula::{ScoredAsked, ScoredLists, bounded as counted, fault, object, scored};
use crate::json;
use crate::package::{
    Device, Trust, bounded, named_as, named_by_contents, of_file, of_kind, refuse_empty_files, require_same_name,
    stated,
};
use crate::reading_recipe::{READING_KIND, ReaderNames, ReaderParts, ReadingRecipe};
use crate::tokens::{MOST_TOKENIZER, Tokens};
use crate::unfit::Unfit;

const MOST_READING_REFERENCE: u64 = 1 << 20;
const REFERENCE_KEYS: [&str; 4] = ["height", "width", "words", "sure"];
pub const SURE_SLACK: f64 = 0.03;
pub const TIE_SHARE: f64 = 0.53;
const MOST_REFERENCE_SIDE: u64 = 4096;
const MOST_REFERENCE_WORDS: usize = 4096;
const PIXEL_STEP: usize = 37;
const PIXEL_START: usize = 11;
const PIXEL_SPAN: usize = 251;
const PIXEL_COLOURS: usize = 3;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ReadingReference {
    pub height: u32,
    pub width: u32,
    pub words: Vec<u32>,
    pub sure: Vec<f64>,
}

impl ReadingReference {
    pub fn read(bytes: &[u8]) -> Result<Self, Unfit> {
        let parsed = json::parsed(bytes, fault)?;
        let map = object(&parsed, "the reference", &REFERENCE_KEYS)?;
        let asked = ScoredAsked { key: "words", one: "word", most: MOST_REFERENCE_WORDS };
        let ScoredLists { whole: words, sure } = scored(map, &asked)?;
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
    pub fn until(&self, ends: &[i64]) -> Self {
        let ended = |word: &u32| ends.contains(&i64::from(*word));
        let kept = self.words.iter().position(ended).unwrap_or(self.words.len());
        let sure = self.sure.iter().take(kept).copied().collect();
        Self { height: self.height, width: self.width, words: self.words.iter().take(kept).copied().collect(), sure }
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
                return (sure.max(*found) >= TIE_SHARE).then_some(place);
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
    pub fold: PathBuf,
    pub seat: PathBuf,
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

#[derive(Clone)]
pub(crate) struct ReaderSpeech {
    pub(crate) tokenizer: Vec<u8>,
    pub(crate) reference: ReadingReference,
}

pub(crate) struct WordsKnown {
    pub(crate) most: u32,
    pub(crate) vocabulary: u32,
}

impl ReaderSpeech {
    pub(crate) fn open(
        files: &dyn Files,
        folder: &Path,
        names: &ReaderNames,
        known: &WordsKnown,
        deadline: Deadline,
    ) -> Result<Self, Unfit> {
        refuse_empty_files(files, folder, &names.listed())?;
        let tokenizer = bounded(files, folder, &names.tokenizer, MOST_TOKENIZER, deadline)?;
        if let Some(unknown) = Tokens::load(&tokenizer, known.most)?.token_beyond(known.vocabulary) {
            return Err(Unfit::part(&names.tokenizer, unknown));
        }
        let held = bounded(files, folder, &names.reference, MOST_READING_REFERENCE, deadline)?;
        let reference = ReadingReference::read(&held).map_err(|unfit| of_file(&names.reference, unfit))?;
        Ok(Self { tokenizer, reference })
    }
}

impl ReaderPieces {
    pub(crate) fn of(folder: &Path, parts: &ReaderParts) -> Self {
        let held = |name: &str| folder.join(name);
        Self {
            decoder: held(&parts.decoder),
            fold: held(&parts.fold),
            seat: held(&parts.seat),
            blank: held(&parts.blank),
            stack: held(&parts.stack),
            sight: held(&parts.sight),
        }
    }
}

fn recipe(files: &dyn Files, folder: &Path, deadline: Deadline) -> Result<ReadingRecipe, Unfit> {
    ReadingRecipe::read(&stated(files, folder, deadline)?)
}

impl ReadingPackage {
    pub fn open(files: &dyn Files, folder: &Path, trust: Trust, deadline: Deadline) -> Result<Self, Unfit> {
        let name = named_as(files, folder)?;
        let recipe = recipe(files, folder, deadline)?;
        let known = WordsKnown { most: recipe.most_words, vocabulary: recipe.vocabulary };
        let ReaderSpeech { tokenizer, reference } = ReaderSpeech::open(files, folder, &recipe.files, &known, deadline)?;
        if trust == Trust::Contents {
            require_same_name(name, Self::identity(files, folder, deadline)?)?;
        }
        Ok(Self { folder: folder.to_owned(), name, recipe, tokenizer, reference })
    }

    pub fn is_one(files: &dyn Files, folder: &Path, deadline: Deadline) -> Result<bool, Unfit> {
        of_kind(files, folder, READING_KIND, deadline)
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
        ReaderPieces::of(&self.folder, parts)
    }
}
