use std::path::{Path, PathBuf};

use sift_core::time::Deadline;
use sift_model::reading_package::ReadingReference;
use sift_model::reading_recipe::{ReaderNames, ReaderParts};
use sift_model::weights::Layout;
use sift_store::files::Files;

use crate::pack::PackFault;
use crate::pack::graph::Built;
use crate::pack::kinds::KIND_REFERENCE;
use crate::pack::package::{PACK_RECIPE, PACK_TOKENIZER};
use crate::pack::precision::Precision;
use crate::pack::reading::reseat::{folded, seated};
use crate::pack::reading::{DecoderPlan, blanked, stacked, written};
use crate::pack::weights::WeightWriter;

const SINGLE_FOLDER: &str = "graphs.cpu";
const HALF_FOLDER: &str = "graphs.gpu";

fn reader_parts(folder: &str) -> ReaderParts {
    let named = |name: &str| format!("{folder}/{name}");
    ReaderParts {
        decoder: named("decoder.onnx"),
        fold: named("fold.onnx"),
        seat: named("seat.onnx"),
        blank: named("blank.onnx"),
        stack: named("stack.onnx"),
        weights: named("weights.safetensors"),
        sight: named("sight/sight.onnx"),
        sight_weights: named("sight/weights.safetensors"),
    }
}

pub(crate) struct PartsSource<'a> {
    pub(crate) files: &'a dyn Files,
    pub(crate) deadline: Deadline,
    pub(crate) layout: Layout,
    weights: PathBuf,
}

pub(crate) struct PartsPlaced {
    pub(crate) names: ReaderNames,
    pub(crate) vocabulary: u32,
}

pub(crate) struct PartsPlan<'a> {
    pub(crate) decoder: DecoderPlan<'a>,
    pub(crate) seeing: &'a dyn Fn(Precision) -> Result<Built, PackFault>,
}

impl<'a> PartsSource<'a> {
    pub(crate) fn read(files: &'a dyn Files, weights: PathBuf, deadline: Deadline) -> Result<Self, PackFault> {
        let layout = Layout::read(files, &weights, deadline)?;
        Ok(Self { files, deadline, layout, weights })
    }

    fn write(&self, folder: &Path, name: &str, built: &Built) -> Result<(), PackFault> {
        Ok(self.files.write(&folder.join(name), &built.graph)?)
    }

    fn draw(
        &self,
        folder: &Path,
        names: &ReaderParts,
        plan: &PartsPlan<'_>,
        precision: Precision,
    ) -> Result<u32, PackFault> {
        let (shape, layout) = (plan.decoder.shape, &self.layout);
        let decoder = written(plan.decoder, layout, precision)?;
        self.write(folder, &names.decoder, &decoder)?;
        self.write(folder, &names.fold, &folded(shape, layout, precision)?)?;
        self.write(folder, &names.seat, &seated(shape, layout, precision)?)?;
        self.write(folder, &names.blank, &blanked(shape, layout, precision)?)?;
        self.write(folder, &names.stack, &stacked(shape, layout, precision)?)?;
        let writer = WeightWriter::new(self.files, self.deadline, &self.weights);
        writer.store(&decoder.layout, &decoder.weights, &folder.join(&names.weights))?;
        let seeing = (plan.seeing)(precision)?;
        self.write(folder, &names.sight, &seeing)?;
        writer.store(&seeing.layout, &seeing.weights, &folder.join(&names.sight_weights))?;
        Ok(decoder.vocabulary)
    }

    pub(crate) fn place(
        &self,
        folder: &Path,
        tokenizer: &[u8],
        plan: &PartsPlan<'_>,
    ) -> Result<PartsPlaced, PackFault> {
        let names = ReaderNames {
            tokenizer: PACK_TOKENIZER.to_owned(),
            reference: KIND_REFERENCE.to_owned(),
            gpu: reader_parts(HALF_FOLDER),
            cpu: reader_parts(SINGLE_FOLDER),
        };
        self.files.write(&folder.join(&names.tokenizer), tokenizer)?;
        let vocabulary = self.draw(folder, &names.cpu, plan, Precision::Single)?;
        self.draw(folder, &names.gpu, plan, Precision::Half)?;
        Ok(PartsPlaced { names, vocabulary })
    }

    pub(crate) fn state(&self, folder: &Path, recipe: &str, unread: &ReadingReference) -> Result<(), PackFault> {
        self.files.write(&folder.join(KIND_REFERENCE), unread.text().as_bytes())?;
        Ok(self.files.write(&folder.join(PACK_RECIPE), recipe.as_bytes())?)
    }
}
