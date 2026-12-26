use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use tempfile::tempdir;
use xtask::coverage::{ANOTHER_BUILD, CUT_SHORT, Export, LCOV, Tools, UNCOVERED, exported, folder, merge, narrowing};
use xtask::steps::{Check, Step};
use xtask::unrun::UNRUN;
use xtask::verdict::{INCOMPLETE, Measurement, covered};

use crate::steps::{OWN_FOLDER, passed};
use crate::{Heard, Tested, fail, heard, pass, put};

const ONE: &[&str] = &["crates/one"];
const LOOKING: &str = "crates/one/src/looking.rs";
const LOOKED: &str = r"use std::sync::mpsc::{Sender, channel};

extern crate shared;

fn looked(items: &[u32], busy: &Sender<()>) -> u32 {
    let mut left = items.iter();
    loop {
        let Some(item) = left.next() else {
            return shared::told();
        };
        match item {
            0 => {}
            other => {
                worked(*other, busy);
            }
        }
    }
}

fn worked(item: u32, busy: &Sender<()>) {
    match item {
        1 => std::panic::resume_unwind(Box::new(())),
        2 => std::iter::repeat(busy.send(())).for_each(|_| std::thread::park()),
        _ => {}
    }
}

fn main() {
    let given = std::env::args().nth(1).unwrap_or_default();
    let items: Vec<u32> = given.bytes().map(|digit| u32::from(digit - b'0')).collect();
    let (busy, told) = channel();
    let looking = std::thread::spawn(move || looked(&items, &busy));
    if told.recv().is_err() {
        drop(looking.join());
    }
}
";
const SHARED: &str = "pub fn told() -> u32 {\n    let one = 1;\n    let two = one + one;\n    let three = two + one;\n    let four = three + one;\n    let five = four + one;\n    let six = five + one;\n    let seven = six + one;\n    let eight = seven + one;\n    let nine = eight + one;\n    let ten = nine + one;\n    let eleven = ten + one;\n    let twelve = eleven + one;\n    let thirteen = twelve + one;\n    let fourteen = thirteen + one;\n    let fifteen = fourteen + one;\n    let sixteen = fifteen + one;\n    let seventeen = sixteen + one;\n    let eighteen = seventeen + one;\n    let nineteen = eighteen + one;\n    let twenty = nineteen + one;\n    let more = twenty + one;\n    let most = more + one;\n    let last = most + one;\n    let end = last + one;\n    let after = end + one;\n    after + one\n}\n";
const SKIPPED: &str = "12";
const ANOTHER: &str = "extern crate shared;\n\nfn main() {\n    println!(\"{}\", shared::told());\n}\n";
const MEASURED: &[&str] = &["-Cinstrument-coverage"];
const AS_IDLE: &[&str] = &["-Cinstrument-coverage", "--crate-name", "idle"];
const IDLE: &str =
    "fn idle() {\n    println!(\"never\");\n}\n\nfn main() {\n    if std::env::args().count() > 9 { idle() }\n}\n";
const DOORS: &str =
    "mod doors {\n    #[test]\n    fn opens() {}\n    #[test]\n    fn closes() {}\n}\n#[test]\nfn stands() {}\n";

struct Fixture<'a> {
    root: &'a Path,
}

struct Program<'a> {
    source: &'a str,
    name: &'a str,
    options: &'a [String],
}

fn listed(options: &[&str]) -> Vec<String> {
    options.iter().map(|option| (*option).to_owned()).collect()
}

