use std::fs;
use std::path::{Path, PathBuf};

use xtask::children::FLAGS_VARIABLE;
use xtask::leaks::Unwelcome;
use xtask::package::{
    C_FLAGS, OUT_OF_PLACE, Parcel, Rewritten, Site, TRIMMING, content_faults, outside, packed, rewriting, trimming,
};
use xtask::packaged::{Packing, STALE, Trial, tried};
use xtask::private::MISSING;
use xtask::processes::Run;
use xtask::steps::{Check, Step};

use crate::package::{INSTALL, INSTALLED, Workshop, folder, library_name, parcel, program};
use crate::{Heard, Tested, fail, failure, heard, pass, put};

const RECORD: &str = "target/package.record";
const LIMIT: std::time::Duration = std::time::Duration::from_mins(5);
const ASKING: Run = Run::plain(
    "git",
    &[
        "-c",
        "alias.ask=!f(){ printf %s \"$SIFT_PACKAGED\" > asked && ls \"$(dirname \"$SIFT_PACKAGED\")\" > held; }; f",
        "ask",
    ],
);
const FAILING: Run = Run::plain("cargo", &["no-such-subcommand-for-the-gate"]);
const EDITING: Run = Run::plain("git", &["-c", "alias.edit=!printf x > meanwhile.md", "edit"]);
const TELLING: &[Run] = &[
    INSTALL,
    Run::plain(
        "git",
        &[
            "-c",
            "alias.tell=!printf %s \"$CARGO_ENCODED_RUSTFLAGS\" > target/flags; printf %s \"$CFLAGS\" > target/c-flags",
            "tell",
        ],
    ),
];

fn made(shop: &Workshop, installs: &'static [Run]) -> Result<Heard, Box<dyn std::error::Error>> {
    let (root, library) = (shop.root(), shop.pinned()?);
    let folders = [Rewritten { folder: PathBuf::from("/fictional/crates"), shown: "/cargo" }];
    let site = Site { root: &root, library: Some(&library), folders: &folders };
    Ok(heard(|say| packed(&parcel(installs), &site, say)))
}

const fn trial(tests: Run) -> Trial {
    Trial { parcel: parcel(INSTALLED), tests }
}

#[test]
fn a_package_is_made_anew_each_time_and_what_lay_in_its_folder_is_gone() -> Tested {
    let shop = Workshop::new()?;
    let root = shop.root();
    put(&root, "target/package/bin/left-over.exe", "of a program that was renamed")?;
    put(&root, "target/package/.crates.toml", "of an install that tracked")?;
    assert_eq!(made(&shop, INSTALLED)?, pass(&[]));
    let mut held: Vec<String> = xtask::files::walked(&root, "target/package")?;
    held.sort();
    let suffix = std::env::consts::EXE_SUFFIX;
    let bin = |name: &str| format!("target/package/bin/{name}");
    let mut wanted = vec!["target/package/NOTICES.txt".to_owned(), bin(&library_name())];
    wanted.extend(["sift", "sift-convert", "sift-model"].map(|name| bin(&format!("{name}{suffix}"))));
    wanted.sort();
    assert_eq!(held, wanted);
    Ok(())
}

#[test]
fn a_file_that_does_not_belong_into_the_package_is_named() -> Tested {
    const LITTERING: &[Run] =
        &[INSTALL, Run::plain("git", &["-c", "alias.litter=!printf x > target/package/bin/spare.txt", "litter"])];
    let shop = Workshop::new()?;
    let said = format!("target/package/bin/spare.txt {OUT_OF_PLACE}");
    assert_eq!(made(&shop, LITTERING)?, fail(&[said.as_str()]));
    assert!(!shop.root().join(RECORD).exists());
    Ok(())
}

