use std::path::Path;

use sift_core::hash::ContentHash;
use sift_core::num::thin;
use sift_core::time::Deadline;
use sift_model::grafted::{Graft, PublishedNetwork};
use sift_model::lines_package::{CLASSES_BESIDE_SIGNS, LinesPackage, LinesReference, letters_text};
use sift_model::lines_recipe::{LinesNames, LinesRecipe};
use sift_model::onnx::{Attribute, Dimension, Element, Node, Setting, ValueInfo};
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
use crate::session::decoding::{CHOSEN_OUTPUT, SURE_OUTPUT};
use crate::session::lining::{REACH_OUTPUT, SPOTS_OUTPUT};

const LETTERS_FILE: &str = "letters.json";
const DETECTOR_FILE: &str = "detector.onnx";
const RECOGNISER_FILE: &str = "recogniser.onnx";
const LETTERS_OUTPUT: &str = "lg";
const SHARES: &str = "shares";

pub(crate) struct LinesMaking<'a> {
    pub(crate) files: &'a dyn Files,
    pub(crate) deadline: Deadline,
    pub(crate) published: &'a PublishedLines,
}

fn told(operator: &str, inputs: [&str; 2], output: &str, attributes: Vec<Attribute>) -> Node {
    Node {
        name: format!("sift/{output}"),
        operator: operator.to_owned(),
        inputs: inputs.iter().filter(|input| !input.is_empty()).map(|input| (*input).to_owned()).collect(),
        outputs: vec![output.to_owned()],
        attributes,
        domain: String::new(),
    }
}

fn choosing() -> [Node; 3] {
    let last = || Attribute { name: "axis".to_owned(), setting: Setting::Int(-1) };
    let kept = Attribute { name: "keepdims".to_owned(), setting: Setting::Int(1) };
    [
        told("ArgMax", [LETTERS_OUTPUT, ""], CHOSEN_OUTPUT, vec![last(), kept]),
        told("Softmax", [LETTERS_OUTPUT, ""], SHARES, vec![last()]),
        told("GatherElements", [SHARES, CHOSEN_OUTPUT], SURE_OUTPUT, vec![last()]),
    ]
}

pub(crate) fn frame_signals() -> [ValueInfo; 2] {
    [(CHOSEN_OUTPUT, Element::Int64), (SURE_OUTPUT, Element::Float)].map(|(name, element)| ValueInfo {
        name: name.to_owned(),
        element,
        shape: vec![Dimension::Named("strips".to_owned()), Dimension::Named("frames".to_owned()), Dimension::Fixed(1)],
    })
}

impl LinesMaking<'_> {
    fn published(&self, from: &Path) -> Result<Vec<u8>, PackFault> {
        Ok(self.files.read(from, 0, self.files.length(from)?, self.deadline)?)
    }

    fn detector(&self) -> Result<Vec<u8>, PackFault> {
        let bytes = self.published(&self.published.detector())?;
        let graft = Graft { kept: &[SPOTS_OUTPUT, REACH_OUTPUT], nodes: &[], outputs: &[] };
        Ok(PublishedNetwork::read(DETECTOR_FILE, &bytes)?.grafted(&graft)?)
    }

    fn recogniser(&self, classes: u32) -> Result<Vec<u8>, PackFault> {
        let bytes = self.published(&self.published.recogniser())?;
        let network = PublishedNetwork::read(RECOGNISER_FILE, &bytes)?;
        let told = network.last_side(LETTERS_OUTPUT)?;
        if told != Some(u64::from(classes)) {
            let told = told.map_or_else(|| "no fixed number of".to_owned(), |told| told.to_string());
            let what = format!("tells {told} classes apart, where the model's letters make {classes}");
            return Err(Unfit::part(RECOGNISER_FILE, what).into());
        }
        Ok(network.grafted(&Graft { kept: &[], nodes: &choosing(), outputs: &frame_signals() })?)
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
        self.files.write(&folder.join(DETECTOR_FILE), &self.detector()?)?;
        self.files.write(&folder.join(RECOGNISER_FILE), &self.recogniser(classes)?)?;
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
