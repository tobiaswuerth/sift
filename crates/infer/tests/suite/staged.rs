use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};

use sift_store::lock::Lock;
use sift_testkit::tiny::{TinyModel, write};
use tempfile::TempDir;

use crate::Tested;
use crate::rig::packed_open;
use crate::weights::{read, save};

const WIDTH: u32 = 16;
const STAGING: &str = ".staging";
const AT_ONCE: u32 = 16;

struct Bench {
    source: TempDir,
    shelf: TempDir,
}

impl Bench {
    fn with(kind: TinyModel) -> Result<Self, Box<dyn Error>> {
        let bench = Self { source: tempfile::tempdir()?, shelf: tempfile::tempdir()? };
        write(bench.source.path(), kind)?;
        Ok(bench)
    }

    fn pack(&self) -> Result<PathBuf, Box<dyn Error>> {
        let runtime = sift_testkit::runtime::shared()?;
        Ok(sift_infer::pack::pack(self.source.path(), self.shelf.path(), WIDTH, runtime)?.path)
    }

    fn refusal(&self) -> Result<String, Box<dyn Error>> {
        Ok(self.pack().err().ok_or("the model was packed")?.to_string())
    }

    fn staging(&self) -> PathBuf {
        self.shelf.path().join(STAGING)
    }

    fn scaled(&self, ending: &str, by: f32) -> Tested {
        let path = self.source.path().join("model.safetensors");
        let mut held = read(&path)?;
        for (_, tensor) in held.iter_mut().filter(|(name, _)| name.ends_with(ending)) {
            tensor.values.iter_mut().for_each(|value| *value *= by);
        }
        save(&path, &held, None)
    }
}

fn names(folder: &Path) -> Result<Vec<String>, Box<dyn Error>> {
    let mut names = Vec::new();
    for entry in fs::read_dir(folder)? {
        names.push(entry?.file_name().to_string_lossy().into_owned());
    }
    names.sort_unstable();
    Ok(names)
}

fn engine_beside(package: &Path) -> Result<PathBuf, Box<dyn Error>> {
    let folder = package.join("engines").join("a-gpu-10.16.1");
    fs::create_dir_all(&folder)?;
    let engine = folder.join("engine.plan");
    fs::write(&engine, b"half an hour of building")?;
    Ok(engine)
}

#[test]
fn packing_a_model_again_keeps_its_package_and_the_engine_built_for_it() -> Tested {
    let bench = Bench::with(TinyModel::ModernBert)?;
    let package = bench.pack()?;
    let engine = engine_beside(&package)?;
    let recipe = package.join("package.json");
    let earlier = fs::metadata(bench.source.path().join("config.json"))?.modified()?;
    fs::File::options().write(true).open(&recipe)?.set_modified(earlier)?;
    assert_eq!(bench.pack()?, package);
    assert_eq!(fs::metadata(&recipe)?.modified()?, earlier);
    assert_eq!(fs::read(&engine)?, b"half an hour of building");
    packed_open(&package)?;
    assert_eq!(names(&bench.staging())?, ["0.lock"]);
    Ok(())
}

#[test]
fn packing_over_a_damaged_package_makes_it_whole_and_keeps_the_engine_built_for_it() -> Tested {
    let bench = Bench::with(TinyModel::ModernBert)?;
    let package = bench.pack()?;
    let engine = engine_beside(&package)?;
    fs::write(package.join("graphs.gpu").join("weights.safetensors"), b"damaged")?;
    assert_eq!(bench.pack()?, package);
    packed_open(&package)?;
    fs::remove_file(package.join("package.json"))?;
    assert_eq!(bench.pack()?, package);
    packed_open(&package)?;
    assert_eq!(fs::read(&engine)?, b"half an hour of building");
    Ok(())
}

#[test]
fn an_empty_folder_where_the_package_belongs_is_filled() -> Tested {
    let bench = Bench::with(TinyModel::ModernBert)?;
    let package = bench.pack()?;
    fs::remove_dir_all(&package)?;
    fs::create_dir(&package)?;
    assert_eq!(bench.pack()?, package);
    packed_open(&package)?;
    assert_eq!(names(&bench.staging())?, ["0.lock"]);
    Ok(())
}

#[test]
fn what_a_killed_run_left_is_cleared_by_the_next() -> Tested {
    let bench = Bench::with(TinyModel::ModernBert)?;
    let left = bench.staging().join("0");
    fs::create_dir_all(left.join("0".repeat(64)).join("graphs.cpu"))?;
    fs::write(left.join("0".repeat(64)).join("tokenizer.json"), b"cut o")?;
    fs::write(left.join("0".repeat(64)).join("graphs.cpu").join("model.onnx"), b"cut o")?;
    packed_open(&bench.pack()?)?;
    assert_eq!(names(&bench.staging())?, ["0.lock"]);
    Ok(())
}

#[test]
fn a_run_beside_another_leaves_the_files_of_the_other_alone() -> Tested {
    let bench = Bench::with(TinyModel::ModernBert)?;
    let _other = Lock::file(&bench.staging().join("0.lock"))?;
    let held = bench.staging().join("0").join("held");
    fs::create_dir_all(bench.staging().join("0"))?;
    fs::write(&held, b"of the other run")?;
    packed_open(&bench.pack()?)?;
    assert_eq!(fs::read(&held)?, b"of the other run");
    assert_eq!(names(&bench.staging())?, ["0", "0.lock", "1.lock"]);
    Ok(())
}

#[test]
fn more_runs_at_once_than_there_are_places_are_refused() -> Tested {
    let bench = Bench::with(TinyModel::ModernBert)?;
    let hold = |place| Lock::file(&bench.staging().join(format!("{place}.lock")));
    let last = hold(AT_ONCE.saturating_sub(1))?;
    let others = (0..AT_ONCE.saturating_sub(1)).map(hold).collect::<Result<Vec<Lock>, _>>()?;
    let staging = bench.staging();
    let wanted = format!("16 other runs write under {} already: wait until one has ended", staging.display());
    assert_eq!(bench.refusal()?, wanted);
    drop(last);
    packed_open(&bench.pack()?)?;
    drop(others);
    Ok(())
}

#[test]
fn a_run_that_fails_leaves_neither_a_package_nor_its_stage() -> Tested {
    let bench = Bench::with(TinyModel::ModernBert)?;
    bench.scaled("tok_embeddings.weight", f32::INFINITY)?;
    let said = bench.refusal()?;
    assert!(said.contains("holds a value that is no finite number"), "{said}");
    assert_eq!(names(bench.shelf.path())?, [STAGING]);
    assert_eq!(names(&bench.staging())?, ["0.lock"]);
    Ok(())
}

#[test]
fn a_model_whose_sixteen_bit_graph_answers_otherwise_is_refused_and_not_installed() -> Tested {
    let bench = Bench::with(TinyModel::ModernBert)?;
    bench.scaled("attn.Wqkv.weight", 200.0)?;
    let said = bench.refusal()?;
    assert!(said.starts_with("the 16-bit graph does not answer like the 32-bit one, so the model"), "{said}");
    assert_eq!(names(bench.shelf.path())?, [STAGING]);
    assert_eq!(names(&bench.staging())?, ["0.lock"]);
    Ok(())
}