#[test]
fn a_program_that_names_a_folder_of_its_builder_fails_the_step() -> Tested {
    const NAMING: &[Run] = &[
        INSTALL,
        Run::plain(
            "git",
            &[
                "-c",
                "alias.name=!printf 'at /fictional/crates/harbor.rs' > target/package/bin/sift; printf 'at /fictional/crates/harbor.rs' > target/package/bin/sift.exe",
                "name",
            ],
        ),
    ];
    let shop = Workshop::new()?;
    let judged = made(&shop, NAMING)?;
    assert!(!judged.green);
    let suffix = std::env::consts::EXE_SUFFIX;
    let named = format!("target/package/bin/sift{suffix} names a folder of this machine 1 times, first `/harbor.rs`: ");
    assert!(judged.said.iter().any(|fault| fault.starts_with(&named)), "{:?}", judged.said);
    Ok(())
}

#[test]
fn the_installs_are_told_to_write_other_names_for_the_folders_of_the_builder() -> Tested {
    let shop = Workshop::new()?;
    let root = shop.root();
    assert_eq!(made(&shop, TELLING)?, pass(&[]));
    let told = fs::read_to_string(root.join("target/flags"))?;
    let flags: Vec<&str> = told.split('\u{1f}').collect();
    let toolchain = xtask::children::program("rustc").args(["--print", "sysroot"]).output()?;
    let toolchain = String::from_utf8_lossy(&toolchain.stdout).trim().to_owned();
    assert_eq!(
        flags,
        [
            "--cfg",
            "mail_parser_checked_str",
            &format!("--remap-path-prefix={}=/sift", root.display()),
            "--remap-path-prefix=/fictional/crates=/cargo",
            &format!("--remap-path-prefix={toolchain}=/rustc"),
        ]
    );
    assert_eq!(rewriting(&[]), "--cfg\u{1f}mail_parser_checked_str");
    let trimmed = if cfg!(windows) { "/d1trimfile:/fictional\\" } else { "" };
    assert_eq!(fs::read_to_string(root.join("target/c-flags"))?, trimmed);
    assert_eq!(FLAGS_VARIABLE, "CARGO_ENCODED_RUSTFLAGS");
    Ok(())
}

#[test]
fn the_c_compiler_of_windows_is_told_the_folder_above_the_crates_which_holds_its_short_name_too() {
    let crates = Rewritten { folder: Path::new("fictional").join(".cargo"), shown: "/cargo" };
    let build = Rewritten { folder: PathBuf::from("/fictional/build"), shown: "/build" };
    let told = trimming(Some("/trim:"), &[build.clone(), crates.clone()]);
    assert_eq!(told, Some(format!("/trim:fictional{}", std::path::MAIN_SEPARATOR)));
    assert_eq!(trimming(None, &[crates]), None);
    assert_eq!(trimming(Some("/trim:"), &[build]), None);
    assert_eq!((TRIMMING.is_some(), C_FLAGS), (cfg!(windows), "CFLAGS"));
}

#[test]
fn the_folders_outside_the_checkout_are_where_cargo_builds_and_where_it_keeps_the_crates() {
    let at = |folder: &str, shown: &'static str| Rewritten { folder: PathBuf::from(folder), shown };
    let home = || Some(PathBuf::from("/fictional/user"));
    let unnamed = outside(&|_| None, home());
    assert_eq!(unnamed, [Rewritten { folder: Path::new("/fictional/user").join(".cargo"), shown: "/cargo" }]);
    let named = |variable: &str| match variable {
        "CARGO_TARGET_DIR" => Some("/fictional/build".into()),
        "CARGO_HOME" => Some("/fictional/crates".into()),
        _ => None,
    };
    assert_eq!(outside(&named, home()), [at("/fictional/build", "/build"), at("/fictional/crates", "/cargo")]);
    assert_eq!(outside(&|_| None, None), []);
}

#[test]
fn a_tree_that_changes_while_the_package_is_made_leaves_no_record() -> Tested {
    const CHANGING: &[Run] = &[INSTALL, EDITING];
    let shop = Workshop::new()?;
    let said = "what the package was made from could not be recorded: the tree changed while the package was made: run \
                the step again";
    assert_eq!(made(&shop, CHANGING)?, fail(&[said]));
    assert!(!shop.root().join(RECORD).exists());
    Ok(())
}

