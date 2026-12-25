use std::path::Path;

use sift_core::hash::ContentHash;
use sift_core::time::Deadline;
use sift_model::package::{Device as PackageDevice, Trust};
use sift_model::published_reader::PublishedReader;
use sift_model::reading_package::{ReadingPackage, ReadingReference};
use sift_model::reading_recipe::{ReaderNames, ReaderParts, ReadingRecipe};
use sift_model::unfit::Unfit;
use sift_model::weights::Layout;
use sift_store::files::Files;

use crate::pack::PackFault;
use crate::pack::kinds::{KIND_REFERENCE, PackageKind};
use crate::pack::package::{PACK_RECIPE, PACK_TOKENIZER};
use crate::pack::precision::Precision;
use crate::pack::reading::reseat::{folded, seated};
use crate::pack::reading::{blanked, sight, stacked, written};
use crate::pack::weights::WeightWriter;
use crate::regions::{ReaderBatching, RegionReader};
use crate::session::Runtime;

const READER_MOST_WORDS: u32 = 4096;
const REFERENCE_HEIGHT: u32 = 48;
const REFERENCE_WIDTH: u32 = 160;
const REFERENCE_ROOM: usize = 8;
const SINGLE_FOLDER: &str = "graphs.cpu";
const HALF_FOLDER: &str = "graphs.gpu";

fn parts(folder: &str) -> ReaderParts {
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

pub(crate) struct ReaderMaking<'a> {
    pub(crate) files: &'a dyn Files,
    pub(crate) deadline: Deadline,
    pub(crate) published: &'a PublishedReader,
    pub(crate) layout: &'a Layout,
}

impl ReaderMaking<'_> {
    fn draw(&self, folder: &Path, names: &ReaderParts, precision: Precision) -> Result<u32, PackFault> {
        let shape = &self.published.shape;
        let decoder = written(shape, self.layout, precision)?;
        self.files.write(&folder.join(&names.decoder), &decoder.graph)?;
        self.files.write(&folder.join(&names.fold), &folded(shape, self.layout, precision)?.graph)?;
        self.files.write(&folder.join(&names.seat), &seated(shape, self.layout, precision)?.graph)?;
        self.files.write(&folder.join(&names.blank), &blanked(shape, self.layout, precision)?.graph)?;
        self.files.write(&folder.join(&names.stack), &stacked(shape, self.layout, precision)?.graph)?;
        let source = self.published.weights();
        let writer = WeightWriter::new(self.files, self.deadline, &source);
        writer.store(&decoder.layout, &decoder.weights, &folder.join(&names.weights))?;
        let seeing = sight::written(shape, self.layout, precision)?;
        self.files.write(&folder.join(&names.sight), &seeing.graph)?;
        writer.store(&seeing.layout, &seeing.weights, &folder.join(&names.sight_weights))?;
        Ok(decoder.vocabulary)
    }
}

impl PackageKind for ReaderMaking<'_> {
    fn place(&self, folder: &Path) -> Result<(), PackFault> {
        let names = ReaderNames {
            tokenizer: PACK_TOKENIZER.to_owned(),
            reference: KIND_REFERENCE.to_owned(),
            gpu: parts(HALF_FOLDER),
            cpu: parts(SINGLE_FOLDER),
        };
        self.files.write(&folder.join(&names.tokenizer), &self.published.tokenizer)?;
        let vocabulary = self.draw(folder, &names.cpu, Precision::Single)?;
        self.draw(folder, &names.gpu, Precision::Half)?;
        let shape = &self.published.shape;
        let thin = |value: usize| u32::try_from(value).unwrap_or(u32::MAX);
        let recipe = ReadingRecipe {
            vocabulary,
            most_words: READER_MOST_WORDS,
            layers: thin(shape.layers),
            hidden: thin(shape.hidden),
            kv_heads: thin(shape.kv_heads),
            head_dim: thin(shape.head_dim),
            patch: thin(shape.sight.patch),
            merge: thin(shape.sight.merge),
            side: thin(shape.sight.side),
            least_pixels: thin(shape.sight.least_pixels),
            most_pixels: thin(shape.sight.most_pixels),
            files: names,
        };
        let (height, width) = (REFERENCE_HEIGHT, REFERENCE_WIDTH);
        let unread = ReadingReference { height, width, words: Vec::new(), sure: Vec::new() };
        self.files.write(&folder.join(KIND_REFERENCE), unread.text().as_bytes())?;
        Ok(self.files.write(&folder.join(PACK_RECIPE), recipe.text().as_bytes())?)
    }

    fn reread(&self, folder: &Path, runtime: &Runtime) -> Result<String, PackFault> {
        let package = ReadingPackage::open(self.files, folder, Trust::Name, self.deadline)?;
        let batching = ReaderBatching::whole(REFERENCE_ROOM);
        let mut reader = RegionReader::of(runtime, &package, PackageDevice::Cpu, batching)?;
        Ok(reader.reread(package.reference())?.text())
    }

    fn prove(&self, named: &Path, runtime: &Runtime) -> Result<(), PackFault> {
        let package = ReadingPackage::open(self.files, named, Trust::Contents, self.deadline)?;
        let batching = ReaderBatching::whole(REFERENCE_ROOM);
        RegionReader::of(runtime, &package, PackageDevice::Cpu, batching)?.checked(package.reference())?;
        Ok(())
    }

    fn identity(&self, folder: &Path) -> Result<ContentHash, Unfit> {
        ReadingPackage::identity(self.files, folder, self.deadline)
    }

    fn listed(&self, folder: &Path) -> Result<Vec<String>, PackFault> {
        let package = ReadingPackage::open(self.files, folder, Trust::Name, self.deadline)?;
        Ok(package.recipe().listed().into_iter().map(str::to_owned).collect())
    }
}
