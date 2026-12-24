use std::fs;
use std::path::Path;

use tempfile::{TempDir, tempdir};
use xtask::features::{Accepted, Built, EVERY_FEATURE, IN_VAIN, LACKED, Lack, faults, held, judged, lacks};
use xtask::steps::{BAR, Check, STEPS, Step, Told};

use crate::fail;
use crate::steps::passed;

const LINUX: &str = "x86_64-unknown-linux-gnu";
const WINDOWS: &str = "x86_64-pc-windows-msvc";

fn lacked(whole: &str, alone: &str) -> Vec<Lack> {
    let (whole, alone) = (held(whole), held(alone));
    lacks(&Built { program: "sift-convert", target: LINUX, whole: &whole, alone: &alone })
}

fn lack(package: &str, feature: &str) -> Lack {
    Lack {
        program: "sift-convert".to_owned(),
        target: LINUX.to_owned(),
        package: package.to_owned(),
        feature: feature.to_owned(),
    }
}

#[test]
fn a_feature_that_only_another_member_turns_on_is_named_with_its_crate_and_its_program() {
    let whole = "sift-sync v0.0.0 (/work/crates/sync)|\nshared v1.2.3|std,wide\nother v0.4.0|default\n";
    let alone = "sift-convert v0.0.0 (/work/crates/convert)|\nshared v1.2.3|std\nother v0.4.0|default\n";
    let found = lacked(whole, alone);
    assert_eq!(found, [lack("shared", "wide")]);
    let wanted = format!("sift-convert built alone for {LINUX} lacks the feature `wide` of shared {LACKED}");
    assert_eq!(judged(&found, &[]), [wanted]);
}

#[test]
fn a_feature_that_the_program_has_too_passes() {
    let both = "shared v1.2.3|std,wide\nother v0.4.0|\n";
    assert_eq!(lacked(both, both), Vec::<Lack>::new());
    assert_eq!(judged(&[], &[]), Vec::<String>::new());
}

#[test]
fn a_listed_difference_passes_and_one_that_no_program_lacks_any_more_is_a_fault() {
    let listed = [Accepted { package: "shared", feature: "wide", reason: "it adds a function nothing calls" }];
    assert_eq!(judged(&[lack("shared", "wide")], &listed), Vec::<String>::new());
    assert_eq!(judged(&[], &listed), [format!("`wide` of shared {IN_VAIN}")]);
    let other = judged(&[lack("shared", "narrow")], &listed);
    assert_eq!(other.len(), 2, "{other:?}");
}

#[test]
fn a_crate_listed_with_every_feature_passes_whichever_it_lacks_and_lapses_when_it_lacks_none() {
    let listed =
        [Accepted { package: "modules", feature: EVERY_FEATURE, reason: "each feature adds declarations alone" }];
    assert_eq!(judged(&[lack("modules", "One_Module"), lack("modules", "Another")], &listed), Vec::<String>::new());
    assert_eq!(judged(&[lack("shared", "wide")], &listed).len(), 2);
    assert_eq!(judged(&[], &listed), [format!("`{EVERY_FEATURE}` of modules {IN_VAIN}")]);
}

#[test]
fn a_tree_is_read_with_its_repeats_its_paths_and_two_versions_of_one_crate() {
    let tree = "sift-cli v0.0.0 (/work/crates/cli)|\nserde_json v1.0.157|preserve_order,std\nserde_json v1.0.157|preserve_order,std (*)\nwindows-sys v0.61.2|Win32,Win32_Foundation\nwindows-sys v0.101.0|Win32\nplain v2.0.0|\n\nnot a line of the tree\n";
    let read = held(tree);
    let features = |package: &str| read.get(package).map(|held| held.iter().map(String::as_str).collect::<Vec<_>>());
    assert_eq!(features("serde_json v1.0.157"), Some(vec!["preserve_order", "std"]));
    assert_eq!(features("windows-sys v0.61.2"), Some(vec!["Win32", "Win32_Foundation"]));
    assert_eq!(features("windows-sys v0.101.0"), Some(vec!["Win32"]));
    assert_eq!(features("plain v2.0.0"), Some(Vec::new()));
    assert_eq!(features("sift-cli v0.0.0"), Some(Vec::new()));
    assert_eq!(read.len(), 5);
}

#[test]
fn a_crate_that_the_program_alone_holds_lacks_nothing_and_hides_no_crate_behind_it() {
    let whole = "shared v1.2.3|std,wide\n";
    let alone = "early v0.1.0|default\nshared v1.2.3|std\n";
    assert_eq!(lacked(whole, alone), [lack("shared", "wide")]);
}