#[test]
fn the_record_names_the_tree_the_c_compiler_and_every_file_and_none_is_written_without_a_compiler() -> Tested {
    let shop = Workshop::new()?;
    let (root, library) = (shop.root(), shop.pinned()?);
    assert_eq!(made(&shop, INSTALLED)?, pass(&[]));
    let record = fs::read_to_string(root.join(RECORD))?;
    let lines: Vec<&str> = record.lines().collect();
    let tree = xtask::seal::files_print(&root)?;
    assert_eq!(lines.get(..2), Some([tree.as_str(), "Example C Compiler 1.2.3"].as_slice()));
    let sift = xtask::files::relative(&root, &program(&root, "sift"));
    assert!(lines.contains(&format!("{} {sift}", xtask::tools::fingerprint(b"made")).as_str()), "{record}");
    assert_eq!(lines.len(), 7);
    let folder = parcel(INSTALLED).folder;
    put(&root, "docs/staged.md", "a page")?;
    assert!(!xtask::records::holds(&root, folder)?);
    fs::remove_file(root.join("docs/staged.md"))?;
    assert!(crate::git(&root).args(["add", "--all", "."]).status()?.success());
    assert!(xtask::records::holds(&root, folder)?);
    fs::remove_file(root.join(RECORD))?;
    let site = Site { root: &root, library: Some(&library), folders: &[] };
    let silent = Parcel { c_compiler: || Err(std::io::Error::other("none is here")), ..parcel(INSTALLED) };
    let said = "what the package was made from could not be recorded: none is here";
    assert_eq!(heard(|say| packed(&silent, &site, say)), fail(&[said]));
    assert!(!root.join(RECORD).exists());
    Ok(())
}

#[test]
fn a_folder_that_is_no_repository_is_packed_from_nothing() -> Tested {
    let shop = Workshop::new()?;
    fs::remove_dir_all(shop.root().join(".git"))?;
    let judged = made(&shop, INSTALLED)?;
    assert!(!judged.green);
    assert!(judged.said.first().is_some_and(|said| said.starts_with("the tree cannot be read: git ls-files")));
    assert!(!folder(&shop.root()).exists());
    Ok(())
}

#[test]
fn the_package_is_tried_as_a_copy_in_a_fresh_place_outside_the_repository() -> Tested {
    let shop = Workshop::new()?;
    let root = shop.root();
    assert_eq!(made(&shop, INSTALLED)?, pass(&[]));
    assert_eq!(heard(|say| tried(&trial(ASKING), &root, LIMIT, say)), pass(&[]));
    let asked = PathBuf::from(fs::read_to_string(root.join("asked"))?);
    assert_eq!(asked.file_name(), Some("sift".as_ref()));
    assert!(asked.starts_with(std::env::temp_dir()) && !asked.starts_with(&root), "{asked:?}");
    let held = fs::read_to_string(root.join("held"))?;
    let suffix = std::env::consts::EXE_SUFFIX;
    let mut wanted = ["sift", "sift-convert", "sift-model"].map(|name| format!("{name}{suffix}")).to_vec();
    wanted.push(library_name());
    let mut names: Vec<&str> = held.lines().collect();
    names.sort_unstable();
    wanted.sort();
    assert_eq!(names, wanted);
    assert!(!asked.parent().is_some_and(Path::exists));
    fs::remove_file(root.join("asked"))?;
    fs::remove_file(root.join("held"))?;
    assert_eq!(heard(|say| tried(&trial(FAILING), &root, LIMIT, say)), fail(&[]));
    let key = xtask::seal::hashed(root.as_os_str().as_encoded_bytes());
    let place = std::env::temp_dir().join(format!("sift-packaged-{key}"));
    fs::write(&place, "a file where the copy goes")?;
    let why = failure(fs::remove_dir_all(&place));
    let said = format!("{} could not be cleared: {why}", place.display());
    assert_eq!(heard(|say| tried(&trial(ASKING), &root, LIMIT, say)), fail(&[said.as_str()]));
    fs::remove_file(&place)?;
    Ok(())
}