impl Fixture<'_> {
    fn profiles(&self) -> PathBuf {
        folder(self.root, None)
    }

    fn built(&self, program: &Program<'_>) -> Result<PathBuf, Box<dyn std::error::Error>> {
        let out = self.profiles().join("debug").join("build").join("one").join(program.name).join("out");
        fs::create_dir_all(&out)?;
        let exe = out.join(format!("{}{}", program.name, std::env::consts::EXE_SUFFIX));
        let mut compiler = Command::new("rustc");
        compiler.args(program.options).arg(self.root.join(program.source.split('/').collect::<PathBuf>()));
        assert!(compiler.arg("-o").arg(&exe).status()?.success());
        Ok(exe)
    }

    fn linked(&self) -> Vec<String> {
        let mut options = listed(MEASURED);
        options.push(format!("--extern=shared={}", self.root.join("libshared.rlib").display()));
        options
    }

    fn ran(&self, exe: &Path, arguments: &[&str], profile: &str) -> Tested {
        let at = self.profiles().join(format!("sift-{profile}.profraw"));
        assert!(Command::new(exe).args(arguments).env("LLVM_PROFILE_FILE", at).status()?.success());
        Ok(())
    }

    fn judged(&self, tests: &[&str]) -> Heard {
        let tests: Vec<String> = tests.iter().map(|test| (*test).to_owned()).collect();
        let folder = self.profiles();
        let measurement = Measurement { root: self.root, folder: &folder, packages: ONE, tests: &tests };
        heard(|say| covered(&measurement, say))
    }
}

fn looking(fixture: &Fixture<'_>) -> Result<PathBuf, Box<dyn std::error::Error>> {
    put(fixture.root, LOOKING, LOOKED)?;
    put(fixture.root, "crates/one/src/shared.rs", SHARED)?;
    let shared = fixture.root.join("crates").join("one").join("src").join("shared.rs");
    let mut library = Command::new("rustc");
    library.args(["-Cinstrument-coverage", "--crate-type", "rlib", "--crate-name", "shared"]).arg(shared);
    assert!(library.arg("-o").arg(fixture.root.join("libshared.rlib")).status()?.success());
    let exe = fixture.built(&Program { source: LOOKING, name: "looking", options: &fixture.linked() })?;
    fixture.ran(&exe, &["3"], "looking_0-1")?;
    fixture.ran(&exe, &["1"], "looking_0-2")?;
    fixture.ran(&exe, &["2"], "looking_0-3")?;
    Ok(exe)
}

#[test]
fn a_line_that_one_process_ran_counts_though_others_unwound_or_ended_inside_its_function() -> Tested {
    let holder = tempdir()?;
    let fixture = Fixture { root: holder.path() };
    let exe = looking(&fixture)?;
    let missing = format!("{LOOKING}: {SKIPPED}: {UNCOVERED}");
    assert_eq!(fixture.judged(&[]), fail(&[missing.as_str()]));
    fixture.ran(&exe, &["0"], "looking_0-4")?;
    assert_eq!(fixture.judged(&[]), pass(&[]));
    Ok(())
}

#[test]
fn a_process_is_read_against_the_program_that_holds_the_line_and_not_one_that_shares_other_code() -> Tested {
    let holder = tempdir()?;
    let fixture = Fixture { root: holder.path() };
    let exe = looking(&fixture)?;
    fixture.ran(&exe, &["0"], "looking_0-4")?;
    put(fixture.root, "crates/one/src/unmeasured.rs", "fn main() {}\n")?;
    fixture.built(&Program { source: "crates/one/src/unmeasured.rs", name: "unmeasured", options: &[] })?;
    let another = "crates/one/src/another.rs";
    put(fixture.root, another, ANOTHER)?;
    for name in ["another", "yet_another"] {
        let built = fixture.built(&Program { source: another, name, options: &fixture.linked() })?;
        fixture.ran(&built, &[], &format!("{name}_0-5").replace("yet_", "yet"))?;
    }
    assert_eq!(fixture.judged(&[]), pass(&[]));
    Ok(())
}

