use std::path::{Path, PathBuf};

use sift_core::time::Deadline;
use sift_store::files::Files;

use crate::formula::{relative, texts};
use crate::lines_package::MOST_LETTERS_FILE;
use crate::package::bounded;
use crate::published::{is_family, json, word_at};
use crate::source::{MOST_SETTINGS, ModelFolder};
use crate::unfit::{Unfit, piece};

const LINES_FAMILY: &str = "pleias-ocr";
const GRAPHS_FOLDER: &str = "onnx";
const MANIFEST_FILE: &str = "onnx/manifest.json";
const DETECTOR_KEY: &str = "/models/det";
const RECOGNISER_KEY: &str = "/models/rec_base";
const VOCABULARIES_KEY: &str = "/configs/vocabs";
const BASE_LETTERS: &str = "base";

pub struct PublishedLines {
    folder: PathBuf,
    detector: String,
    recogniser: String,
    letters: Vec<String>,
}

const fn manifested(what: String) -> Unfit {
    Unfit::Setting { name: MANIFEST_FILE, what }
}

impl PublishedLines {
    pub fn open(files: &dyn Files, folder: &Path, deadline: Deadline) -> Result<Self, Unfit> {
        let source = ModelFolder { files, folder, deadline };
        let manifest = json(&source.read(MANIFEST_FILE, MOST_SETTINGS)?);
        let manifest = manifest.map_err(|error| manifested(format!("is not JSON ({error})")))?;
        let stated = |key: &str| {
            let found = word_at(&manifest, key).ok_or_else(|| manifested(format!("names no file under `{key}`")))?;
            if relative(found) { Ok(found.to_owned()) } else { Err(Unfit::Outside(piece(found))) }
        };
        let vocabularies = stated(VOCABULARIES_KEY)?;
        let graphs = folder.join(GRAPHS_FOLDER);
        let held = json(&bounded(files, &graphs, &vocabularies, MOST_LETTERS_FILE, deadline)?);
        let held = held.map_err(|error| Unfit::part(&vocabularies, format!("is not JSON ({error})")))?;
        let listed = held.get(BASE_LETTERS).and_then(|listed| listed.as_array());
        let letters = listed.and_then(|listed| texts(listed)).filter(|letters| !letters.is_empty());
        let lacking = || Unfit::part(&vocabularies, format!("holds no list of letters under `{BASE_LETTERS}`"));
        Ok(Self {
            detector: stated(DETECTOR_KEY)?,
            recogniser: stated(RECOGNISER_KEY)?,
            letters: letters.ok_or_else(lacking)?,
            folder: graphs,
        })
    }

    pub fn is_one(files: &dyn Files, folder: &Path, deadline: Deadline) -> Result<bool, Unfit> {
        is_family(&ModelFolder { files, folder, deadline }, LINES_FAMILY)
    }

    #[must_use]
    pub fn letters(&self) -> &[String] {
        &self.letters
    }

    #[must_use]
    pub fn detector(&self) -> PathBuf {
        self.folder.join(&self.detector)
    }

    #[must_use]
    pub fn recogniser(&self) -> PathBuf {
        self.folder.join(&self.recogniser)
    }
}
