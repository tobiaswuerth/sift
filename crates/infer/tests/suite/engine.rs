use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::Deadline;
use sift_model::context::ContextModel;
use sift_model::onnx::{Dimension, Element, ValueInfo};
use sift_model::package::{Device as PackageDevice, Package};
use sift_store::disk::{Disk, SystemClock};
use sift_store::failure::Failure;
use sift_store::files::{Draft, Files, Space};
use sift_testkit::tiny::{Pooled, TinyModel};

use crate::Tested;
use crate::rig::{OPEN_WAIT, packed};

const QWEN: TinyModel = TinyModel::Qwen3;
const LAST: Pooled = Pooled::Last;
const WAIT: Duration = Duration::from_millis(120);
const ENGINE_FILE: &str = "engine.plan";
const CONTEXT_FILE: &str = "context.onnx";
const FAKE: &str = r#"
use std::fs;
use std::thread;
use std::time::Duration;
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let exe = std::env::current_exe().expect("an exe");
    let folder = exe.parent().expect("a folder");
    let mode = fs::read_to_string(folder.join("mode.txt")).unwrap_or_default();
    fs::write(folder.join("args.txt"), args.join("\n")).expect("args");
    match mode.trim() {
        "slow" => loop { thread::sleep(Duration::from_millis(50)); },
        "fail" => std::process::exit(7),
        "no-engine" => {
            println!("&&&& RUNNING TensorRT.trtexec [TensorRT v101601] [b11] # fake");
            println!("Selected Device: NVIDIA GeForce RTX 4090");
            println!("Compute Capability: 8.9");
        }
        "no-device" => {
            println!("&&&& RUNNING TensorRT.trtexec [TensorRT v101601] [b11] # fake");
            println!("Compute Capability: 8.9");
            write_engine(&args);
        }
        "no-capability" => {
            println!("&&&& RUNNING TensorRT.trtexec [TensorRT v101601] [b11] # fake");
            println!("Selected Device: NVIDIA GeForce RTX 4090");
        }
        "no-banner" => {
            println!("Selected Device: NVIDIA GeForce RTX 4090");
            println!("Compute Capability: 8.9");
            write_engine(&args);
        }
        "unclosed-banner" => {
            println!("[TensorRT v101601");
            println!("Selected Device: NVIDIA GeForce RTX 4090");
            println!("Compute Capability: 8.9");
            write_engine(&args);
        }
        "bad-banner" => {
            println!("[TensorRT v10160X]");
            println!("Selected Device: NVIDIA GeForce RTX 4090");
            println!("Compute Capability: 8.9");
            write_engine(&args);
        }
        "odd-device" => {
            println!("&&&& RUNNING TensorRT.trtexec [TensorRT v101601] [b11] # fake");
            println!("Selected Device: ---((NVIDIA))!!  GeForce---RTX   4090  ---");
            println!("Compute Capability: 8.9");
            write_engine(&args);
        }
        _ => {
            println!("&&&& RUNNING TensorRT.trtexec [TensorRT v101601] [b11] # fake");
            println!("[TRT] [I] === Device Information ===");
            println!("[TRT] [I] Selected Device: NVIDIA GeForce RTX 4090");
            println!("[TRT] [I] Compute Capability: 8.9");
            write_engine(&args);
        }
    }
}
fn write_engine(args: &[String]) {
    let engine = args.iter().find_map(|arg| arg.strip_prefix("--saveEngine=")).expect("saveEngine");
    fs::write(engine, b"engine bytes").expect("engine");
}
"#;

fn compile(root: &Path, mode: &str) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let source = root.join("builder.rs");
    std::fs::write(&source, FAKE)?;
    let exe = root.join(format!("builder{}", std::env::consts::EXE_SUFFIX));
    let output = Command::new("rustc").arg(&source).arg("-o").arg(&exe).output()?;
    if !output.status.success() {
        return Err(format!("rustc failed: {}", String::from_utf8_lossy(&output.stderr)).into());
    }
    change_mode(root, mode)?;
    Ok(exe)
}

fn change_mode(root: &Path, mode: &str) -> Tested {
    std::fs::write(root.join("mode.txt"), mode)?;
    Ok(())
}

fn folder_of(package: &Package, cache: &crate::rig::Packed) -> PathBuf {
    cache.output.path().join(package.name().to_string())
}

fn expected_context(package: &Package) -> Vec<u8> {
    let formula = package.formula();
    let inputs = formula
        .inputs
        .iter()
        .map(|name| ValueInfo {
            name: name.clone(),
            element: Element::Int64,
            shape: vec![Dimension::Named(String::from("batch")), Dimension::Named(String::from("sequence"))],
        })
        .collect();
    let output = ValueInfo {
        name: formula.output.clone(),
        element: Element::Float,
        shape: vec![Dimension::Named(String::from("batch")), Dimension::Fixed(u64::from(formula.width))],
    };
    ContextModel {
        name: String::from("sift"),
        inputs,
        output,
        engine: String::from(ENGINE_FILE),
        hardware: String::from("89"),
        model: String::from("model.onnx"),
    }
    .encoded()
}

