use tempfile::tempdir;

use xtask::audits::{self, MISSING_PUBLISH_DATE};

use crate::{Tested, put};

const TODAY: u64 = 20_807;

fn check(notes: &str) -> Vec<String> {
    let folder = tempdir().ok();
    let Some(folder) = folder else { return vec!["no temp folder".to_owned()] };
    let text = format!(
        "[[audits.one]]\nwho = \"sift reviewer\"\ncriterion = \"safe-to-deploy\"\nversion = \"0.1.0\"\nnotes = \"{notes}\"\n"
    );
    if put(folder.path(), "supply-chain/audits.toml", &text).is_err() {
        return vec!["no file".to_owned()];
    }
    audits::faults_at(folder.path(), TODAY)
}

#[test]
fn an_audit_entry_needs_its_publish_date_and_one_at_least_a_week_old() {
    assert_eq!(check("Published 2026-12-13. Read in full."), Vec::<String>::new());
    assert_eq!(check("Published 2026-12-14. Read in full.").len(), 1);
    assert_eq!(check("Read in full."), [format!("audits.one {MISSING_PUBLISH_DATE}")]);
    assert_eq!(check("Published 2026-13-40. Read.").len(), 1);
    assert_eq!(check("Published 2026-12-40. Read.").len(), 1);
    assert_eq!(check("Published 2026-12-14-x. Read.").len(), 1);
    assert_eq!(check("Published 1969-12-14. Read.").len(), 1);
}

#[test]
fn a_missing_audits_file_is_no_fault_and_invalid_toml_is_one() -> Tested {
    let folder = tempdir()?;
    assert_eq!(audits::faults_at(folder.path(), TODAY), Vec::<String>::new());
    put(folder.path(), "supply-chain/audits.toml", "not a table")?;
    assert_eq!(audits::faults_at(folder.path(), TODAY).len(), 1);
    Ok(())
}
