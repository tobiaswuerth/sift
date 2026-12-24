use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use sift_core::time::Deadline;
use sift_infer::pack::{PackRequest, build_package};
use sift_store::clock::SystemClock;
use sift_store::disk::Disk;
use sift_store::lock::Lock;
use sift_testkit::tiny::{TinyModel, write};
use tempfile::TempDir;

use crate::Tested;
use crate::faulty::{Faulty, Step};
use crate::rig::{OPEN_WAIT, packed_open};
use crate::weights::{read, save};

const WIDTH: u32 = 16;
const STAGING: &str = ".staging";
const AT_ONCE: u32 = 16;

struct Bench {
    source: TempDir,
    shelf: TempDir,
    width: u32,
}

impl Bench {
    fn with(kind: TinyModel) -> Result<Self, Box<dyn Error>> {
        let width = if matches!(kind, TinyModel::Ranker) { 1 } else { WIDTH };
        let bench = Self { source: tempfile::tempdir()?, shelf: tempfile::tempdir()?, width };
        write(bench.source.path(), kind)?;
        Ok(bench)
    }

    fn pack(&self) -> Result<PathBuf, Box<dyn Error>> {
        let runtime = sift_testkit::runtime::shared()?;
        Ok(sift_infer::pack::pack(self.source.path(), self.shelf.path(), self.width, runtime)?.path)
    }

    fn refusal(&self) -> Result<String, Box<dyn Error>> {
        Ok(self.pack().err().ok_or("the model was packed")?.to_string())
    }

    fn packed_where(&self, refused: Step) -> Result<Result<PathBuf, String>, Box<dyn Error>> {
        let clock = Arc::new(SystemClock::default());
        let disk = Disk::from(Arc::<SystemClock>::clone(&clock));
        let files = Faulty { inner: &disk, refused };
        let runtime = sift_testkit::runtime::shared()?;
        let request = PackRequest { from: self.source.path(), to: self.shelf.path(), width: self.width, runtime };
        let packed = build_package(&files, Deadline::within(clock.as_ref(), OPEN_WAIT), &request);
        Ok(packed.map(|packed| packed.path).map_err(|fault| fault.to_string()))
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
    for file in ["tokenizer.json", "reference.bin", "package.json"] {
        fs::write(package.join(file), b"damaged")?;
    }
    for graphs in ["graphs.cpu", "graphs.gpu"] {
        fs::write(package.join(graphs).join("model.onnx"), b"damaged")?;
        fs::write(package.join(graphs).join("weights.safetensors"), b"damaged")?;
    }
    assert_eq!(bench.pack()?, package);
    packed_open(&package)?;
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
    for (kind, weight, by, how) in [
        (TinyModel::ModernBert, "attn.Wqkv.weight", 200.0, "the reference check found cosine "),
        (TinyModel::ModernBert, "mlp.Wi.weight", 60_000.0, "the graph answered a value that is not a number)"),
        (TinyModel::Ranker, "classifier.weight", 2_000.0, "the reference check found a score "),
    ] {
        let bench = Bench::with(kind)?;
        bench.scaled(weight, by)?;
        let said = bench.refusal()?;
        let otherwise = "the 16-bit graph does not answer like the 32-bit one, so the model would answer otherwise on";
        assert!(said.starts_with(&format!("{otherwise} a GPU ({how}")), "{said}");
        assert_eq!(names(bench.shelf.path())?, [STAGING]);
        assert_eq!(names(&bench.staging())?, ["0.lock"]);
    }
    Ok(())
}

#[test]
fn a_package_that_cannot_be_put_in_place_in_one_step_leaves_none_there() -> Tested {
    let bench = Bench::with(TinyModel::ModernBert)?;
    let said = bench.packed_where(Step::Install)?.err().ok_or("the package was put in place")?;
    assert!(said.contains(&bench.shelf.path().display().to_string()), "{said}");
    assert_eq!(names(bench.shelf.path())?, [STAGING]);
    assert_eq!(names(&bench.staging())?, ["0.lock"]);
    Ok(())
}

#[test]
fn an_empty_folder_that_another_program_keeps_where_the_package_belongs_is_filled() -> Tested {
    let bench = Bench::with(TinyModel::ModernBert)?;
    let package = bench.pack()?;
    fs::remove_dir_all(&package)?;
    fs::create_dir(&package)?;
    assert_eq!(bench.packed_where(Step::Install)?, Ok(package.clone()));
    packed_open(&package)?;
    assert_eq!(names(&bench.staging())?, ["0.lock"]);
    Ok(())
}

#[test]
fn a_package_that_cannot_be_compared_with_the_new_one_is_left_as_it_is() -> Tested {
    let bench = Bench::with(TinyModel::ModernBert)?;
    let package = bench.pack()?;
    let tokenizer = package.join("tokenizer.json");
    fs::write(&tokenizer, b"in use")?;
    let said = bench.packed_where(Step::Compare)?.err().ok_or("the package was replaced")?;
    assert!(said.contains("package.json"), "{said}");
    assert_eq!(fs::read(&tokenizer)?, b"in use");
    Ok(())
}

#[test]
fn a_sixteen_bit_graph_that_cannot_be_run_is_told_as_that_and_not_as_one_that_answers_otherwise() -> Tested {
    let bench = Bench::with(TinyModel::ModernBert)?;
    let said = bench.packed_where(Step::Halved)?.err().ok_or("the model was packed")?;
    assert!(said.starts_with("the runtime failed: "), "{said}");
    assert_eq!(names(bench.shelf.path())?, [STAGING]);
    Ok(())
}

#[test]
fn a_leftover_that_cannot_be_cleared_is_passed_over_and_one_of_this_run_does_not_fail_it() -> Tested {
    let bench = Bench::with(TinyModel::ModernBert)?;
    fs::create_dir_all(bench.staging().join("0"))?;
    let package = bench.packed_where(Step::Erase)??;
    packed_open(&package)?;
    assert_eq!(names(&bench.staging())?, ["0", "0.lock", "1", "1.lock"]);
    Ok(())
}

#[test]
fn a_run_that_can_clear_no_place_says_which_one_is_in_the_way() -> Tested {
    let bench = Bench::with(TinyModel::ModernBert)?;
    for place in 0..AT_ONCE {
        fs::create_dir_all(bench.staging().join(place.to_string()))?;
    }
    let said = bench.packed_where(Step::Erase)?.err().ok_or("the model was packed")?;
    assert!(said.contains(&bench.staging().join("0").display().to_string()), "{said}");
    Ok(())
}
