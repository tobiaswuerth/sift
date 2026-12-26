use std::fs;
use std::path::Path;

use tempfile::tempdir;
use xtask::audits::{MISSING_PUBLISH_DATE, NO_SENTENCE, UNNAMED_DATE};
use xtask::exemptions::{self, MORE};
use xtask::origins::{FETCHES, STRANGE};
use xtask::processes::Run;
use xtask::steps::{Check, Step};
use xtask::supply::{Chain, faults};
use xtask::vetting::COPIED;

use crate::fixture::{Member, workspace};
use crate::{Heard, START, Tested, fail, heard, pass, put, unreadable};

const SAID: &str = "Not built on any platform that sift supports: a dependency of another crate on macOS.";

const fn chain(root: &Path, recorded: usize) -> Chain<'_> {
    Chain { root, recorded, trusted: 0, now: START }
}

const BINDER: Member = Member { name: "binder", needs: &["ort-sys"], borrows: &[] };
const BINDING: &str = "[package]\nname = \"ort-sys\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[features]\ndefault = [\"copy-dylibs\"]\ndownload-binaries = []\ncopy-dylibs = []\n";
const LOCKED: &str = "\n[[package]]\nname = \"ort-sys\"\nversion = \"0.1.0\"\n";

fn bound(rest: &str) -> Result<Vec<String>, Box<dyn std::error::Error>> {
    let folder = tempdir()?;
    let root = folder.path();
    workspace(root, &[BINDER])?;
    let manifest = std::fs::read_to_string(root.join("Cargo.toml"))?;
    let shared = format!("[workspace.dependencies]\nort-sys = {{ path = \"outside/ort-sys\"{rest} }}\n");
    let with = manifest.replace("[workspace.dependencies]\n", &shared);
    put(root, "Cargo.toml", &with.replace("resolver = \"2\"\n", "resolver = \"2\"\nexclude = [\"outside\"]\n"))?;
    let locked = std::fs::read_to_string(root.join("Cargo.lock"))?;
    put(root, "Cargo.lock", &locked.replacen("\n[[package]]", &format!("{LOCKED}\n[[package]]"), 1))?;
    put(root, "outside/ort-sys/Cargo.toml", BINDING)?;
    put(root, "outside/ort-sys/src/lib.rs", "")?;
    put(root, "supply-chain/config.toml", "")?;
    put(root, "supply-chain/audits.toml", "")?;
    Ok(faults(&chain(root, 0)))
}

#[test]
fn a_manifest_that_turns_on_a_download_or_leaves_the_defaults_on_fails() -> Tested {
    let outside = format!("ort-sys 0.1.0 {STRANGE}");
    let on = |feature: &str| [outside.clone(), format!("ort-sys is built with its feature `{feature}`, {FETCHES}")];
    assert_eq!(bound(", default-features = false")?, [outside.as_str()]);
    assert_eq!(bound(", default-features = false, features = [\"download-binaries\"]")?, on("download-binaries"));
    assert_eq!(bound("")?, on("copy-dylibs"));
    Ok(())
}

#[test]
fn a_crate_of_the_registry_replaced_by_a_folder_in_the_root_manifest_is_a_fault() -> Tested {
    let folder = tempdir()?;
    let root = folder.path().join("own");
    let manifest = "[package]\nname = \"own\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[workspace]\n\n[dependencies]\nitoa = \"1\"\n\n[patch.crates-io]\nitoa = { path = \"../elsewhere/itoa\" }\n";
    put(&root, "Cargo.toml", manifest)?;
    put(
        &root,
        "Cargo.lock",
        "version = 4\n\n[[package]]\nname = \"itoa\"\nversion = \"1.0.99\"\n\n[[package]]\nname = \"own\"\nversion = \"0.1.0\"\ndependencies = [\n \"itoa\",\n]\n",
    )?;
    put(&root, "src/lib.rs", "")?;
    put(
        folder.path(),
        "elsewhere/itoa/Cargo.toml",
        "[package]\nname = \"itoa\"\nversion = \"1.0.99\"\nedition = \"2021\"\n",
    )?;
    put(folder.path(), "elsewhere/itoa/src/lib.rs", "")?;
    put(&root, "supply-chain/config.toml", "")?;
    put(&root, "supply-chain/audits.toml", "")?;
    assert_eq!(faults(&chain(&root, 0)), [format!("itoa 1.0.99 {STRANGE}")]);
    Ok(())
}

