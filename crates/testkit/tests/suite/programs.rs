use std::fs;
use std::path::{Path, PathBuf};

use sift_testkit::programs::{CONVERT_WORKER, MODEL_WORKER};
use tempfile::tempdir;

type Tested = Result<(), Box<dyn std::error::Error>>;

fn file(name: &str) -> String {
    format!("{name}{}", std::env::consts::EXE_SUFFIX)
}

fn put(folder: &Path, name: &str) -> std::io::Result<PathBuf> {
    fs::create_dir_all(folder)?;
    let path = folder.join(file(name));
    fs::write(&path, b"a program")?;
    Ok(path)
}

#[test]
fn a_program_the_gate_names_is_taken_before_the_one_beside_the_tests() -> Tested {
    let folder = tempdir()?;
    let tests = folder.path().join("target/debug/build/one/0123/out").join(file("suite"));
    let named = put(&folder.path().join("elsewhere"), "sift-model")?;
    let beside = put(&folder.path().join("target/debug"), "sift-model")?;
    assert_eq!(MODEL_WORKER.located(Some(&named), &tests)?, named);
    assert_eq!(MODEL_WORKER.located(None, &tests)?, beside);
    assert_eq!(MODEL_WORKER.located(Some(&folder.path().join("gone")), &tests)?, beside);
    Ok(())
}

#[test]
fn a_program_that_lies_nowhere_near_says_which_command_builds_it() -> Tested {
    let folder = tempdir()?;
    put(&folder.path().join("target/debug"), "sift-model")?;
    let tests = folder.path().join("target/debug/build/one/0123/out").join(file("suite"));
    let other = CONVERT_WORKER.located(None, &tests).err().map(|unbuilt| unbuilt.to_string());
    let convert = "sift-convert is not built: run `cargo build --locked -p sift-convert --bin sift-convert`, or name \
                   the program by SIFT_TEST_CONVERT";
    assert_eq!(other.as_deref(), Some(convert));
    let far = folder.path().join("target/debug/one/two/three/four/five/six").join(file("suite"));
    let distant = MODEL_WORKER.located(None, &far).err().map(|unbuilt| unbuilt.to_string());
    let model = "sift-model is not built: run `cargo build --locked -p sift-infer --bin sift-model`, or name the \
                 program by SIFT_TEST_MODEL";
    assert_eq!(distant.as_deref(), Some(model));
    Ok(())
}
