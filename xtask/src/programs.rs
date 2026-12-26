use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use crate::children;

struct Program {
    package: &'static str,
    binary: &'static str,
    named: &'static str,
}

const COMPANIONS: [Program; 2] = [
    Program { package: "sift-infer", binary: "sift-model", named: "SIFT_TEST_MODEL" },
    Program { package: "sift-convert", binary: "sift-convert", named: "SIFT_TEST_CONVERT" },
];

#[derive(Debug, PartialEq, Eq)]
pub struct Handed {
    pub name: &'static str,
    pub path: PathBuf,
}

#[must_use]
pub fn handed(root: &Path, target: Option<&OsStr>) -> Vec<Handed> {
    let found =
        COMPANIONS.iter().map(|program| built(root, target, program).map(|path| Handed { name: program.named, path }));
    found.flatten().collect()
}

fn built(root: &Path, target: Option<&OsStr>, program: &Program) -> Option<PathBuf> {
    let base = root.join(target.unwrap_or_else(|| OsStr::new("target")));
    let path = base.join("debug").join(format!("{}{}", program.binary, std::env::consts::EXE_SUFFIX));
    if !path.is_file() {
        let status = children::program("cargo")
            .current_dir(root)
            .args(["build", "--locked", "--package", program.package, "--bin", program.binary, "--target-dir"])
            .arg(&base)
            .status()
            .ok()?;
        if !status.success() {
            return None;
        }
    }
    path.is_file().then_some(path)
}