#[test]
fn a_function_that_never_ran_is_named_though_the_profile_of_one_process_was_cut_short() -> Tested {
    let holder = tempdir()?;
    let fixture = Fixture { root: holder.path() };
    put(fixture.root, "crates/one/src/idle.rs", IDLE)?;
    let exe = fixture.built(&Program { source: "crates/one/src/idle.rs", name: "idle", options: &listed(MEASURED) })?;
    fixture.ran(&exe, &[], "idle_0-1")?;
    fixture.ran(&exe, &[], "idle_0-2")?;
    let lines = format!("crates/one/src/idle.rs: 1-3: {UNCOVERED}");
    let function = format!("crates/one/src/idle.rs:1:1: {UNRUN}");
    assert_eq!(fixture.judged(&[]), fail(&[lines.as_str(), function.as_str()]));
    let cut = fixture.profiles().join("sift-idle_0-2.profraw");
    let written = fs::read(&cut)?;
    fs::write(&cut, written.get(..written.len().saturating_sub(64)).ok_or("a profile")?)?;
    let named = format!("{} {CUT_SHORT}", cut.display());
    assert_eq!(fixture.judged(&[]), fail(&[named.as_str(), lines.as_str(), function.as_str()]));
    Ok(())
}

#[test]
fn a_run_in_which_a_test_that_passed_left_no_measure_is_incomplete_and_names_no_line() -> Tested {
    let holder = tempdir()?;
    let fixture = Fixture { root: holder.path() };
    put(fixture.root, "crates/one/src/idle.rs", IDLE)?;
    let idle =
        fixture.built(&Program { source: "crates/one/src/idle.rs", name: "idle", options: &listed(MEASURED) })?;
    fixture.ran(&idle, &[], "idle_0-1")?;
    put(fixture.root, "crates/one/tests/suite/main.rs", DOORS)?;
    let options = &listed(&["-Cinstrument-coverage", "--test", "--crate-name", "suite"]);
    let suite = fixture.built(&Program { source: "crates/one/tests/suite/main.rs", name: "suite", options })?;
    fixture.ran(&suite, &["--exact", "doors::opens"], "suite_0-1")?;
    fixture.ran(&suite, &["--exact", "stands"], "suite_0-2")?;
    let tests = ["sift-one::suite doors::closes", "sift-one::suite doors::opens", "sift-one::suite stands"];
    let lost = "sift-one::suite doors::closes passed, and nothing that it ran was measured";
    assert_eq!(fixture.judged(&tests), fail(&[lost, INCOMPLETE]));
    fixture.ran(&suite, &["--exact", "doors::closes"], "suite_0-3")?;
    let whole = fixture.judged(&tests);
    let named = [format!("crates/one/src/idle.rs: 1-3: {UNCOVERED}"), format!("crates/one/src/idle.rs:1:1: {UNRUN}")];
    assert_eq!((whole.green, whole.said.as_slice()), (false, named.as_slice()));
    let strange: Vec<String> = (10..22).map(|number| format!("sift-one::suite doors::never_{number}")).collect();
    let strangers: Vec<&str> = strange.iter().map(String::as_str).collect();
    let many = fixture.judged(&strangers);
    assert_eq!((many.green, many.said.len()), (false, 12));
    let ends = ["and nothing that 2 more tests ran was measured", INCOMPLETE];
    assert_eq!(many.said.get(10..), Some(ends.map(str::to_owned).as_slice()));
    Ok(())
}

#[test]
fn what_an_earlier_run_merged_is_cleared_away() -> Tested {
    let holder = tempdir()?;
    let fixture = Fixture { root: holder.path() };
    put(fixture.root, "crates/one/src/idle.rs", IDLE)?;
    let exe = fixture.built(&Program { source: "crates/one/src/idle.rs", name: "idle", options: &listed(MEASURED) })?;
    fixture.ran(&exe, &[], "idle_0-1")?;
    let splits = fixture.profiles().join("splits");
    put(&splits, "earlier.profdata", "merged by a run before")?;
    assert!(!fixture.judged(&[]).green);
    assert_eq!([splits.join("earlier.profdata").exists(), splits.join("idle.profdata").exists()], [false, true]);
    Ok(())
}

