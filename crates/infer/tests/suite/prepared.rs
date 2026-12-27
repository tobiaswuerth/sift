use std::fs;
use std::path::Path;
use std::process::Command;

use sift_start::SEARCH_PATH;
use sift_testkit::tiny::TinyModel;

use crate::Tested;
use crate::binary::{hello, ran};
use crate::graph;
use crate::rig::{model, model_folder, runtime_folder};

#[cfg(windows)]
const PLUGIN: &str = "onnxruntime_providers_nv_tensorrt_rtx.dll";
#[cfg(unix)]
const PLUGIN: &str = "libonnxruntime_providers_nv_tensorrt_rtx.so";

#[test]
fn a_worker_says_why_what_the_rtx_provider_had_prepared_is_prepared_anew() -> Tested {
    let (folder, package, _loaded) = model(TinyModel::Qwen3)?;
    let (path, libraries) = (model_folder(&folder, &package), tempfile::tempdir()?);
    let prepared = path.join("engines").join("rtx");
    fs::create_dir_all(&prepared)?;
    fs::write(prepared.join("context.onnx"), graph::pooled()?)?;
    fs::write(libraries.path().join(PLUGIN), b"no library")?;
    let mut command = Command::new(env!("CARGO_BIN_EXE_sift-model"));
    command.arg("--runtime").arg(runtime_folder()?).arg("--package").arg(&path);
    command.args(["--device", "rtx", "--libraries"]).arg(libraries.path()).env(SEARCH_PATH, libraries.path());
    let ran = ran(command, &[hello("")])?;
    let kept = Path::new("rtx").join("context.onnx");
    let passed = format!("sift-model: an engine was passed over: {}: the runtime failed: ", kept.display());
    let told: Vec<&str> = ran.errors.lines().filter(|line| line.starts_with("sift-model: ")).collect();
    let [first, last] = told.as_slice() else { return Err(ran.errors.into()) };
    assert!(first.starts_with(&passed), "{first}");
    assert!(last.starts_with("sift-model: the runtime failed: "), "{last}");
    assert_eq!((ran.code, prepared.exists()), (Some(1), false));
    Ok(())
}
