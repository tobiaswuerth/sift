use std::path::{Path, PathBuf};

use sift_core::hash::ContentHash;
use sift_core::time::Deadline;
use sift_store::files::Files;

use crate::describing_recipe::{DESCRIBING_KIND, DescribingRecipe};
use crate::drawn_line::{ReferencePage, WordsPlace};
use crate::package::{Device, Trust, named_as, named_by_recipe, of_kind, require_same_name, stated};
use crate::reading_package::{ReaderPieces, ReaderSpeech, ReadingReference, WordsKnown};
use crate::unfit::Unfit;

const WORDS_IN_A_PICTURE: WordsPlace = WordsPlace {
    height: 308,
    width: 336,
    top: 33,
    left: 53,
    dot: 3,
    lines: &["HARBOUR HOUR", "ROAR AURA BAR", "ABHOR HURRAH", "BOAR RUB OUR", "ARBOUR HUB", "HOAR BARB OAR"],
};

#[derive(Clone)]
pub struct DescribingPackage {
    folder: PathBuf,
    name: ContentHash,
    recipe: DescribingRecipe,
    speech: ReaderSpeech,
}

impl DescribingPackage {
    pub fn open(files: &dyn Files, folder: &Path, trust: Trust, deadline: Deadline) -> Result<Self, Unfit> {
        let name = named_as(files, folder)?;
        let recipe = DescribingRecipe::read(&stated(files, folder, deadline)?)?;
        let known = WordsKnown { most: recipe.most_words, vocabulary: recipe.vocabulary };
        let speech = ReaderSpeech::open(files, folder, &recipe.files, &known, deadline)?;
        if trust == Trust::Contents {
            require_same_name(name, Self::identity(files, folder, deadline)?)?;
        }
        Ok(Self { folder: folder.to_owned(), name, recipe, speech })
    }

    pub fn is_one(files: &dyn Files, folder: &Path, deadline: Deadline) -> Result<bool, Unfit> {
        of_kind(files, folder, DESCRIBING_KIND, deadline)
    }

    pub fn identity(files: &dyn Files, folder: &Path, deadline: Deadline) -> Result<ContentHash, Unfit> {
        let listed =
            |bytes: &[u8]| Ok(DescribingRecipe::read(bytes)?.listed().into_iter().map(str::to_owned).collect());
        named_by_recipe(files, folder, listed, deadline)
    }

    #[must_use]
    pub const fn name(&self) -> ContentHash {
        self.name
    }

    #[must_use]
    pub fn picture() -> ReferencePage {
        WORDS_IN_A_PICTURE.drawn()
    }

    #[must_use]
    pub fn tokenizer(&self) -> &[u8] {
        &self.speech.tokenizer
    }

    #[must_use]
    pub const fn recipe(&self) -> &DescribingRecipe {
        &self.recipe
    }

    #[must_use]
    pub const fn reference(&self) -> &ReadingReference {
        &self.speech.reference
    }

    #[must_use]
    pub fn files(&self, device: Device) -> ReaderPieces {
        let names = &self.recipe.files;
        ReaderPieces::of(&self.folder, if device == Device::Gpu { &names.gpu } else { &names.cpu })
    }
}