#[test]
fn the_step_of_the_package_hands_on_the_folders_and_the_library_of_this_machine() -> Tested {
    let shop = Workshop::new()?;
    let step = Step { name: "package", check: Check::Package(Packing::Made(parcel(TELLING))) };
    let judged = heard(|say| step.passed(&shop.root(), say));
    let told = fs::read_to_string(shop.root().join("target/flags"))?;
    let crates = outside(&|variable| std::env::var_os(variable), std::env::home_dir()).pop();
    let crates = crates.ok_or("this machine keeps its crates somewhere")?.folder;
    assert!(told.contains(&format!("--remap-path-prefix={}=/cargo", crates.display())), "{told}");
    let others = "the texts of LICENSE and licenses are not those of the pinned PDF library";
    assert!(!judged.green && judged.said.first().is_some_and(|fault| fault.starts_with(others)), "{:?}", judged.said);
    Ok(())
}

#[test]
fn the_step_of_the_trial_asks_for_the_package_of_this_tree() -> Tested {
    let shop = Workshop::new()?;
    let step = Step { name: "packaged", check: Check::Package(Packing::Tried(trial(ASKING))) };
    assert_eq!(heard(|say| step.passed(&shop.root(), say)), fail(&[STALE]));
    Ok(())
}

#[test]
fn a_package_is_not_passed_without_a_compiler_or_without_the_list_of_private_words() -> Tested {
    let shop = Workshop::new()?;
    let (root, library) = (shop.root(), shop.pinned()?);
    let site = Site { root: &root, library: Some(&library), folders: &[] };
    let absent = Parcel { compiler: "no-such-program-for-the-gate", ..parcel(INSTALLED) };
    let why = failure(std::process::Command::new("no-such-program-for-the-gate").status());
    let said = format!("{}: rustc did not start: {why}", xtask::package::NO_TOOLCHAIN);
    assert_eq!(heard(|say| packed(&absent, &site, say)), fail(&[said.as_str()]));
    fs::remove_file(root.join(".git/info/private"))?;
    assert_eq!(made(&shop, INSTALLED)?, fail(&[MISSING]));
    Ok(())
}

#[test]
fn a_file_of_the_package_or_a_folder_that_cannot_be_read_is_named() -> Tested {
    let shop = Workshop::new()?;
    let root = shop.root();
    let sought = Unwelcome { words: vec!["hidden name".to_owned()], open: Vec::new(), folders: Vec::new() };
    let absent = failure(xtask::files::walked(&root, "target/package"));
    let found = content_faults(&parcel(INSTALLED), &root, &sought);
    assert_eq!(found, [format!("target/package cannot be listed: {absent}")]);
    let sift = program(&root, "sift");
    put(&root, "target/package/NOTICES.txt", "the text")?;
    fs::create_dir_all(folder(&root).join("bin"))?;
    fs::write(&sift, "a program")?;
    let lock = crate::unreadable(&sift)?;
    let why = failure(fs::read(&sift));
    let named = xtask::files::relative(&root, &sift);
    let locked = content_faults(&parcel(INSTALLED), &root, &sought);
    assert_eq!(locked, [format!("{named} cannot be searched: {why}")]);
    assert_eq!(lock.held(), cfg!(windows));
    Ok(())
}

#[test]
fn a_package_of_another_tree_or_one_changed_since_is_not_tried() -> Tested {
    let shop = Workshop::new()?;
    let root = shop.root();
    let stale = fail(&[STALE]);
    let tries = || heard(|say| tried(&trial(FAILING), &root, LIMIT, say));
    assert_eq!(tries(), stale);
    assert_eq!(made(&shop, INSTALLED)?, pass(&[]));
    assert_eq!(tries(), fail(&[]));
    put(&root, "docs/page.md", "a change")?;
    assert_eq!(tries(), stale);
    fs::remove_dir_all(root.join("docs"))?;
    assert_eq!(tries(), fail(&[]));
    fs::write(program(&root, "sift-model"), "another program")?;
    assert_eq!(tries(), stale);
    fs::remove_file(root.join(RECORD))?;
    fs::create_dir(root.join(RECORD))?;
    let why = failure(fs::read_to_string(root.join(RECORD)));
    let said = format!("the package cannot be tried: {why}");
    assert_eq!(tries(), fail(&[said.as_str()]));
    Ok(())
}
