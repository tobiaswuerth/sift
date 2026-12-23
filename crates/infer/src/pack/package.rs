use std::path::{Path, PathBuf};

use sift_core::hash::ContentHash;
use sift_core::num::at;
use sift_core::time::Deadline;
use sift_model::formula::{Formula, Names, Pair, Purpose};
use sift_model::libraries::ModelRoute;
use sift_model::package::{Device as PackageDevice, Package, Trust};
use sift_model::published::{Family, Published};
use sift_model::reference::{Case, Reference};
use sift_model::weights::Layout;
use sift_store::files::Files;

use crate::pack::graph::{Built, PACK_MASK_INPUT, PACK_TOKENS_INPUT};
use crate::pack::place::PackingPlace;
use crate::pack::precision::Precision;
use crate::pack::weights::WeightWriter;
use crate::pack::{PackFault, PackedPackage, decoder, encoder, reference};
use crate::session::{Runtime, bare, verify};

const PACK_STAGING: &str = ".staging";
const UNNAMED: &str = "0000000000000000000000000000000000000000000000000000000000000000";
const PACK_TOKENIZER: &str = "tokenizer.json";
const PACK_REFERENCE: &str = "reference.bin";
const PACK_RECIPE: &str = "package.json";
const PACK_CPU_GRAPH: &str = "graphs.cpu/model.onnx";
const PACK_CPU_WEIGHTS: &str = "graphs.cpu/weights.safetensors";
const PACK_GPU_GRAPH: &str = "graphs.gpu/model.onnx";
const PACK_GPU_WEIGHTS: &str = "graphs.gpu/weights.safetensors";
const PACK_FILES: [&str; 7] =
    [PACK_TOKENIZER, PACK_REFERENCE, PACK_CPU_GRAPH, PACK_CPU_WEIGHTS, PACK_GPU_GRAPH, PACK_GPU_WEIGHTS, PACK_RECIPE];
const PACK_COSINE: f64 = 0.999;
const PACK_MAX_WIDTH: u32 = 1024;

pub(crate) struct PackRequest<'a> {
    pub(crate) from: &'a Path,
    pub(crate) to: &'a Path,
    pub(crate) width: u32,
    pub(crate) runtime: &'a Runtime,
}

struct Making<'a> {
    files: &'a dyn Files,
    deadline: Deadline,
    published: &'a Published,
    cpu: &'a Built,
    gpu: &'a Built,
    width: u32,
}

struct MadePackage {
    folder: PathBuf,
    name: ContentHash,
}

pub(crate) fn assemble(
    files: &dyn Files,
    deadline: Deadline,
    request: &PackRequest<'_>,
) -> Result<PackedPackage, PackFault> {
    let published = Published::open(files, request.from, deadline)?;
    checked_width(&published, request.width)?;
    let cpu = drawn(&published, files, deadline, request.width, Precision::Single)?;
    let gpu = drawn(&published, files, deadline, request.width, Precision::Half)?;
    let making = Making { files, deadline, published: &published, cpu: &cpu, gpu: &gpu, width: request.width };
    let place = PackingPlace::begin(files, &request.to.join(PACK_STAGING))?;
    let path = place.run(|stage| {
        let made = making.made(stage, request.runtime)?;
        let target = request.to.join(made.name.to_string());
        install(files, deadline, &made, &target)?;
        Ok(target)
    })?;
    Ok(PackedPackage { path, verdict: String::from("passed") })
}