#[test]
fn two_versions_of_one_crate_are_compared_each_with_its_own() {
    let whole = "windows-sys v0.61.2|Win32,Wdk\nwindows-sys v0.101.0|Win32,Win32_Storage\n";
    let alone = "windows-sys v0.61.2|Win32\nwindows-sys v0.101.0|Win32,Win32_Storage\n";
    assert_eq!(lacked(whole, alone), [lack("windows-sys", "Wdk")]);
}

#[test]
fn the_features_are_compared_in_the_whole_gate_and_in_the_bar() {
    let compares = |step: &Step| step.name == "features" && matches!(step.check, Check::Told(Told::Features));
    assert_eq!(STEPS.iter().filter(|step| compares(step)).count(), 1);
    assert_eq!(BAR.iter().filter(|step| compares(step)).count(), 1);
}

const HARBOUR: &str = "[workspace]\nmembers = [\"ferry\", \"harbour\", \"hull\"]\nresolver = \"2\"\n";
const HARBOUR_LOCK: &str = "version = 4\n\n[[package]]\nname = \"ferry\"\nversion = \"0.1.0\"\ndependencies = [\n \"hull\",\n]\n\n\
    [[package]]\nname = \"harbour\"\nversion = \"0.1.0\"\ndependencies = [\n \"hull\",\n]\n\n\
    [[package]]\nname = \"hull\"\nversion = \"0.1.0\"\n";

fn member(root: &Path, name: &str, rest: &str, source: &str) -> std::io::Result<()> {
    let folder = root.join(name);
    fs::create_dir_all(folder.join("src"))?;
    let package = format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n{rest}");
    fs::write(folder.join("Cargo.toml"), package)?;
    fs::write(folder.join("src").join(source), "fn main() {}\n")
}

fn harbour() -> std::io::Result<TempDir> {
    let folder = tempdir()?;
    let hull = "hull = { path = \"../hull\"";
    fs::write(folder.path().join("Cargo.toml"), HARBOUR)?;
    fs::write(folder.path().join("Cargo.lock"), HARBOUR_LOCK)?;
    member(folder.path(), "hull", "[features]\nrigged = []\nsealed = []\n", "lib.rs")?;
    let tested = format!("[dependencies]\n{hull} }}\n\n[dev-dependencies]\n{hull}, features = [\"sealed\"] }}\n");
    member(folder.path(), "ferry", &tested, "main.rs")?;
    let on_windows = format!("[target.'cfg(windows)'.dependencies]\n{hull}, features = [\"rigged\"] }}\n");
    member(folder.path(), "harbour", &on_windows, "lib.rs")?;
    Ok(folder)
}

#[test]
fn cargo_is_asked_on_each_platform_what_a_program_lacks_of_what_its_tests_and_the_other_members_have()
-> std::io::Result<()> {
    let folder = harbour()?;
    let told = faults(folder.path(), &["ferry"]);
    let lacked: Vec<&String> = told.iter().filter(|fault| !fault.ends_with(IN_VAIN)).collect();
    let lacking = |feature: &str, target: &str| {
        format!("ferry built alone for {target} lacks the feature `{feature}` of hull {LACKED}")
    };
    let wanted = [lacking("rigged", WINDOWS), lacking("sealed", WINDOWS), lacking("sealed", LINUX)];
    assert_eq!(lacked, wanted.iter().collect::<Vec<&String>>());
    assert!(told.len() > lacked.len(), "the listed differences that this workspace does not have are idle: {told:?}");
    Ok(())
}

#[test]
fn a_folder_that_cargo_cannot_read_as_a_workspace_is_one_fault_of_its_own() -> std::io::Result<()> {
    let folder = tempdir()?;
    fs::write(folder.path().join("Cargo.toml"), "[workspace]\nmembers = [\"absent\"]\n")?;
    let told = faults(folder.path(), &["ferry"]);
    let begun = "cargo cannot show the features of the workspace's crates: ";
    assert_eq!(told.iter().map(|fault| fault.starts_with(begun)).collect::<Vec<bool>>(), [true]);
    Ok(())
}

#[test]
fn the_step_of_the_features_reports_through_the_gate() -> std::io::Result<()> {
    let folder = tempdir()?;
    fs::write(folder.path().join("Cargo.toml"), "[workspace]\nmembers = [\"absent\"]\n")?;
    let features = Step { name: "features", check: Check::Told(Told::Features) };
    let unshown = xtask::features::faults(folder.path(), &[]);
    let begun = "cargo cannot show the features of the workspace's crates: ";
    assert_eq!(unshown.iter().map(|fault| fault.starts_with(begun)).collect::<Vec<bool>>(), [true]);
    let shown: Vec<&str> = unshown.iter().map(String::as_str).collect();
    assert_eq!(passed(&features, folder.path()), fail(&shown));
    Ok(())
}
