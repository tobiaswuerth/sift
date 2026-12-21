use std::ffi::OsString;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_model::formula::{Formula, Purpose};
use sift_model::onnx::{ContextModel, Dimension, Element, ValueInfo};
use sift_model::package::{Device as PackageDevice, Package, Trust};
use sift_sched::pool::{Alongside, Lost, alongside};
use sift_start::StartFault;
use sift_store::failure::Failure;
use sift_store::files::Files;

use crate::pack::PackFault;
use crate::pack::graph::{PACK_GRAPH_NAME, PACK_MASK_INPUT, PACK_TOKENS_INPUT};

pub(crate) const ENGINES_FOLDER: &str = "engines";
const BUILDING_FOLDER: &str = ".building";
const MARKER_FILE: &str = ".marker";
const ENGINE_FILE: &str = "engine.plan";
const ENGINE_CONTEXT_FILE: &str = "context.onnx";
const POLL_NAP: Duration = Duration::from_millis(20);
const BUILDER_STOP_NAP: Duration = Duration::from_millis(10);
const BUILDER_STOP_TRIES: usize = 500;
const SMALLEST_ROWS: u32 = 1;
const ENGINE_MOST_ROWS: u32 = 64;
const RANKING_OPT_ROWS: u32 = 20;
const RANKING_OPTIMAL_TOKENS: u32 = 384;
const SMALLEST_TOKENS: u32 = 8;
const OPTIMAL_TOKENS: u32 = 256;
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
    let output = run_builder(building.builder, &arguments, building.clock, building.deadline)?;
    let report = reported(&output, &program)?;
    require_engine(building.files, &temporary_engine)?;
    let engines = building.temporary.parent().unwrap_or(building.temporary);
    let folder = engines.join(folder_name(&report.device, &report.version));
    building.files.erase(&folder)?;
    let engine = folder.join(ENGINE_FILE);
    building.files.rename(&temporary_engine, &engine)?;
    let context = folder.join(ENGINE_CONTEXT_FILE);
    building.files.write(&context, &context_bytes(package, &report))?;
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
    let most = formula.most_tokens;
    let smallest = most.min(SMALLEST_TOKENS);
    let (rows, optimal_rows, optimal) = match formula.kind {
        Purpose::Ranking => (formula.most_rows(), RANKING_OPT_ROWS, most.min(RANKING_OPTIMAL_TOKENS).max(smallest)),
        Purpose::Embedding => (formula.most_rows(), ENGINE_MOST_ROWS, most.min(OPTIMAL_TOKENS).max(smallest)),
    };
    let shapes =
        |count: u32, tokens: u32| format!("{PACK_TOKENS_INPUT}:{count}x{tokens},{PACK_MASK_INPUT}:{count}x{tokens}");
    let listed = [
        format!("--onnx={}", graph.display()),
        String::from("--stronglyTyped"),
        format!("--builderOptimizationLevel={BUILDER_LEVEL}"),
        format!("--minShapes={}", shapes(SMALLEST_ROWS, smallest)),
        format!("--optShapes={}", shapes(optimal_rows, optimal)),
        format!("--maxShapes={}", shapes(rows, most)),
        format!("--saveEngine={}", engine.display()),
        String::from("--skipInference"),
    ];
    listed.into_iter().map(OsString::from).collect()
}

fn run_builder(
    program: &Path,
    arguments: &[OsString],
    clock: &dyn Clock,
    deadline: Deadline,
) -> Result<String, PackFault> {
    let named = program.display().to_string();
    let mut child = rejected(sift_start::spawn(program, arguments, None), &named)?;
    let stdout = child.stdout.take().ok_or_else(|| unstarted(&named, String::from("no output pipe")))?;
    let waiting = named.clone();
    let Alongside { jobs, main: outcome } =
        alongside(vec![move || read_output(stdout)], move || -> Result<Option<i32>, PackFault> {
            loop {
                let waited = child.try_wait().map_err(|error| unstarted(&waiting, error.to_string()))?;
                if let Some(status) = waited {
                    return Ok(status.code());
                }
                if deadline.passed(clock) {
                    child.kill().unwrap_or_default();
                    stop_wait(|| child.try_wait().is_ok_and(|done| done.is_some()), clock);
                    return Err(PackFault::BuilderLate(waiting));
                }
                clock.rest(POLL_NAP);
            }
        });
    let status = outcome?;
    let bytes = gathered_output(jobs, &named)?;
    require_success(status, named)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn gathered_output(jobs: Vec<Result<std::io::Result<Vec<u8>>, Lost>>, program: &str) -> Result<Vec<u8>, PackFault> {
    let read = jobs.into_iter().next().ok_or_else(|| unstarted(program, String::from("no reader")))?;
    let bytes = read.map_err(|lost| unstarted(program, lost.to_string()))?;
    bytes.map_err(|error| unstarted(program, error.to_string()))
}

fn require_success(status: Option<i32>, program: String) -> Result<(), PackFault> {
    if status == Some(0) { Ok(()) } else { Err(PackFault::BuilderFailed { program, code: status }) }
}

fn rejected<T>(result: Result<T, StartFault>, program: &str) -> Result<T, PackFault> {
    result.map_err(|error| unstarted(program, error.to_string()))
}

fn unstarted(program: &str, cause: String) -> PackFault {
    PackFault::BuilderUnstarted { program: program.to_owned(), cause }
}

fn stop_wait(mut ended: impl FnMut() -> bool, clock: &dyn Clock) {
    for _ in 0..BUILDER_STOP_TRIES {
        if ended() {
            return;
        }
        clock.rest(BUILDER_STOP_NAP);
    }
}

fn read_output(mut from: impl Read) -> std::io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    from.read_to_end(&mut bytes)?;
    Ok(bytes)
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

fn context_bytes(package: &Package, report: &DeviceReport) -> Vec<u8> {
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
    ContextModel {
        name: PACK_GRAPH_NAME.to_owned(),
        inputs,
        output,
        engine: ENGINE_FILE.to_owned(),
        hardware: report.hardware.clone(),
        model,
    }
    .encoded()
}
