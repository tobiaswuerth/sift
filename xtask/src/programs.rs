use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};

use crate::waits::BUILD;
use crate::{children, turns};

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

pub fn handed(root: &Path, target: Option<&OsStr>) -> io::Result<Vec<Handed>> {
    let folder = root.join(target.unwrap_or_else(|| OsStr::new("target")));
    COMPANIONS.iter().map(|program| built(root, &folder, program)).collect()
}

fn built(root: &Path, folder: &Path, program: &Program) -> io::Result<Handed> {
    let mut build = children::program("cargo");
    build
        .current_dir(root)
        .args(["build", "--locked", "--package", program.package, "--bin", program.binary, "--target-dir"])
        .arg(folder);
    if !turns::ended(root, &mut build, BUILD)?.success() {
        let said = format!("{} cannot be built, and the tests under mutation start it", program.binary);
        return Err(io::Error::other(said));
    }
    let name = format!("{}{}", program.binary, std::env::consts::EXE_SUFFIX);
    Ok(Handed { name: program.named, path: folder.join("debug").join(name) })
}