fn expected_arguments(folder: &Path, package: &Package) -> Vec<String> {
    let formula = package.formula();
    let most = formula.most_tokens;
    let smallest = most.min(8);
    let (rows, optimal_rows, optimal) = match formula.kind {
        sift_model::formula::Purpose::Ranking => (100, 20, most.min(384).max(smallest)),
        sift_model::formula::Purpose::Embedding => (64, 64, most.min(256).max(smallest)),
    };
    let graph = package.files(PackageDevice::Gpu).graph;
    let engine = folder.join("engines").join(".building").join(ENGINE_FILE);
    vec![
        format!("--onnx={}", graph.display()),
        String::from("--stronglyTyped"),
        String::from("--builderOptimizationLevel=3"),
        format!("--minShapes=input_ids:1x{smallest},attention_mask:1x{smallest}"),
        format!("--optShapes=input_ids:{optimal_rows}x{optimal},attention_mask:{optimal_rows}x{optimal}"),
        format!("--maxShapes=input_ids:{rows}x{most},attention_mask:{rows}x{most}"),
        format!("--saveEngine={}", engine.display()),
        String::from("--skipInference"),
    ]
}

#[test]
fn the_engine_command_builds_under_the_gpu_and_version_folder_and_writes_the_context() -> Tested {
    let cache = packed(QWEN, LAST)?;
    let folder = folder_of(&cache.package, &cache);
    let tools = tempfile::tempdir()?;
    let builder = compile(tools.path(), "ok")?;
    let ran = Command::new(env!("CARGO_BIN_EXE_sift-model"))
        .arg("engine")
        .arg("--package")
        .arg(&folder)
        .arg("--builder")
        .arg(&builder)
        .output()?;
    assert_eq!(ran.status.code(), Some(0), "{}", String::from_utf8_lossy(&ran.stderr));
    assert_eq!(String::from_utf8_lossy(&ran.stderr), "");
    let expected = folder.join("engines").join("nvidia-geforce-rtx-4090-10.16.1");
    assert_eq!(String::from_utf8_lossy(&ran.stdout), format!("{}\n", expected.display()));
    assert_eq!(std::fs::read(expected.join(ENGINE_FILE))?, b"engine bytes");
    assert_eq!(std::fs::read(expected.join(CONTEXT_FILE))?, expected_context(&cache.package));
    let args = std::fs::read_to_string(tools.path().join("args.txt"))?;
    let lines: Vec<String> = args.split('\n').map(str::to_owned).collect();
    assert_eq!(lines, expected_arguments(&folder, &cache.package));
    Ok(())
}

#[test]
fn the_engine_command_builds_a_ranking_package_for_up_to_100_pairs() -> Tested {
    let cache = packed(TinyModel::Ranker, Pooled::Mean)?;
    let folder = folder_of(&cache.package, &cache);
    let tools = tempfile::tempdir()?;
    let builder = compile(tools.path(), "ok")?;
    let ran = Command::new(env!("CARGO_BIN_EXE_sift-model"))
        .arg("engine")
        .arg("--package")
        .arg(&folder)
        .arg("--builder")
        .arg(&builder)
        .output()?;
    assert_eq!(ran.status.code(), Some(0), "{}", String::from_utf8_lossy(&ran.stderr));
    let args = std::fs::read_to_string(tools.path().join("args.txt"))?;
    let lines: Vec<String> = args.split('\n').map(str::to_owned).collect();
    assert_eq!(lines, expected_arguments(&folder, &cache.package));
    Ok(())
}

#[test]
fn a_slow_builder_is_ended_at_the_deadline_and_leaves_no_building_folder() -> Tested {
    let cache = packed(QWEN, LAST)?;
    let folder = folder_of(&cache.package, &cache);
    let tools = tempfile::tempdir()?;
    let builder = compile(tools.path(), "slow")?;
    let clock: Arc<SystemClock> = Arc::new(SystemClock::default());
    let files = Disk::from(Arc::clone(&clock));
    let deadline = Deadline::within(clock.as_ref(), WAIT);
    let said = sift_infer::pack::build_engine(&files, clock.as_ref(), deadline, &folder, &builder)
        .err()
        .map(|fault| fault.to_string());
    let expected = format!("the builder `{}` did not finish within its deadline: it was ended", builder.display());
    assert_eq!(said.as_deref(), Some(expected.as_str()));
    assert!(!folder.join("engines").join(".building").exists());
    Ok(())
}

