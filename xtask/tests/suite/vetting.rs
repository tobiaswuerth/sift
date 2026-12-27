use std::fs;
use std::path::Path;

use tempfile::tempdir;
use xtask::processes::{Run, USUAL, command};
use xtask::stamp::Sight;
use xtask::steps::{BAR, Check};
use xtask::vetting::{self, COPIED};

use crate::{Heard, Tested, fail, failure, heard, pass, put};

const CONFIG: &str = "\n# cargo-vet config file\n\n[cargo-vet]\nversion = \"0.10\"\n";
const AUDITS: &str = "\n# cargo-vet audits file\n\n[audits]\n";
const IMPORTS: &str = "\n# cargo-vet imports lock\n";

fn vet() -> Option<Run> {
    let found = BAR.iter().find(|step| step.name == "vet").map(|step| match &step.check {
        Check::Vetted(run) | Check::Command(run) => Some(Run { ..*run }),
        Check::Dependencies(_)
        | Check::Unused(_)
        | Check::Advisories(_)
        | Check::Tests(_)
        | Check::Build(_)
        | Check::Told(_)
        | Check::Linux(_)
        | Check::Mutants(_)
        | Check::Attack(_)
        | Check::Package(_) => None,
    });
    found.flatten()
}

fn vetted(root: &Path) -> Result<Heard, Box<dyn std::error::Error>> {
    let run = vet().ok_or("the bar has a step that vets")?;
    Ok(heard(|say| vetting::vetted(&mut command(&run, root), root, USUAL, say)))
}

fn vetted_project(root: &Path) -> Tested {
    crate::repository(root)?;
    put(root, "Cargo.toml", "[package]\nname = \"sample\"\nversion = \"0.1.0\"\nedition = \"2024\"\n")?;
    put(root, "Cargo.lock", "version = 4\n\n[[package]]\nname = \"sample\"\nversion = \"0.1.0\"\n")?;
    put(root, "src/lib.rs", "")?;
    put(root, ".gitignore", "/target\n")?;
    put(root, "supply-chain/config.toml", CONFIG)?;
    put(root, "supply-chain/audits.toml", AUDITS)?;
    put(root, "supply-chain/imports.lock", IMPORTS)?;
    Ok(())
}

#[test]
fn the_vetting_leaves_every_file_of_the_tree_as_it_lies_though_its_tool_writes_its_store_anew() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    vetted_project(root)?;
    put(root, "target/vet-store/config.toml", "left by a run before, and no store")?;
    put(root, "target/vet-store/gone/audits.toml", "left by a run before")?;
    let before = Sight::taken(root, &crate::judge())?;
    assert_eq!(vetted(root)?, pass(&[]));
    assert_eq!(Sight::taken(root, &crate::judge())?.since(&before), Vec::<String>::new());
    assert_eq!(fs::read_to_string(root.join("target/vet-store/audits.toml"))?.trim(), AUDITS.trim());
    assert!(!root.join("target/vet-store/gone").exists());
    Ok(())
}

#[test]
fn a_vetting_that_fails_says_that_it_read_a_copy_so_that_the_audits_themselves_are_mended() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    vetted_project(root)?;
    put(root, "supply-chain/audits.toml", "[audits]\nnot = sorted\n")?;
    assert_eq!(vetted(root)?, fail(&[COPIED]));
    Ok(())
}

#[test]
fn a_store_that_cannot_be_copied_fails_the_step_before_it_runs() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    vetted_project(root)?;
    fs::remove_dir_all(root.join("supply-chain"))?;
    let why = failure(xtask::files::walked(root, "supply-chain"));
    let said = format!("the audits under supply-chain cannot be copied: {why}");
    assert_eq!(vetted(root)?, fail(&[said.as_str()]));
    Ok(())
}

#[test]
fn a_store_of_a_run_before_that_cannot_be_cleared_away_is_what_the_step_names() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    vetted_project(root)?;
    put(root, "target/vet-store", "a file where the copy has its folder")?;
    let why = failure(fs::remove_dir_all(root.join("target/vet-store")));
    let said = format!("the audits under supply-chain cannot be copied: {why}");
    assert_eq!(vetted(root)?, fail(&[said.as_str()]));
    Ok(())
}
