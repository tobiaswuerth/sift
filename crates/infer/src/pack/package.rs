use std::path::Path;

use sift_core::num::at;
use sift_core::time::Deadline;
use sift_model::package::{Package, Trust};
use sift_model::published::{Family, Published};
use sift_model::reference::{Case, Reference};
use sift_model::weights::Layout;
use sift_store::files::Files;

use crate::pack::graph::Built;
use crate::pack::precision::Precision;
use crate::pack::weights::WeightWriter;
use crate::pack::{PackFault, PackedPackage, bert, decoder, encoder, reference, text};
use crate::session::{Choice, Runtime, bare};

const PACK_STAGE: &str = "0000000000000000000000000000000000000000000000000000000000000000";
const PACK_TOKENIZER: &str = "tokenizer.json";
const PACK_REFERENCE: &str = "reference.bin";
const PACK_RECIPE: &str = "package.json";
const PACK_CPU_GRAPH: &str = "graphs.cpu/model.onnx";
const PACK_CPU_WEIGHTS: &str = "graphs.cpu/weights.safetensors";
const PACK_GPU_GRAPH: &str = "graphs.gpu/model.onnx";
const PACK_GPU_WEIGHTS: &str = "graphs.gpu/weights.safetensors";
const PACK_COSINE: f64 = 0.999;
const PACK_MAX_WIDTH: u32 = 1024;

pub(crate) struct PackRequest<'a> {
    pub(crate) from: &'a Path,
    pub(crate) to: &'a Path,
    pub(crate) width: u32,
    pub(crate) runtime: &'a Runtime,
}

struct PackagePlacement<'a> {
    files: &'a dyn Files,
    deadline: Deadline,
    published: &'a Published,
    cpu: &'a Built,
    gpu: &'a Built,
    stage: &'a Path,
    width: u32,
}

pub(crate) fn assemble(
    files: &dyn Files,
    deadline: Deadline,
    request: &PackRequest<'_>,
) -> Result<PackedPackage, PackFault> {
    let published = Published::open(files, request.from, deadline)?;
    checked_width(&published, request.width)?;
    let cpu = drawn(&published, files, deadline, request.width, Precision::Single)?;
    let gpu = drawn(&published, files, deadline, request.width, gpu_precision(&published))?;
    let stage = request.to.join(PACK_STAGE);
    files.erase(&stage)?;
    let placement = PackagePlacement {
        files,
        deadline,
        published: &published,
        cpu: &cpu,
        gpu: &gpu,
        stage: &stage,
        width: request.width,
    };
    place(&placement)?;
    let package = Package::open(files, &stage, Trust::Name, deadline)?;
    let mut session = bare(request.runtime, &package)?;
    let width = if published.recipe.ranks { 1 } else { request.width };
    let reference = reference::reference_for(&mut session, &published, width)?;
    let reference_path = stage.join(PACK_REFERENCE);
    files.remove(&reference_path)?;
    files.write(&reference_path, &reference.bytes())?;
    let name = Package::identity(files, &stage, deadline)?;
    let target = request.to.join(name.to_string());
    files.erase(&target)?;
    files.rename(&stage, &target)?;
    let stored = Package::open(files, &target, Trust::Contents, deadline)?;
    request.runtime.session(&stored, Choice::Cpu)?;
    Ok(PackedPackage { path: target, verdict: String::from("passed") })
}

const fn gpu_precision(published: &Published) -> Precision {
    match published.shape.family {
        Family::Qwen3 | Family::ModernBert => Precision::Half,
        Family::Bert => Precision::Single,
    }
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
        Family::Bert => bert::written(published, layout, width),
    }
}

fn checked_width(published: &Published, width: u32) -> Result<(), PackFault> {
    if published.recipe.ranks {
        return if width == 1 { Ok(()) } else { Err(PackFault::Width { asked: width, available: 1 }) };
    }
    let hidden = u32::try_from(published.shape.hidden).unwrap_or(u32::MAX);
    let pooled = if at(published.recipe.pooled) == published.shape.hidden { hidden } else { published.recipe.pooled };
    let available = pooled.min(PACK_MAX_WIDTH);
    if (1..=available).contains(&width) { Ok(()) } else { Err(PackFault::Width { asked: width, available }) }
}

fn place(context: &PackagePlacement<'_>) -> Result<(), PackFault> {
    let files = context.files;
    let stage = context.stage;
    files.write(&stage.join(PACK_TOKENIZER), &context.published.tokenizer)?;
    files.write(&stage.join(PACK_CPU_GRAPH), &context.cpu.graph)?;
    files.write(&stage.join(PACK_GPU_GRAPH), &context.gpu.graph)?;
    let source = context.published.weights();
    let writer = WeightWriter::new(files, context.deadline, &source);
    writer.store(&context.cpu.layout, &context.cpu.weights, &stage.join(PACK_CPU_WEIGHTS))?;
    writer.store(&context.gpu.layout, &context.gpu.weights, &stage.join(PACK_GPU_WEIGHTS))?;
    let width = if context.published.recipe.ranks { 1 } else { context.width };
    let cases = vec![Case { ids: vec![1], output: vec![0.0; at(width)] }];
    let placeholder = Reference::new(width, cases)?;
    files.write(&stage.join(PACK_REFERENCE), &placeholder.bytes())?;
    let recipe = recipe_text(context.published, context.width, context.cpu.vocabulary);
    files.write(&stage.join(PACK_RECIPE), recipe.as_bytes())?;
    Ok(())
}

fn recipe_text(published: &Published, width: u32, vocabulary: u64) -> String {
    let recipe = &published.recipe;
    let kind = if recipe.ranks { "ranking" } else { "embedding" };
    let kept = if recipe.ranks { 1 } else { width };
    let output = if recipe.ranks { "scores" } else { "vectors" };
    let files = format!(
        "{{\"tokenizer\":\"{PACK_TOKENIZER}\",\"reference\":\"{PACK_REFERENCE}\",\
         \"gpu\":{{\"graph\":\"{PACK_GPU_GRAPH}\",\"weights\":\"{PACK_GPU_WEIGHTS}\"}},\
         \"cpu\":{{\"graph\":\"{PACK_CPU_GRAPH}\",\"weights\":\"{PACK_CPU_WEIGHTS}\"}}}}"
    );
    format!(
        "{{\"kind\":\"{kind}\",\"width\":{kept},\"most_tokens\":{},\"vocabulary\":{vocabulary},\"query\":{},\
         \"passage\":{},\"inputs\":[\"input_ids\",\"attention_mask\"],\"output\":\"{output}\",\"files\":{files},\
         \"cosine\":{PACK_COSINE:.3}}}",
        recipe.most_tokens,
        text::quoted(&recipe.query),
        text::quoted(&recipe.passage),
    )
}