#[test]
fn seven_days_are_counted_from_the_day_of_the_clock() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    workspace(root, &[PLAIN])?;
    put(root, "supply-chain/config.toml", "")?;
    let told = |date: &str| -> Result<Vec<String>, Box<dyn std::error::Error>> {
        let notes = format!("Published {date}. Read whole by one reader, without a finding.");
        put(
            root,
            "supply-chain/audits.toml",
            &format!("[[audits.plain]]\nversion = \"0.1.0\"\nnotes = \"{notes}\"\n"),
        )?;
        Ok(faults(&chain(root, 0)))
    };
    assert_eq!(told("2027-01-08")?, Vec::<String>::new());
    let young = "younger than 7 days at this commit: wait or pick an older release";
    assert_eq!(told("2027-01-09")?, [format!("audits.plain names publish date 2027-01-09, {young}")]);
    Ok(())
}

#[test]
fn a_release_without_a_date_is_a_fault_of_the_chain() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    put(
        root,
        "Cargo.toml",
        "[package]\nname = \"own\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[workspace]\n\n[dependencies]\nitoa = \"1\"\n",
    )?;
    let source = "registry+https://github.com/rust-lang/crates.io-index";
    put(
        root,
        "Cargo.lock",
        &format!(
            "version = 4\n\n[[package]]\nname = \"itoa\"\nversion = \"1.0.99\"\nsource = \"{source}\"\n\n[[package]]\nname = \"own\"\nversion = \"0.1.0\"\ndependencies = [\n \"itoa\",\n]\n"
        ),
    )?;
    put(root, "src/lib.rs", "")?;
    put(
        root,
        ".cargo/config.toml",
        "[source.crates-io]\nreplace-with = \"beside\"\n\n[source.beside]\ndirectory = \"beside\"\n",
    )?;
    put(root, "beside/itoa/Cargo.toml", "[package]\nname = \"itoa\"\nversion = \"1.0.99\"\nedition = \"2021\"\n")?;
    put(root, "beside/itoa/src/lib.rs", "")?;
    put(root, "beside/itoa/.cargo-checksum.json", "{\"files\":{}}")?;
    put(root, "supply-chain/config.toml", "")?;
    put(root, "supply-chain/audits.toml", "")?;
    assert_eq!(faults(&chain(root, 0)), [format!("itoa 1.0.99 {UNNAMED_DATE}")]);
    Ok(())
}

#[test]
fn an_approval_that_a_member_does_not_need_and_an_audit_without_a_date_are_faults_of_the_chain() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    workspace(root, &[Member { name: "sift-core", needs: &[], borrows: &[] }])?;
    put(root, "supply-chain/config.toml", "")?;
    let note = "Read whole by one reader, without a finding.";
    put(root, "supply-chain/audits.toml", &format!("[[audits.plain]]\nversion = \"0.1.0\"\nnotes = \"{note}\"\n"))?;
    let found = faults(&chain(root, 0));
    assert_eq!(found.first().map(String::as_str), Some(format!("audits.plain {MISSING_PUBLISH_DATE}").as_str()));
    let idle = "sift-core is approved for blake3 in the list SHIPPED of xtask/src/approved.rs and does not need it: take it off";
    assert_eq!(found.iter().filter(|fault| *fault == idle).count(), 1);
    Ok(())
}

const PLAIN: Member = Member { name: "plain", needs: &[], borrows: &[] };
const CARGO: Run = Run { program: "cargo", arguments: &["--version"], environment: &[], packages: &[] };
const UNKNOWN: Run =
    Run { program: "cargo", arguments: &["no-such-subcommand-for-the-gate"], environment: &[], packages: &[] };