#[test]
fn an_export_holds_only_the_sources_asked_for_and_more_of_them_than_a_command_line_does() -> Tested {
    let holder = tempdir()?;
    let fixture = Fixture { root: holder.path() };
    let objects = [looking(&fixture)?];
    let tools = Tools::found(&mut |_| {}).ok_or("the tools of the toolchain")?;
    let profdata = fixture.profiles().join("one.profdata");
    merge(&tools, &[fixture.profiles().join("sift-looking_0-1.profraw")], &profdata)?;
    let absent = (0..600).map(|number| format!("crates/one/src/no_such_module_with_a_rather_long_name_{number}.rs"));
    let asked: BTreeSet<String> = absent.chain(["crates/one/src/shared.rs".to_owned()]).collect();
    let list = narrowing(&profdata, fixture.root, &asked)?;
    let files = |narrowed: Option<&Path>| -> Result<Vec<String>, Box<dyn std::error::Error>> {
        let export = Export { format: LCOV, profdata: &profdata, objects: &objects, narrowed };
        let text = exported(&tools, &export)?.replace('\\', "/");
        let paths = text.lines().filter_map(|line| line.strip_prefix("SF:")?.rsplit('/').next());
        Ok(paths.map(str::to_owned).collect())
    };
    assert_eq!(files(None)?, ["looking.rs", "shared.rs"]);
    assert_eq!(files(Some(&list))?, ["shared.rs"]);
    Ok(())
}

#[test]
fn a_package_that_was_asked_for_and_has_no_measured_line_is_named() -> Tested {
    let holder = tempdir()?;
    let fixture = Fixture { root: holder.path() };
    put(fixture.root, "crates/one/src/quiet.rs", "fn main() {}\n")?;
    let exe =
        fixture.built(&Program { source: "crates/one/src/quiet.rs", name: "quiet", options: &listed(MEASURED) })?;
    fixture.ran(&exe, &[], "quiet_0-1")?;
    assert_eq!(fixture.judged(&[]), pass(&[]));
    let unmeasured = |name: &str| {
        format!(
            "no line of {name} was measured: no program of this run holds a file of it under {}",
            fixture.root.display()
        )
    };
    let folder = fixture.profiles();
    let judged = |packages: &[&str], tests: &[String]| {
        heard(|say| covered(&Measurement { root: fixture.root, folder: &folder, packages, tests }, say))
    };
    let both = judged(&["crates/one", "crates/two", "xtask"], &[]);
    assert_eq!(both, fail(&[unmeasured("sift-two").as_str(), unmeasured("xtask").as_str()]));
    let every = judged(&[], &["sift-three::suite doors::opens".to_owned()]);
    assert_eq!(every, fail(&[unmeasured("sift-three").as_str()]));
    Ok(())
}

fn many(body: &str) -> String {
    let functions: Vec<String> = (0..24).map(|number| format!("fn one_{number}() {{\n{body}}}\n")).collect();
    let calls: Vec<String> = (0..24).map(|number| format!("    one_{number}();\n")).collect();
    format!("{}fn main() {{\n{}}}\n", functions.concat(), calls.concat())
}

#[test]
fn an_export_that_passes_over_functions_it_cannot_match_is_refused() -> Tested {
    let holder = tempdir()?;
    let fixture = Fixture { root: holder.path() };
    let source = "crates/one/src/many.rs";
    let options = &listed(&["-Cinstrument-coverage", "--crate-name", "many"]);
    put(fixture.root, source, &many("    drop(1);\n"))?;
    fixture.built(&Program { source, name: "before", options })?;
    put(fixture.root, source, &many("    drop(1);\n    drop(2);\n"))?;
    let exe = fixture.built(&Program { source, name: "many", options })?;
    fixture.ran(&exe, &[], "many_0-1")?;
    assert_eq!(fixture.judged(&[]), fail(&[ANOTHER_BUILD]));
    Ok(())
}

