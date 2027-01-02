use std::ffi::OsString;
use std::path::{Path, PathBuf};

use sift_core::time::{Clock, Deadline};
use sift_model::context::ContextModel;
use sift_model::engines::{PACKAGE_ENGINES, gpu_folder};
use sift_model::formula::{Formula, MASK_INPUT, TOKEN_INPUT};
use sift_model::onnx::{Dimension, Element, ValueInfo};
use sift_model::package::{Device as PackageDevice, Package, Trust};
use sift_model::rung::{ENGINE_RECORD, Rung, rungs, usual};
use sift_start::{Consulted, Consulting, StartFault, consult};
use sift_store::failure::Failure;
use sift_store::files::Files;

use crate::pack::graph::PACK_GRAPH_NAME;
use crate::pack::place::PackingPlace;
use crate::pack::{BuilderFault, PackFault};
use crate::profile::{Compiler, Dimensions, Profile, profile};
use crate::session::provider::ShapeRange;
use crate::signals::GraphSignals;

pub(crate) const ENGINES_FOLDER: &str = PACKAGE_ENGINES;
pub(crate) const BUILDING_FOLDER: &str = ".building";
pub(crate) const MARKER_FILE: &str = ".marker";
pub(crate) const ENGINE_FILE: &str = "engine.plan";
pub(crate) const ENGINE_CONTEXT_FILE: &str = "context.onnx";
const CONTEXT_DRAFT: &str = "context.new";
const MOST_QUOTED_LINES: usize = 5;
const MOST_QUOTED_LETTERS: usize = 1 << 10;
const MOST_REPORTED: usize = 16 << 20;
const BUILDER_LEVEL: &str = "3";
const BANNER: &str = "[TensorRT v";
const DEVICE_PREFIX: &str = "Selected Device: ";
const CAPABILITY_PREFIX: &str = "Compute Capability: ";
const BATCH_DIM: &str = "batch";
const SEQUENCE_DIM: &str = "sequence";
const VERSION_DIVISOR: u32 = 100;
const VERSION_MAJOR: u32 = 10_000;

#[derive(Debug)]
pub struct BuiltEngine {
    pub folder: PathBuf,
    pub engine: PathBuf,
    pub context: PathBuf,
    pub device: String,
    pub version: String,
}

pub struct EngineWanted<'a> {
    pub package: &'a Path,
    pub builder: &'a Path,
    pub rows: Option<u32>,
}

struct Building<'a> {
    files: &'a dyn Files,
    clock: &'a dyn Clock,
    deadline: Deadline,
    package: &'a Package,
    builder: &'a Path,
    engines: &'a Path,
    temporary: &'a Path,
    rung: Rung,
}

pub(crate) struct DeviceReport {
    pub(crate) device: String,
    pub(crate) hardware: String,
    pub(crate) version: String,
}

pub(crate) struct BuilderRun<'a> {
    pub(crate) clock: &'a dyn Clock,
    pub(crate) deadline: Deadline,
    pub(crate) builder: &'a Path,
}

pub(crate) fn build(
    files: &dyn Files,
    clock: &dyn Clock,
    deadline: Deadline,
    wanted: &EngineWanted<'_>,
) -> Result<BuiltEngine, PackFault> {
    let package = Package::open(files, wanted.package, Trust::Contents, deadline)?;
    let rung = rung_of(package.formula(), wanted.rows)?;
    let engines = wanted.package.join(ENGINES_FOLDER);
    let place = PackingPlace::begin(files, &engines.join(BUILDING_FOLDER))?;
    place.run(|temporary| {
        files.write(&temporary.join(MARKER_FILE), &[])?;
        let builder = wanted.builder;
        attempt(&Building { files, clock, deadline, package: &package, builder, engines: &engines, temporary, rung })
    })
}

fn rung_of(formula: &Formula, rows: Option<u32>) -> Result<Rung, PackFault> {
    let tokens = formula.longest_row();
    let Some(asked) = rows else { return Ok(Rung { rows: usual(formula.kind), tokens }) };
    let offered = rungs(formula.kind);
    if offered.contains(&asked) {
        return Ok(Rung { rows: asked, tokens });
    }
    let offered = offered.iter().map(ToString::to_string).collect::<Vec<String>>().join(", ");
    Err(BuilderFault::Rungless { asked, offered }.into())
}

