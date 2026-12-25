use std::path::Path;

use sift_core::time::Deadline;
use sift_model::package::{Device as PackageDevice, Trust};
use sift_model::published_reader::PublishedReader;
use sift_model::reading_package::{ReadingPackage, ReadingReference};
use sift_model::reading_recipe::{ReaderNames, ReaderParts, ReadingRecipe};
use sift_model::weights::Layout;
use sift_store::files::Files;

use crate::pack::package::{
    Installing, MadePackage, MakingSteps, PACK_RECIPE, PACK_STAGING, PACK_TOKENIZER, PackRequest, install, make_named,
};
use crate::pack::place::PackingPlace;
use crate::pack::precision::Precision;
use crate::pack::reading::{blanked, joined, sight, stacked, written};
use crate::pack::weights::WeightWriter;
use crate::pack::{PackFault, PackedPackage};
use crate::regions::{ReaderBatching, RegionReader};
use crate::session::Runtime;

const READER_REFERENCE: &str = "reference.json";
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
        join: named("join.onnx"),
        blank: named("blank.onnx"),
        stack: named("stack.onnx"),
        weights: named("weights.safetensors"),
        sight: named("sight/sight.onnx"),
        sight_weights: named("sight/weights.safetensors"),
    }
}

struct ReaderMaking<'a> {
    files: &'a dyn Files,
    deadline: Deadline,
    published: &'a PublishedReader,
    layout: &'a Layout,
}

impl ReaderMaking<'_> {
    fn draw(&self, folder: &Path, names: &ReaderParts, precision: Precision) -> Result<u32, PackFault> {
        let shape = &self.published.shape;
        let decoder = written(shape, self.layout, precision)?;
        self.files.write(&folder.join(&names.decoder), &decoder.graph)?;
        self.files.write(&folder.join(&names.join), &joined(shape, self.layout, precision)?.graph)?;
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

    fn place(&self, folder: &Path) -> Result<(), PackFault> {
        let names = ReaderNames {
            tokenizer: PACK_TOKENIZER.to_owned(),
            reference: READER_REFERENCE.to_owned(),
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
        self.files.write(&folder.join(READER_REFERENCE), unread.text().as_bytes())?;
        Ok(self.files.write(&folder.join(PACK_RECIPE), recipe.text().as_bytes())?)
    }

    fn record(&self, folder: &Path, runtime: &Runtime) -> Result<(), PackFault> {
        let package = ReadingPackage::open(self.files, folder, Trust::Name, self.deadline)?;
        let batching = ReaderBatching::whole(REFERENCE_ROOM);
        let mut reader = RegionReader::of(runtime, &package, PackageDevice::Cpu, batching)?;
        let reference = reader.reread(package.reference())?;
        let path = folder.join(READER_REFERENCE);
        self.files.remove(&path)?;
        Ok(self.files.write(&path, reference.text().as_bytes())?)
    }

    fn made(&self, stage: &Path, runtime: &Runtime) -> Result<MadePackage, PackFault> {
        let fill = |folder: &Path| {
            self.place(folder)?;
            self.record(folder, runtime)
        };
        let prove = |named: &Path| {
            let package = ReadingPackage::open(self.files, named, Trust::Contents, self.deadline)?;
            let batching = ReaderBatching::whole(REFERENCE_ROOM);
            RegionReader::of(runtime, &package, PackageDevice::Cpu, batching)?.checked(package.reference())?;
            Ok(())
        };
        let held = |folder: &Path| ReadingPackage::identity(self.files, folder, self.deadline);
        make_named(self.files, stage, &MakingSteps { fill: &fill, held: &held, prove: &prove })
    }
}

pub(crate) fn assemble_reader(
    files: &dyn Files,
    deadline: Deadline,
    request: &PackRequest<'_>,
) -> Result<PackedPackage, PackFault> {
    let published = PublishedReader::open(files, request.from, deadline)?;
    let layout = Layout::read(files, &published.weights(), deadline)?;
    let making = ReaderMaking { files, deadline, published: &published, layout: &layout };
    let place = PackingPlace::begin(files, &request.to.join(PACK_STAGING))?;
    let path = place.run(|stage| {
        let made = making.made(stage, request.runtime)?;
        let package = ReadingPackage::open(files, &made.folder, Trust::Name, deadline)?;
        let mut names = package.recipe().listed();
        names.push(PACK_RECIPE);
        let target = request.to.join(made.name.to_string());
        let held = |folder: &Path| ReadingPackage::identity(files, folder, deadline);
        install(&Installing { files, names: &names, held: &held }, &made, &target)?;
        Ok(target)
    })?;
    Ok(PackedPackage { path, verdict: String::from("passed") })
}
