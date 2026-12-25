use std::path::Path;

use sift_core::hash::ContentHash;
use sift_core::num::thin;
use sift_core::time::Deadline;
use sift_model::lines_package::{CLASSES_BESIDE_SIGNS, LinesPackage, LinesReference, letters_text};
use sift_model::lines_recipe::{LinesNames, LinesRecipe};
use sift_model::package::Trust;
use sift_model::published_lines::PublishedLines;
use sift_model::unfit::Unfit;
use sift_store::files::Files;

use crate::line_reader::LinesReader;
use crate::lines::strips::STRIP_HEIGHT;
use crate::pack::PackFault;
use crate::pack::kinds::{KIND_REFERENCE, PackageKind};
use crate::pack::package::PACK_RECIPE;
use crate::session::Runtime;

const LETTERS_FILE: &str = "letters.json";
const DETECTOR_FILE: &str = "detector.onnx";
const RECOGNISER_FILE: &str = "recogniser.onnx";

pub(crate) struct LinesMaking<'a> {
    pub(crate) files: &'a dyn Files,
    pub(crate) deadline: Deadline,
    pub(crate) published: &'a PublishedLines,
}

impl LinesMaking<'_> {
    fn copy(&self, from: &Path, to: &Path) -> Result<(), PackFault> {
        let length = self.files.length(from)?;
        Ok(self.files.write(to, &self.files.read(from, 0, length, self.deadline)?)?)
    }
}

impl PackageKind for LinesMaking<'_> {
    fn place(&self, folder: &Path) -> Result<(), PackFault> {
        let letters = self.published.letters();
        let names = LinesNames {
            letters: LETTERS_FILE.to_owned(),
            reference: KIND_REFERENCE.to_owned(),
            detector: DETECTOR_FILE.to_owned(),
            recogniser: RECOGNISER_FILE.to_owned(),
        };
        let classes = thin(letters.len()).saturating_add(CLASSES_BESIDE_SIGNS);
        let recipe = LinesRecipe { strip: thin(STRIP_HEIGHT), classes, files: names };
        self.copy(&self.published.detector(), &folder.join(DETECTOR_FILE))?;
        self.copy(&self.published.recogniser(), &folder.join(RECOGNISER_FILE))?;
        self.files.write(&folder.join(LETTERS_FILE), letters_text(letters).as_bytes())?;
        self.files.write(&folder.join(KIND_REFERENCE), LinesReference::default().text().as_bytes())?;
        Ok(self.files.write(&folder.join(PACK_RECIPE), recipe.text().as_bytes())?)
    }

    fn reread(&self, folder: &Path, runtime: &Runtime) -> Result<String, PackFault> {
        let package = LinesPackage::open(self.files, folder, Trust::Name, self.deadline)?;
        Ok(LinesReader::of(runtime, &package)?.reread()?.text())
    }

    fn prove(&self, named: &Path, runtime: &Runtime) -> Result<(), PackFault> {
        let package = LinesPackage::open(self.files, named, Trust::Contents, self.deadline)?;
        LinesReader::of(runtime, &package)?.checked(&package)?;
        Ok(())
    }

    fn identity(&self, folder: &Path) -> Result<ContentHash, Unfit> {
        LinesPackage::identity(self.files, folder, self.deadline)
    }

    fn listed(&self, folder: &Path) -> Result<Vec<String>, PackFault> {
        let package = LinesPackage::open(self.files, folder, Trust::Name, self.deadline)?;
        Ok(package.recipe().listed().into_iter().map(str::to_owned).collect())
    }
}