fn attempt(building: &Building<'_>) -> Result<BuiltEngine, PackFault> {
    let package = building.package;
    let graph = package.files(PackageDevice::Gpu).graph;
    let temporary_engine = building.temporary.join(ENGINE_FILE);
    let range = rows_range(package.formula(), building.rung);
    let arguments = builder_arguments(&graph, &temporary_engine, &range);
    let program = building.builder.display().to_string();
    let run = BuilderRun { clock: building.clock, deadline: building.deadline, builder: building.builder };
    let output = consulted(&run, &arguments)?;
    let report = reported(&output, &program)?;
    require_engine(building.files, &temporary_engine)?;
    let drafted = building.temporary.join(CONTEXT_DRAFT);
    building.files.write(&drafted, &context_bytes(package, &report)?)?;
    let noted = building.temporary.join(ENGINE_RECORD);
    building.files.write(&noted, building.rung.written().as_bytes())?;
    let folder = building.engines.join(folder_name(&report.device, &report.version)).join(building.rung.folder());
    let (engine, context) = (folder.join(ENGINE_FILE), folder.join(ENGINE_CONTEXT_FILE));
    building.files.rename(&temporary_engine, &engine)?;
    building.files.rename(&drafted, &context)?;
    building.files.rename(&noted, &folder.join(ENGINE_RECORD))?;
    Ok(BuiltEngine { folder, engine, context, device: report.device, version: report.version })
}

pub(crate) fn require_engine(files: &dyn Files, engine: &Path) -> Result<(), PackFault> {
    match files.length(engine) {
        Ok(length) if length > 0 => files.settle(engine).map_err(PackFault::Unreadable),
        Ok(_) | Err(Failure::Missing(_)) => Err(BuilderFault::Missing(engine.to_owned()).into()),
        Err(other) => Err(PackFault::Unreadable(other)),
    }
}

fn rows_range(formula: &Formula, rung: Rung) -> ShapeRange {
    let Profile { smallest, optimal, largest } = profile(formula, Compiler::TensorRt).narrowed(rung.rows);
    let shapes = |dimensions: Dimensions| dimensions.written(TOKEN_INPUT, MASK_INPUT);
    ShapeRange { least: shapes(smallest), usual: shapes(optimal), most: shapes(largest) }
}

pub(crate) fn builder_arguments(graph: &Path, engine: &Path, range: &ShapeRange) -> Vec<OsString> {
    let listed = [
        format!("--onnx={}", graph.display()),
        String::from("--stronglyTyped"),
        format!("--builderOptimizationLevel={BUILDER_LEVEL}"),
        format!("--minShapes={}", range.least),
        format!("--optShapes={}", range.usual),
        format!("--maxShapes={}", range.most),
        format!("--saveEngine={}", engine.display()),
        String::from("--skipInference"),
    ];
    listed.into_iter().map(OsString::from).collect()
}

pub(crate) fn consulted(run: &BuilderRun<'_>, arguments: &[OsString]) -> Result<String, PackFault> {
    let program = run.builder.display().to_string();
    let consulting = Consulting { clock: run.clock, deadline: run.deadline, most: MOST_REPORTED };
    match consult(run.builder, arguments, &consulting) {
        Ok(Consulted { code: Some(0), output }) => Ok(String::from_utf8_lossy(&output).into_owned()),
        Ok(Consulted { code, output }) => {
            let said = last_words(&String::from_utf8_lossy(&output));
            Err(BuilderFault::Failed { program, code, said }.into())
        }
        Err(StartFault::Wordy { most }) => Err(BuilderFault::Wordy { program, most }.into()),
        Err(StartFault::Late) => Err(BuilderFault::Late(program).into()),
        Err(fault) => Err(BuilderFault::Unstarted { program, cause: fault.to_string() }.into()),
    }
}

fn last_words(output: &str) -> String {
    let lines: Vec<&str> = output.lines().map(str::trim).filter(|line| !line.is_empty()).collect();
    let quoted = lines.get(lines.len().saturating_sub(MOST_QUOTED_LINES)..).unwrap_or_default().join("; ");
    let beyond = quoted.chars().count().saturating_sub(MOST_QUOTED_LETTERS);
    quoted.chars().skip(beyond).collect()
}

pub(crate) fn reported(output: &str, program: &str) -> Result<DeviceReport, PackFault> {
    let version = version_of(output, program)?;
    let device = piece(output, DEVICE_PREFIX).filter(|found| !found.is_empty());
    let Some(device) = device else { return Err(missing(program, "the GPU name")) };
    let capability = piece(output, CAPABILITY_PREFIX).unwrap_or_default();
    let hardware: String = capability.chars().filter(char::is_ascii_digit).collect();
    if hardware.is_empty() {
        return Err(missing(program, "the compute capability"));
    }
    Ok(DeviceReport { device, hardware, version })
}

fn piece(output: &str, prefix: &str) -> Option<String> {
    output.lines().find_map(|line| line.split_once(prefix).map(|(_, rest)| rest.trim().to_owned()))
}

