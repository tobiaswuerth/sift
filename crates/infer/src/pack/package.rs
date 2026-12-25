use std::path::{Path, PathBuf};

use sift_core::hash::ContentHash;
use sift_core::num::at;
use sift_core::time::Deadline;
use sift_model::formula::{Formula, MASK_INPUT, Names, Pair, Purpose, TOKEN_INPUT};
use sift_model::libraries::ModelRoute;
use sift_model::package::{Device as PackageDevice, Package, Trust};
use sift_model::published::{Family, Published};
use sift_model::reference::{Case, Reference};
use sift_model::tokens::Tokens;
use sift_model::unfit::Unfit;
use sift_model::weights::Layout;
use sift_store::failure::Failure;
use sift_store::files::Files;

use crate::pack::graph::Built;
use crate::pack::output::refuse_unused_projection;
use crate::pack::place::PackingPlace;
use crate::pack::precision::Precision;
use crate::pack::weights::WeightWriter;
use crate::pack::{PackFault, PackedPackage, decoder, encoder, reference};
use crate::session::{Breakdown, Runtime, bare, verify};

pub(crate) const PACK_STAGING: &str = ".staging";
const UNNAMED: &str = "0000000000000000000000000000000000000000000000000000000000000000";
pub(crate) const PACK_TOKENIZER: &str = "tokenizer.json";
const PACK_REFERENCE: &str = "reference.bin";
pub(crate) const PACK_RECIPE: &str = "package.json";
const PACK_CPU_GRAPH: &str = "graphs.cpu/model.onnx";
const PACK_CPU_WEIGHTS: &str = "graphs.cpu/weights.safetensors";
const PACK_GPU_GRAPH: &str = "graphs.gpu/model.onnx";
const PACK_GPU_WEIGHTS: &str = "graphs.gpu/weights.safetensors";
const PACK_FILES: [&str; 7] =
    [PACK_TOKENIZER, PACK_REFERENCE, PACK_CPU_GRAPH, PACK_CPU_WEIGHTS, PACK_GPU_GRAPH, PACK_GPU_WEIGHTS, PACK_RECIPE];
const PACK_COSINE: f64 = 0.999;
const PACK_MAX_WIDTH: u32 = 1024;

#[derive(Clone, Copy)]
pub struct PackRequest<'a> {
    pub from: &'a Path,
    pub to: &'a Path,
    pub width: u32,
    pub runtime: &'a Runtime,
}

struct Making<'a> {
    files: &'a dyn Files,
    deadline: Deadline,
    published: &'a Published,
    cpu: &'a Built,
    gpu: &'a Built,
    width: u32,
}

pub(crate) struct MadePackage {
    pub(crate) folder: PathBuf,
    pub(crate) name: ContentHash,
}

pub(crate) struct MakingSteps<'a> {
    pub(crate) fill: &'a dyn Fn(&Path) -> Result<(), PackFault>,
    pub(crate) held: &'a dyn Fn(&Path) -> Result<ContentHash, Unfit>,
    pub(crate) prove: &'a dyn Fn(&Path) -> Result<(), PackFault>,
}

pub(crate) fn make_named(files: &dyn Files, stage: &Path, steps: &MakingSteps<'_>) -> Result<MadePackage, PackFault> {
    let folder = stage.join(UNNAMED);
    (steps.fill)(&folder)?;
    let name = (steps.held)(&folder)?;
    let named = stage.join(name.to_string());
    files.rename(&folder, &named)?;
    (steps.prove)(&named)?;
    Ok(MadePackage { folder: named, name })
}

pub(crate) struct Installing<'a> {
    pub(crate) files: &'a dyn Files,
    pub(crate) names: &'a [&'a str],
    pub(crate) held: &'a dyn Fn(&Path) -> Result<ContentHash, Unfit>,
}

pub(crate) fn assemble(
    files: &dyn Files,
    deadline: Deadline,
    request: &PackRequest<'_>,
) -> Result<PackedPackage, PackFault> {
    let published = Published::open(files, request.from, deadline)?;
    let layout = Layout::read(files, &published.weights(), deadline)?;
    refuse_unused_projection(&published, &layout)?;
    checked_width(&published, request.width)?;
    let cpu = drawn(&published, layout.clone(), request.width, Precision::Single)?;
    let tokens = Tokens::load(&published.tokenizer, published.recipe.most_tokens)?;
    if let Some(unknown) = tokens.token_beyond(cpu.vocabulary) {
        return Err(Unfit::Tokens(format!("it {unknown}")).into());
    }
    let gpu = drawn(&published, layout, request.width, Precision::Half)?;
    let making = Making { files, deadline, published: &published, cpu: &cpu, gpu: &gpu, width: request.width };
    let place = PackingPlace::begin(files, &request.to.join(PACK_STAGING))?;
    let path = place.run(|stage| {
        let made = making.made(stage, request.runtime)?;
        let target = request.to.join(made.name.to_string());
        let held = |folder: &Path| Package::identity(files, folder, deadline);
        install(&Installing { files, names: &PACK_FILES, held: &held }, &made, &target)?;
        Ok(target)
    })?;
    Ok(PackedPackage { path, verdict: String::from("passed") })
}

impl Making<'_> {
    fn made(&self, stage: &Path, runtime: &Runtime) -> Result<MadePackage, PackFault> {
        let fill = |folder: &Path| {
            self.place(folder)?;
            self.record(folder, runtime)
        };
        let prove = |named: &Path| {
            let package = Package::open(self.files, named, Trust::Contents, self.deadline)?;
            let halved =
                bare(runtime, &package, PackageDevice::Gpu).and_then(|mut session| verify(&mut session, &package));
            halved.map_err(unlike)?;
            runtime.session(&package, ModelRoute::Cpu)?;
            Ok(())
        };
        let held = |folder: &Path| Package::identity(self.files, folder, self.deadline);
        make_named(self.files, stage, &MakingSteps { fill: &fill, held: &held, prove: &prove })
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

const fn unlike(breakdown: Breakdown) -> PackFault {
    let answered = matches!(
        breakdown,
        Breakdown::Reference { .. } | Breakdown::Score { .. } | Breakdown::Number | Breakdown::Length
    );
    if answered { PackFault::Unlike(breakdown) } else { PackFault::Session(breakdown) }
}

fn uncompared(unfit: Unfit) -> Option<Failure> {
    let Unfit::Unreadable(failure) = unfit else { return None };
    if matches!(failure, Failure::Missing(_)) { None } else { Some(failure) }
}

fn holds(installing: &Installing<'_>, made: &MadePackage, target: &Path) -> Result<bool, PackFault> {
    match (installing.held)(target) {
        Ok(held) => Ok(held == made.name),
        Err(unfit) => uncompared(unfit).map_or(Ok(false), |failure| Err(failure.into())),
    }
}

pub(crate) fn install(installing: &Installing<'_>, made: &MadePackage, target: &Path) -> Result<(), PackFault> {
    let files = installing.files;
    if files.list(target)?.is_empty() {
        let Err(refused) = files.rename(&made.folder, target) else { return Ok(()) };
        if matches!(files.length(target), Err(Failure::Missing(_))) {
            return Err(refused.into());
        }
    }
    if holds(installing, made, target)? {
        return Ok(());
    }
    for file in installing.names {
        files.rename(&made.folder.join(file), &target.join(file))?;
    }
    Ok(())
}

fn drawn(published: &Published, layout: Layout, width: u32, precision: Precision) -> Result<Built, PackFault> {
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
        inputs: vec![TOKEN_INPUT.to_owned(), MASK_INPUT.to_owned()],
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
