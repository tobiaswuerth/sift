use std::env::consts::{DLL_PREFIX, DLL_SUFFIX};
use std::process::Command;

use xtask::package::{Standard, host, library_file, standard};
use xtask::packaged::Packing;
use xtask::processes::Run;
use xtask::steps::{Check, PARCEL, STEPS, Step};

use crate::package::{SECOND_FAILS, Workshop, parcel};
use crate::{Tested, fail, failure, heard};

const FOLDER: &str = if cfg!(windows) { "target/package" } else { "target/package-unix" };

fn words(run: &Run) -> String {
    format!("{} {}", run.program, run.arguments.join(" "))
}

#[test]
fn the_parcel_of_the_gate_installs_the_three_programs_and_surveys_their_crates() {
    let installs: Vec<String> = PARCEL.installs.iter().map(words).collect();
    let into = |path: &str| format!("cargo install --path {path} --locked --root {FOLDER} --no-track --quiet");
    assert_eq!(installs, ["crates/cli", "crates/infer", "crates/convert"].map(into));
    assert_eq!(words(&PARCEL.survey), "cargo metadata --format-version 1 --locked");
    assert_eq!(PARCEL.folder, FOLDER);
    assert_eq!(PARCEL.programs, ["sift", "sift-model", "sift-convert"]);
    assert_eq!(PARCEL.crates, ["sift-cli", "sift-infer", "sift-convert"]);
}

fn packing(name: &str) -> Option<String> {
    STEPS.iter().find(|step| step.name == name).and_then(|step| match &step.check {
        Check::Package(Packing::Made(held)) => Some(format!("{} in {}", held.crates.join(" "), held.folder)),
        Check::Package(Packing::Tried(trial)) => Some(format!("{} in {}", words(&trial.tests), trial.parcel.folder)),
        Check::Command(_)
        | Check::Unused(_)
        | Check::Build(_)
        | Check::Dependencies(_)
        | Check::Vetted(_)
        | Check::Advisories(_)
        | Check::Tests(_)
        | Check::Told(_)
        | Check::Linux(_)
        | Check::Mutants(_)
        | Check::Attack(_) => None,
    })
}

#[test]
fn the_package_step_of_the_gate_checks_the_parcel_of_the_gate() {
    assert_eq!(packing("package"), Some(format!("{} in {FOLDER}", PARCEL.crates.join(" "))));
}

#[test]
fn the_packaged_step_tries_the_parcel_that_this_system_packs_with_the_smoke_tests() {
    let tests = "cargo nextest run --package sift-cli --locked --no-tests fail smoke";
    assert_eq!(packing("packaged"), Some(format!("{tests} in {FOLDER}")));
}

#[test]
fn a_package_step_runs_the_installs_of_its_parcel_and_stops_where_one_fails() -> Tested {
    let shop = Workshop::new()?;
    let root = shop.root();
    let step = Step { name: "package", check: Check::Package(Packing::Made(parcel(SECOND_FAILS))) };
    assert_eq!(heard(|say| step.passed(&root, say)), fail(&[]));
    assert!(!root.join("target/package").exists());
    Ok(())
}

#[test]
fn the_library_stands_in_the_package_under_the_platform_name() {
    assert_eq!(library_file(), format!("{DLL_PREFIX}pdfium{DLL_SUFFIX}"));
}

pub(crate) fn scripted(script: &str) -> Command {
    let mut command = crate::git(std::path::Path::new("."));
    command.args(["-c", &format!("alias.say=!f(){{ {script}; }};f"), "say"]);
    command
}

#[test]
fn the_host_is_read_from_the_line_of_the_compiler_that_names_it() {
    let mut said = scripted("echo 'rustc 1.0.0'; echo 'host: x86_64-test'; echo 'release: 1.0.0'");
    assert_eq!(host(&mut said).map_err(|error| error.to_string()), Ok("x86_64-test".to_owned()));
}

#[test]
fn the_standard_library_is_named_by_the_compilers_release_and_its_notice_lies_in_the_toolchain() -> Tested {
    let mut version = scripted("echo 'rustc 1.2.3'; echo 'host: x86_64-test'; echo 'release: 1.2.3'");
    let mut sysroot = scripted("echo '/fictional/toolchain'");
    let found = standard(&mut version, &mut sysroot).map_err(|error| error.to_string());
    let notice = std::path::Path::new("/fictional/toolchain").join("share/doc/rust/COPYRIGHT-library.html");
    assert_eq!(found, Ok(Standard { release: "1.2.3".to_owned(), notice }));
    let silent = standard(&mut scripted("echo 'host: x86_64-test'"), &mut scripted("echo '/fictional/toolchain'"));
    assert_eq!(silent.map_err(|error| error.to_string()), Err("rustc -vV names no release".to_owned()));
    let lost = standard(&mut scripted("echo 'release: 1.2.3'"), &mut scripted("echo 'no sysroot' >&2; return 1"));
    assert_eq!(lost.map_err(|error| error.to_string()), Err("rustc failed: no sysroot".to_owned()));
    let rustc = || xtask::children::program("rustc");
    let real = standard(&mut rustc(), &mut rustc())?;
    assert!(std::fs::read_to_string(&real.notice)?.contains("Copyright notices for The Rust Standard Library"));
    Ok(())
}

#[test]
fn a_compiler_that_names_no_host_fails_or_does_not_start_is_reported() {
    let silent = host(&mut scripted("echo 'release: 1.0.0'")).map_err(|error| error.to_string());
    assert_eq!(silent, Err("rustc -vV names no host".to_owned()));
    let broken = host(&mut scripted("echo 'out of order' >&2; return 1")).map_err(|error| error.to_string());
    assert_eq!(broken, Err("rustc failed: out of order".to_owned()));
    let why = failure(Command::new("no-such-program-for-the-gate").status());
    let absent = host(&mut Command::new("no-such-program-for-the-gate")).map_err(|error| error.to_string());
    assert_eq!(absent, Err(format!("rustc did not start: {why}")));
}
