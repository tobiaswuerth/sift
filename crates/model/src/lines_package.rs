use std::path::{Path, PathBuf};

use sift_core::hash::ContentHash;
use sift_core::num::at;
use sift_core::time::Deadline;
use sift_store::files::Files;

use crate::drawn_line::{DRAWN_HEIGHT, DRAWN_WIDTH, drawn_line};
use crate::formula::{fault, listing, object, quoted, texts};
use crate::json;
use crate::lines_recipe::{LINES_KIND, LinesRecipe};
use crate::package::{
    Trust, bounded, named_as, named_by_recipe, of_file, of_kind, refuse_empty_files, require_same_name, stated,
};
use crate::unfit::Unfit;

pub const CLASSES_BESIDE_SIGNS: u32 = 2;
pub(crate) const MOST_LETTERS_FILE: u64 = 4 << 20;
const MOST_LINES_REFERENCE: u64 = 64 << 10;
const MOST_REFERENCE_LINES: usize = 64;
const LINES_REFERENCE_KEYS: [&str; 1] = ["lines"];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LinesReference {
    pub lines: Vec<String>,
}

pub struct ReferencePage {
    pub height: usize,
    pub width: usize,
    pub pixels: Vec<u8>,
}

impl LinesReference {
    pub fn read(bytes: &[u8]) -> Result<Self, Unfit> {
        let parsed = json::parsed(bytes, fault)?;
        let map = object(&parsed, "the reference", &LINES_REFERENCE_KEYS)?;
        let lines = texts(listing(map, "lines", MOST_REFERENCE_LINES)?);
        Ok(Self { lines: lines.ok_or_else(|| fault("has in `lines` what is no text"))? })
    }

    #[must_use]
    pub fn text(&self) -> String {
        format!("{{\"lines\":{}}}", letters_text(&self.lines))
    }

    #[must_use]
    pub fn page() -> ReferencePage {
        ReferencePage { height: DRAWN_HEIGHT, width: DRAWN_WIDTH, pixels: drawn_line() }
    }
}

#[derive(Clone)]
pub struct LinesPackage {
    folder: PathBuf,
    name: ContentHash,
    recipe: LinesRecipe,
    reference: LinesReference,
    letters: Vec<String>,
}

pub struct LinesPieces {
    pub detector: PathBuf,
    pub recogniser: PathBuf,
}

#[must_use]
pub fn letters_text(letters: &[String]) -> String {
    let listed: Vec<String> = letters.iter().map(|letter| quoted(letter)).collect();
    format!("[{}]", listed.join(","))
}

fn letters_of(bytes: &[u8]) -> Result<Vec<String>, Unfit> {
    let parsed = json::parsed(bytes, fault)?;
    let listed = parsed.as_array().and_then(|listed| texts(listed));
    listed.ok_or_else(|| fault("is no list of letters"))
}

impl LinesPackage {
    pub fn open(files: &dyn Files, folder: &Path, trust: Trust, deadline: Deadline) -> Result<Self, Unfit> {
        let name = named_as(files, folder)?;
        let recipe = LinesRecipe::read(&stated(files, folder, deadline)?)?;
        refuse_empty_files(files, folder, &recipe.listed())?;
        let named = &recipe.files;
        let held = bounded(files, folder, &named.reference, MOST_LINES_REFERENCE, deadline)?;
        let reference = LinesReference::read(&held).map_err(|unfit| of_file(&named.reference, unfit))?;
        let listed = bounded(files, folder, &named.letters, MOST_LETTERS_FILE, deadline)?;
        let letters = letters_of(&listed).map_err(|unfit| of_file(&named.letters, unfit))?;
        let needed = at(recipe.classes.saturating_sub(CLASSES_BESIDE_SIGNS));
        if letters.len() != needed {
            let what = format!("holds {} letters, where the recipe's `classes` need {needed}", letters.len());
            return Err(Unfit::part(&named.letters, what));
        }
        if trust == Trust::Contents {
            require_same_name(name, Self::identity(files, folder, deadline)?)?;
        }
        Ok(Self { folder: folder.to_owned(), name, recipe, reference, letters })
    }

    pub fn is_one(files: &dyn Files, folder: &Path, deadline: Deadline) -> Result<bool, Unfit> {
        of_kind(files, folder, LINES_KIND, deadline)
    }

    pub fn identity(files: &dyn Files, folder: &Path, deadline: Deadline) -> Result<ContentHash, Unfit> {
        let listed = |bytes: &[u8]| Ok(LinesRecipe::read(bytes)?.listed().map(str::to_owned).to_vec());
        named_by_recipe(files, folder, listed, deadline)
    }

    #[must_use]
    pub const fn name(&self) -> ContentHash {
        self.name
    }

    #[must_use]
    pub const fn recipe(&self) -> &LinesRecipe {
        &self.recipe
    }

    #[must_use]
    pub const fn reference(&self) -> &LinesReference {
        &self.reference
    }

    #[must_use]
    pub fn letters(&self) -> &[String] {
        &self.letters
    }

    #[must_use]
    pub fn pieces(&self) -> LinesPieces {
        let files = &self.recipe.files;
        LinesPieces { detector: self.folder.join(&files.detector), recogniser: self.folder.join(&files.recogniser) }
    }
}