const RUNNER: &str = r#"use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    let folder = PathBuf::from(std::env::var_os("CARGO_LLVM_COV_TARGET_DIR").unwrap());
    assert_eq!(std::env::var_os("CARGO_LLVM_COV_BUILD_DIR").unwrap(), folder);
    for name in ["idle", "suite"] {
        let program = format!("{name}{}", std::env::consts::EXE_SUFFIX);
        let out = folder.join("debug").join("build").join("one").join(name).join("out");
        std::fs::create_dir_all(&out).unwrap();
        std::fs::hard_link(Path::new("made").join(&program), out.join(&program)).unwrap();
        let mut command = Command::new(out.join(&program));
        command.args(["--exact", "doors::opens"]);
        let profile = folder.join(format!("sift-{name}_0-1.profraw"));
        assert!(command.env("LLVM_PROFILE_FILE", profile).status().unwrap().success());
    }
    std::fs::create_dir_all("target/nextest/default").unwrap();
    std::fs::copy("cases.xml", "target/nextest/default/times.xml").unwrap();
}
"#;

fn moved(fixture: &Fixture<'_>, exe: &Path) -> Tested {
    let made = fixture.root.join("made");
    fs::create_dir_all(&made)?;
    fs::rename(exe, made.join(exe.file_name().ok_or("a program")?))?;
    Ok(())
}

#[test]
fn the_coverage_step_judges_what_its_own_run_built_wrote_and_named_and_nothing_that_lay_there_before() -> Tested {
    let holder = tempdir()?;
    let fixture = Fixture { root: holder.path() };
    let source = "crates/one/src/idle.rs";
    put(fixture.root, ".config/nextest.toml", "[profile.default]\nslow-timeout = { period = \"10s\" }\n")?;
    put(fixture.root, source, "fn main() {\n    println!(\"ran\");\n    println!(\"ran\");\n}\n")?;
    let before = fixture.built(&Program { source, name: "before", options: &listed(AS_IDLE) })?;
    fixture.ran(&before, &[], "before_0-1")?;
    put(fixture.root, source, IDLE)?;
    moved(&fixture, &fixture.built(&Program { source, name: "idle", options: &listed(AS_IDLE) })?)?;
    put(fixture.root, "crates/one/tests/suite/main.rs", DOORS)?;
    let options = &listed(&["-Cinstrument-coverage", "--test", "--crate-name", "suite"]);
    moved(&fixture, &fixture.built(&Program { source: "crates/one/tests/suite/main.rs", name: "suite", options })?)?;
    put(fixture.root, "runner.rs", RUNNER)?;
    let runner = fixture.built(&Program { source: "runner.rs", name: "runner", options: &[] })?;
    moved(&fixture, &runner)?;
    let started = fixture.root.join("made").join(runner.file_name().ok_or("a program")?);
    let program: &'static str = Box::leak(started.display().to_string().into_boxed_str());
    let run = xtask::processes::Run { program, arguments: &["llvm-cov"], environment: OWN_FOLDER, packages: ONE };
    let step = Step { name: "tests", check: Check::Tests(run) };
    let case = |name: &str| format!("<testcase name=\"{name}\" classname=\"sift-one::suite\" time=\"0.010\"/>\n");
    put(fixture.root, "cases.xml", &case("doors::opens"))?;
    let gap = [format!("{source}: 1-3: {UNCOVERED}"), format!("{source}:1:1: {UNRUN}")];
    let judged = passed(&step, fixture.root);
    assert_eq!((judged.green, judged.said.as_slice()), (false, gap.as_slice()));
    put(fixture.root, "cases.xml", &format!("{}{}", case("doors::opens"), case("doors::closes")))?;
    let lost = "sift-one::suite doors::closes passed, and nothing that it ran was measured";
    assert_eq!(passed(&step, fixture.root), fail(&[lost, INCOMPLETE]));
    Ok(())
}
