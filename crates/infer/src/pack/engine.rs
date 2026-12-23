use std::ffi::OsString;
use std::path::{Path, PathBuf};

use sift_core::time::{Clock, Deadline};
use sift_model::context::ContextModel;
use sift_model::formula::Formula;
use sift_model::onnx::{Dimension, Element, ValueInfo};
use sift_model::package::{Device as PackageDevice, Package, Trust};
use sift_start::{Consulted, Consulting, StartFault, consult};
use sift_store::failure::Failure;
use sift_store::files::Files;

use crate::pack::PackFault;
use crate::pack::graph::{PACK_GRAPH_NAME, PACK_MASK_INPUT, PACK_TOKENS_INPUT};
use crate::profile::{Compiler, Dimensions, Profile, profile};

pub(crate) const ENGINES_FOLDER: &str = "engines";
const BUILDING_FOLDER: &str = ".building";
const MARKER_FILE: &str = ".marker";
const ENGINE_FILE: &str = "engine.plan";
const ENGINE_CONTEXT_FILE: &str = "context.onnx";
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

struct Building<'a> {
    files: &'a dyn Files,
    clock: &'a dyn Clock,
    deadline: Deadline,
    package: &'a Package,
    builder: &'a Path,
    temporary: &'a Path,
}

struct DeviceReport {
    device: String,
    hardware: String,
    version: String,
}

pub(crate) fn build(
    files: &dyn Files,
    clock: &dyn Clock,
    deadline: Deadline,
    package_folder: &Path,
    builder: &Path,
) -> Result<BuiltEngine, PackFault> {
    let package = Package::open(files, package_folder, Trust::Contents, deadline)?;
    let temporary = package_folder.join(ENGINES_FOLDER).join(BUILDING_FOLDER);
    files.erase(&temporary)?;
    files.write(&temporary.join(MARKER_FILE), &[])?;
    let building = Building { files, clock, deadline, package: &package, builder, temporary: &temporary };
    let outcome = attempt(&building);
    let erased = files.erase(&temporary);
    match outcome {
        Ok(built) => {
            erased?;
            Ok(built)
        }
        Err(fault) => {
            erased?;
            Err(fault)
        }
    }
}

fn attempt(building: &Building<'_>) -> Result<BuiltEngine, PackFault> {
    let package = building.package;
    let graph = package.files(PackageDevice::Gpu).graph;
    let temporary_engine = building.temporary.join(ENGINE_FILE);
    let arguments = arguments(&graph, &temporary_engine, package.formula());
    let program = building.builder.display().to_string();
    let output = run_builder(building, &arguments)?;
    let report = reported(&output, &program)?;
    require_engine(building.files, &temporary_engine)?;
    let engines = building.temporary.parent().unwrap_or(building.temporary);
    let folder = engines.join(folder_name(&report.device, &report.version));
    building.files.erase(&folder)?;
    let engine = folder.join(ENGINE_FILE);
    building.files.rename(&temporary_engine, &engine)?;
    let context = folder.join(ENGINE_CONTEXT_FILE);
    building.files.write(&context, &context_bytes(package, &report)?)?;
    Ok(BuiltEngine { folder, engine, context, device: report.device, version: report.version })
}

fn require_engine(files: &dyn Files, engine: &Path) -> Result<(), PackFault> {
    match files.length(engine) {
        Ok(length) if length > 0 => Ok(()),
        Ok(_) | Err(Failure::Missing(_)) => Err(PackFault::MissingEngine(engine.to_owned())),
        Err(other) => Err(PackFault::Unreadable(other)),
    }
}

fn arguments(graph: &Path, engine: &Path, formula: &Formula) -> Vec<OsString> {
    let Profile { smallest, optimal, largest } = profile(formula, Compiler::TensorRt);
    let shapes = |dimensions: Dimensions| dimensions.written(PACK_TOKENS_INPUT, PACK_MASK_INPUT);
    let listed = [
        format!("--onnx={}", graph.display()),
        String::from("--stronglyTyped"),
        format!("--builderOptimizationLevel={BUILDER_LEVEL}"),
        format!("--minShapes={}", shapes(smallest)),
        format!("--optShapes={}", shapes(optimal)),
        format!("--maxShapes={}", shapes(largest)),
        format!("--saveEngine={}", engine.display()),
        String::from("--skipInference"),
    ];
    listed.into_iter().map(OsString::from).collect()
}

fn run_builder(building: &Building<'_>, arguments: &[OsString]) -> Result<String, PackFault> {
    let program = building.builder.display().to_string();
    let consulting = Consulting { clock: building.clock, deadline: building.deadline, most: MOST_REPORTED };
    match consult(building.builder, arguments, &consulting) {
        Ok(Consulted { code: Some(0), output }) => Ok(String::from_utf8_lossy(&output).into_owned()),
        Ok(Consulted { code, .. }) => Err(PackFault::BuilderFailed { program, code }),
        Err(StartFault::Late) => Err(PackFault::BuilderLate(program)),
        Err(fault) => Err(PackFault::BuilderUnstarted { program, cause: fault.to_string() }),
    }
}

fn reported(output: &str, program: &str) -> Result<DeviceReport, PackFault> {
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
    PackFault::BuilderReport { program: program.to_owned(), missing: what.to_owned() }
}

fn folder_name(device: &str, version: &str) -> String {
    let mut slug = String::new();
    for letter in device.chars() {
        if letter.is_ascii_alphanumeric() {
            slug.push(letter.to_ascii_lowercase());
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let trimmed = slug.trim_end_matches('-');
    let base = if trimmed.is_empty() { "gpu" } else { trimmed };
    format!("{base}-{version}")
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
        output,
        engine: ENGINE_FILE.to_owned(),
        hardware: report.hardware.clone(),
        model,
    };
    Ok(context.encoded()?)
}