fn vetted(root: &Path, run: Run) -> Heard {
    let step = Step { name: "vet", check: Check::Vetted(run) };
    heard(|say| step.passed(root, say))
}
#[test]
fn the_step_vet_judges_the_supply_chain_beside_what_the_tool_itself_says() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    workspace(root, &[PLAIN])?;
    let entries: Vec<String> = (0..exemptions::RECORDED)
        .map(|_| "[[exemptions.plain]]\nversion = \"0.1.0\"\ncriteria = \"safe-to-deploy\"\n".to_owned())
        .collect();
    let noted = entries.concat().replace("deploy\"\n", &format!("deploy\"\nnotes = \"{SAID}\"\n"));
    put(root, "supply-chain/config.toml", &noted)?;
    let one =
        "[[trusted.plain]]\ncriteria = \"safe-to-deploy\"\nuser-id = 1\nstart = \"2026-01-01\"\nend = \"2027-01-01\"\n";
    let trusted = one.repeat(exemptions::TRUSTED);
    put(root, "supply-chain/audits.toml", "")?;
    let fewer =
        format!("0 publishers are trusted and {} is recorded: {}", exemptions::TRUSTED, exemptions::FEWER_TRUSTED);
    assert_eq!(vetted(root, CARGO), fail(&[&fewer]));
    put(root, "supply-chain/audits.toml", &format!("{trusted}{one}"))?;
    let over = format!(
        "{} publishers are trusted and {} is recorded: {MORE}",
        exemptions::TRUSTED.saturating_add(1),
        exemptions::TRUSTED
    );
    assert_eq!(vetted(root, CARGO), fail(&[&over]));
    let wild = "[[wildcard-audits.plain]]\nwho = \"someone\"\ncriteria = \"safe-to-deploy\"\nuser-id = 1\n";
    put(root, "supply-chain/audits.toml", &format!("{trusted}{wild}"))?;
    assert_eq!(vetted(root, CARGO), fail(&[&format!("supply-chain/audits.toml {}", exemptions::WILDCARD)]));
    put(root, "supply-chain/audits.toml", &trusted)?;
    assert_eq!(vetted(root, CARGO), pass(&[]));
    assert_eq!(vetted(root, UNKNOWN), fail(&[COPIED]));
    put(
        root,
        "supply-chain/audits.toml",
        &format!("{trusted}[[audits.plain]]\nversion = \"0.1.0\"\nnotes = \"Published 2020-01-01. Read.\"\n"),
    )?;
    assert_eq!(vetted(root, CARGO), fail(&[&format!("audits.plain 0.1.0 {NO_SENTENCE}")]));
    put(
        root,
        "supply-chain/audits.toml",
        &format!(
            "{trusted}[[audits.gone]]\nversion = \"0.1.0\"\nnotes = \"Published 2020-01-01. Read whole by one reader, without a finding.\"\n"
        ),
    )?;
    assert_eq!(vetted(root, CARGO), fail(&[&format!("audits.gone 0.1.0 {}", xtask::audits::UNHELD_AUDIT)]));
    put(root, "supply-chain/audits.toml", &trusted)?;
    let one_more = format!("{noted}\n[[exemptions.plain]]\nversion = \"0.1.0\"\nnotes = \"{SAID}\"\n");
    put(root, "supply-chain/config.toml", &one_more)?;
    let recorded = exemptions::RECORDED;
    let more = format!("{} crates are exempted and {recorded} is recorded: {MORE}", recorded.saturating_add(1));
    assert_eq!(vetted(root, CARGO), fail(&[&more]));
    Ok(())
}
#[test]
fn a_file_of_the_supply_chain_that_is_missing_or_no_toml_and_a_graph_cargo_cannot_draw_fail() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    let first = || faults(&chain(root, 0)).into_iter().next().unwrap_or_default();
    let unjudged = "the supply chain cannot be judged: ";
    assert!(first().starts_with(&format!("{unjudged}supply-chain/config.toml cannot be read: ")));
    put(root, "supply-chain/config.toml", "no table")?;
    assert!(first().starts_with(&format!("{unjudged}supply-chain/config.toml cannot be read: ")));
    put(root, "supply-chain/config.toml", "")?;
    assert!(first().starts_with(&format!("{unjudged}supply-chain/audits.toml cannot be read: ")));
    put(root, "supply-chain/audits.toml", "")?;
    let held = unreadable(&root.join("supply-chain/audits.toml"))?;
    assert!(first().starts_with(&format!("{unjudged}supply-chain/audits.toml cannot be read: ")));
    assert_eq!(held.held(), cfg!(windows));
    drop(held);
    fs::remove_file(root.join("supply-chain/audits.toml"))?;
    put(root, "supply-chain/audits.toml", "")?;
    assert!(first().contains("Cargo.toml"));
    Ok(())
}

#[test]
fn a_policy_in_the_settings_of_the_audits_is_refused() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    workspace(root, &[Member { name: "sift-core", needs: &[], borrows: &[] }])?;
    put(root, "supply-chain/config.toml", "")?;
    put(root, "supply-chain/audits.toml", "")?;
    let before = faults(&chain(root, 0));
    put(root, "supply-chain/config.toml", "[policy.sift-core]\naudit-as-crates-io = false\n")?;
    let found = faults(&chain(root, 0));
    let more: Vec<&String> = found.iter().filter(|fault| !before.contains(fault)).collect();
    assert_eq!(more, [&format!("supply-chain/config.toml {}", exemptions::LOWERED)]);
    Ok(())
}