impl Making<'_> {
    fn made(&self, stage: &Path, runtime: &Runtime) -> Result<MadePackage, PackFault> {
        let folder = stage.join(UNNAMED);
        self.place(&folder)?;
        self.record(&folder, runtime)?;
        let name = Package::identity(self.files, &folder, self.deadline)?;
        let named = stage.join(name.to_string());
        self.files.rename(&folder, &named)?;
        let package = Package::open(self.files, &named, Trust::Contents, self.deadline)?;
        let halved = bare(runtime, &package, PackageDevice::Gpu).and_then(|mut session| verify(&mut session, &package));
        halved.map_err(PackFault::Unlike)?;
        runtime.session(&package, ModelRoute::Cpu)?;
        Ok(MadePackage { folder: named, name })
    }

    fn record(&self, folder: &Path, runtime: &Runtime) -> Result<(), PackFault> {
        let package = Package::open(self.files, folder, Trust::Name, self.deadline)?;
        let mut session = bare(runtime, &package, PackageDevice::Cpu)?;
        let reference = reference::reference_for(&mut session, self.published, self.kept_width())?;
        let path = folder.join(PACK_REFERENCE);
        self.files.remove(&path)?;
        Ok(self.files.write(&path, &reference.bytes())?)
    }

    const fn kept_width(&self) -> u32 {
        if self.published.recipe.ranks { 1 } else { self.width }
    }

    fn place(&self, folder: &Path) -> Result<(), PackFault> {
        let files = self.files;
        files.write(&folder.join(PACK_TOKENIZER), &self.published.tokenizer)?;
        files.write(&folder.join(PACK_CPU_GRAPH), &self.cpu.graph)?;
        files.write(&folder.join(PACK_GPU_GRAPH), &self.gpu.graph)?;
        let source = self.published.weights();
        let writer = WeightWriter::new(files, self.deadline, &source);
        writer.store(&self.cpu.layout, &self.cpu.weights, &folder.join(PACK_CPU_WEIGHTS))?;
        writer.store(&self.gpu.layout, &self.gpu.weights, &folder.join(PACK_GPU_WEIGHTS))?;
        let width = self.kept_width();
        let cases = vec![Case { ids: vec![1], output: vec![0.0; at(width)] }];
        let placeholder = Reference::new(width, cases)?;
        files.write(&folder.join(PACK_REFERENCE), &placeholder.bytes())?;
        let recipe = recipe(self.published, width, self.cpu.vocabulary);
        files.write(&folder.join(PACK_RECIPE), recipe.text().as_bytes())?;
        Ok(())
    }
}

fn install(files: &dyn Files, deadline: Deadline, made: &MadePackage, target: &Path) -> Result<(), PackFault> {
    if files.list(target)?.is_empty() && files.rename(&made.folder, target).is_ok() {
        return Ok(());
    }
    if Package::identity(files, target, deadline).is_ok_and(|held| held == made.name) {
        return Ok(());
    }
    for file in PACK_FILES {
        files.rename(&made.folder.join(file), &target.join(file))?;
    }
    Ok(())
}

fn drawn(
    published: &Published,
    files: &dyn Files,
    deadline: Deadline,
    width: u32,
    precision: Precision,
) -> Result<Built, PackFault> {
    let layout = Layout::read(files, &published.weights(), deadline)?;
    match published.shape.family {
        Family::Qwen3 => decoder::written(published, layout, width, precision),
        Family::ModernBert => encoder::written(published, layout, width, precision),
    }
}

fn checked_width(published: &Published, width: u32) -> Result<(), PackFault> {
    if published.recipe.ranks {
        return if width == 1 { Ok(()) } else { Err(PackFault::Width { asked: width, available: 1 }) };
    }
    let available = published.recipe.pooled.min(PACK_MAX_WIDTH);
    if (1..=available).contains(&width) { Ok(()) } else { Err(PackFault::Width { asked: width, available }) }
}

fn recipe(published: &Published, width: u32, vocabulary: u32) -> Formula {
    let made = &published.recipe;
    let pair = |graph: &str, weights: &str| Pair { graph: graph.to_owned(), weights: weights.to_owned() };
    Formula {
        kind: if made.ranks { Purpose::Ranking } else { Purpose::Embedding },
        width,
        most_tokens: made.most_tokens,
        vocabulary,
        query: made.query.clone(),
        passage: made.passage.clone(),
        inputs: vec![PACK_TOKENS_INPUT.to_owned(), PACK_MASK_INPUT.to_owned()],
        output: String::from(if made.ranks { "scores" } else { "vectors" }),
        files: Names {
            tokenizer: PACK_TOKENIZER.to_owned(),
            reference: PACK_REFERENCE.to_owned(),
            gpu: pair(PACK_GPU_GRAPH, PACK_GPU_WEIGHTS),
            cpu: pair(PACK_CPU_GRAPH, PACK_CPU_WEIGHTS),
        },
        cosine: PACK_COSINE,
    }
}