fn version_of(output: &str, program: &str) -> Result<String, PackFault> {
    let Some((_, after)) = output.split_once(BANNER) else {
        return Err(missing(program, "its TensorRT version"));
    };
    let Some((digits, _)) = after.split_once(']') else {
        return Err(missing(program, "its TensorRT version"));
    };
    let number = digits.parse::<u32>().map_err(|_error| missing(program, "its TensorRT version"))?;
    Ok(version_text(number))
}

fn version_text(value: u32) -> String {
    let major = value / VERSION_MAJOR;
    let minor = value.checked_div(VERSION_DIVISOR).unwrap_or(0) % VERSION_DIVISOR;
    let patch = value % VERSION_DIVISOR;
    format!("{major}.{minor}.{patch}")
}

fn missing(program: &str, what: &str) -> PackFault {
    BuilderFault::Unreported { program: program.to_owned(), missing: what.to_owned() }.into()
}

pub(crate) fn folder_name(device: &str, version: &str) -> String {
    format!("{}-{version}", gpu_folder(device))
}

fn context_bytes(package: &Package, report: &DeviceReport) -> Result<Vec<u8>, PackFault> {
    let formula = package.formula();
    let inputs = formula
        .inputs
        .iter()
        .map(|name| ValueInfo {
            name: name.clone(),
            element: Element::Int64,
            shape: vec![Dimension::Named(BATCH_DIM.to_owned()), Dimension::Named(SEQUENCE_DIM.to_owned())],
        })
        .collect();
    let output = ValueInfo {
        name: formula.output.clone(),
        element: Element::Float,
        shape: vec![Dimension::Named(BATCH_DIM.to_owned()), Dimension::Fixed(u64::from(formula.width))],
    };
    let model = package
        .files(PackageDevice::Gpu)
        .graph
        .file_name()
        .map_or_else(|| String::from("model.onnx"), |name| name.to_string_lossy().into_owned());
    let context = ContextModel {
        name: PACK_GRAPH_NAME.to_owned(),
        inputs,
        outputs: vec![output],
        engine: ENGINE_FILE.to_owned(),
        hardware: report.hardware.clone(),
        model,
    };
    Ok(context.encoded()?)
}

pub(crate) struct RungMade<'a> {
    pub(crate) engines: &'a Path,
    pub(crate) temporary: &'a Path,
    pub(crate) parts: &'a [&'a str],
    pub(crate) shown: &'a str,
    pub(crate) rung: Rung,
}

pub(crate) fn settle(files: &dyn Files, report: DeviceReport, made: &RungMade<'_>) -> Result<BuiltEngine, PackFault> {
    let folder = made.engines.join(folder_name(&report.device, &report.version)).join(made.rung.folder());
    for part in made.parts {
        for file in [ENGINE_FILE, ENGINE_CONTEXT_FILE] {
            files.rename(&made.temporary.join(part).join(file), &folder.join(part).join(file))?;
        }
    }
    let noted = made.temporary.join(ENGINE_RECORD);
    files.write(&noted, made.rung.written().as_bytes())?;
    files.rename(&noted, &folder.join(ENGINE_RECORD))?;
    let held = folder.join(made.shown);
    let (engine, context) = (held.join(ENGINE_FILE), held.join(ENGINE_CONTEXT_FILE));
    Ok(BuiltEngine { folder, engine, context, device: report.device, version: report.version })
}

pub(crate) struct PartAsked<'a> {
    pub(crate) name: &'a str,
    pub(crate) graph: &'a Path,
    pub(crate) signals: GraphSignals,
    pub(crate) range: ShapeRange,
}

pub(crate) fn build_part(
    files: &dyn Files,
    run: &BuilderRun<'_>,
    temporary: &Path,
    asked: PartAsked<'_>,
) -> Result<DeviceReport, PackFault> {
    let folder = temporary.join(asked.name);
    files.write(&folder.join(MARKER_FILE), &[])?;
    let engine = folder.join(ENGINE_FILE);
    let output = consulted(run, &builder_arguments(asked.graph, &engine, &asked.range))?;
    let report = reported(&output, &run.builder.display().to_string())?;
    require_engine(files, &engine)?;
    let model = asked.graph.file_name().map_or_else(String::new, |name| name.to_string_lossy().into_owned());
    let GraphSignals { inputs, outputs } = asked.signals;
    let context = ContextModel {
        name: asked.name.to_owned(),
        inputs,
        outputs,
        engine: ENGINE_FILE.to_owned(),
        hardware: report.hardware.clone(),
        model,
    };
    files.write(&folder.join(ENGINE_CONTEXT_FILE), &context.encoded()?)?;
    Ok(report)
}