#[test]
fn a_failing_silent_or_unreporting_builder_is_refused_with_its_reason() -> Tested {
    let cache = packed(QWEN, LAST)?;
    let folder = folder_of(&cache.package, &cache);
    let tools = tempfile::tempdir()?;
    let builder = compile(tools.path(), "fail")?;
    let failed = sift_infer::pack::engine(&folder, &builder).err().map(|fault| fault.to_string());
    let expected_failed = format!("the builder `{}` failed with exit code 7", builder.display());
    assert_eq!(failed.as_deref(), Some(expected_failed.as_str()));
    change_mode(tools.path(), "no-engine")?;
    let silent = sift_infer::pack::engine(&folder, &builder).err().map(|fault| fault.to_string());
    let Some(silent) = silent else { return Err("a builder without an engine was accepted".into()) };
    assert!(silent.starts_with("the builder wrote no engine file at "), "{silent}");
    change_mode(tools.path(), "no-device")?;
    let unreported = sift_infer::pack::engine(&folder, &builder).err().map(|fault| fault.to_string());
    let wanted = format!("the builder `{}` did not report the GPU name", builder.display());
    assert_eq!(unreported.as_deref(), Some(wanted.as_str()));
    let missing = sift_infer::pack::engine(&folder, Path::new("no-such-builder")).err().map(|fault| fault.to_string());
    assert!(
        missing.as_deref().is_some_and(|said| said.starts_with("the builder `no-such-builder` could not run: ")),
        "{missing:?}"
    );
    Ok(())
}

struct FaultyLength<'a> {
    inner: &'a Disk,
}

impl Space for FaultyLength<'_> {}

impl Files for FaultyLength<'_> {
    fn length(&self, path: &Path) -> Result<u64, Failure> {
        if path.file_name().is_some_and(|name| name == ENGINE_FILE) {
            return Err(Failure::Denied(path.to_owned()));
        }
        self.inner.length(path)
    }

    fn create(&self, path: &Path) -> Result<Box<dyn Draft>, Failure> {
        self.inner.create(path)
    }

    fn read(&self, path: &Path, from: u64, length: u64, deadline: Deadline) -> Result<Vec<u8>, Failure> {
        self.inner.read(path, from, length, deadline)
    }

    fn rename(&self, from: &Path, to: &Path) -> Result<(), Failure> {
        self.inner.rename(from, to)
    }

    fn link(&self, from: &Path, to: &Path) -> Result<(), Failure> {
        self.inner.link(from, to)
    }

    fn remove(&self, path: &Path) -> Result<(), Failure> {
        self.inner.remove(path)
    }

    fn list(&self, folder: &Path) -> Result<Vec<String>, Failure> {
        self.inner.list(folder)
    }

    fn settle(&self, folder: &Path) -> Result<(), Failure> {
        self.inner.settle(folder)
    }

    fn erase(&self, folder: &Path) -> Result<(), Failure> {
        self.inner.erase(folder)
    }
}

#[test]
fn a_builder_that_omits_capability_or_version_or_names_an_odd_device_is_handled() -> Tested {
    let cache = packed(QWEN, LAST)?;
    let folder = folder_of(&cache.package, &cache);
    let tools = tempfile::tempdir()?;
    let builder = compile(tools.path(), "ok")?;
    for mode in ["no-capability", "no-banner", "unclosed-banner", "bad-banner"] {
        change_mode(tools.path(), mode)?;
        let said = sift_infer::pack::engine(&folder, &builder).err().map(|fault| fault.to_string());
        let expected = if mode == "no-capability" {
            format!("the builder `{}` did not report the compute capability", builder.display())
        } else {
            format!("the builder `{}` did not report its TensorRT version", builder.display())
        };
        assert_eq!(said.as_deref(), Some(expected.as_str()), "{mode}");
    }
    change_mode(tools.path(), "odd-device")?;
    let built = sift_infer::pack::engine(&folder, &builder)?;
    assert_eq!(built.folder, folder.join("engines").join("nvidia-geforce-rtx-4090-10.16.1"));
    assert_eq!(built.device, "---((NVIDIA))!!  GeForce---RTX   4090  ---");
    assert_eq!(built.version, "10.16.1");
    Ok(())
}

#[test]
fn a_denied_length_of_the_builder_engine_is_unreadable() -> Tested {
    let cache = packed(QWEN, LAST)?;
    let folder = folder_of(&cache.package, &cache);
    let tools = tempfile::tempdir()?;
    let builder = compile(tools.path(), "ok")?;
    let clock: Arc<SystemClock> = Arc::new(SystemClock::default());
    let files = Disk::from(Arc::clone(&clock));
    let deadline = Deadline::within(clock.as_ref(), OPEN_WAIT);
    let faulty = FaultyLength { inner: &files };
    let said = sift_infer::pack::build_engine(&faulty, clock.as_ref(), deadline, &folder, &builder)
        .err()
        .map(|fault| fault.to_string());
    let engine = folder.join("engines").join(".building").join(ENGINE_FILE);
    let expected = sift_infer::pack::PackFault::Unreadable(Failure::Denied(engine)).to_string();
    assert_eq!(said.as_deref(), Some(expected.as_str()));
    assert!(!folder.join("engines").join(".building").exists());
    Ok(())
}
