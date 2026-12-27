use std::fs;
use std::io;
use std::path::Path;

use tempfile::tempdir;

use xtask::audits::{self, MISSING_PUBLISH_DATE, NO_SENTENCE, Reviewed, UNNAMED_DATE, aged, dated, read, sentences};
use xtask::census::{Dependency, Origin};

use crate::{Tested, failure};

const TODAY: u64 = 20_807;

fn reviewed(notes: &str) -> Reviewed {
    Reviewed { name: "one".to_owned(), version: "0.1.0".to_owned(), notes: notes.to_owned() }
}

fn check(notes: &str) -> Vec<String> {
    dated(&[reviewed(notes)], &[], TODAY)
}

#[test]
fn an_audit_entry_needs_its_publish_date_and_one_at_least_a_week_old() {
    let young = |date: &str| {
        let advice = "younger than 7 days at this commit: wait or pick an older release";
        [format!("audits.one names publish date {date}, {advice}")]
    };
    let unread = |date: &str| [format!("audits.one names an unreadable publish date `{date}`: use YYYY-MM-DD")];
    assert_eq!(check("Published 2026-12-13. Read in full."), Vec::<String>::new());
    assert_eq!(check("Published 2026-11-30. Read in full."), Vec::<String>::new());
    assert_eq!(check("Published 2024-02-29. Read in full."), Vec::<String>::new());
    assert_eq!(check("Published 2026-12-14. Read in full."), young("2026-12-14"));
    assert_eq!(check("Published 2027-01-14. Read in full."), young("2027-01-14"));
    assert_eq!(check("Read in full."), [format!("audits.one {MISSING_PUBLISH_DATE}")]);
    assert_eq!(check("Published 2026"), [format!("audits.one {MISSING_PUBLISH_DATE}")]);
    assert_eq!(check("Published 2026-13-40. Read."), unread("2026-13-40"));
    assert_eq!(check("Published 2026-12-40. Read."), unread("2026-12-40"));
    assert_eq!(check("Published 2026-12-14-x. Read."), unread("2026-12-14-x"));
    assert_eq!(check("Published 1969-12-14. Read."), unread("1969-12-14"));
}

#[test]
fn a_clock_before_1970_lets_no_date_pass() {
    let shown = dated(&[reviewed("Published 1970-01-01. Read in full.")], &[], 0);
    let advice = "younger than 7 days at this commit: wait or pick an older release";
    assert_eq!(shown, [format!("audits.one names publish date 1970-01-01, {advice}")]);
}

struct Release {
    version: &'static str,
    at: &'static str,
}

fn indexed(cargo: &Path, shelf: &str, name: &str, releases: &[Release]) -> io::Result<()> {
    let folder = cargo.join("registry/index/made-up-1/.cache").join(shelf);
    fs::create_dir_all(&folder)?;
    let mut held = b"\x03\x02\0\0\0etag: \"made up\"\0".to_vec();
    for Release { version, at } in releases {
        let dated = if at.is_empty() { String::new() } else { format!(",\"pubtime\":\"{at}\"") };
        held.extend(format!("{version}\0{{\"name\":\"{name}\",\"vers\":\"{version}\"{dated}}}\0").into_bytes());
    }
    fs::write(folder.join(name.to_lowercase()), held)
}

fn dependency(cargo: &Path, name: &str, version: &str) -> Dependency {
    Dependency {
        name: name.to_owned(),
        version: version.to_owned(),
        folder: cargo.join(format!("registry/src/made-up-1/{name}-{version}")),
        origin: Origin::Registry,
        script: false,
        compiled: false,
    }
}

#[test]
fn every_release_from_the_registry_is_a_week_old_by_the_registrys_own_date_whoever_vouches_for_it() -> Tested {
    let folder = tempdir()?;
    let cargo = folder.path();
    let old = Release { version: "1.0.0", at: "2026-12-13T23:59:59Z" };
    let new = Release { version: "1.0.1", at: "2026-12-14T00:00:00Z" };
    indexed(cargo, "1", "a", &[old, new])?;
    indexed(cargo, "2", "ab", &[Release { version: "2.0.0", at: "2020-01-01T00:00:00Z" }])?;
    indexed(cargo, "3/a", "abc", &[Release { version: "3.0.0", at: "2020-01-01T00:00:00Z" }])?;
    indexed(cargo, "ab/cd", "AbCd", &[Release { version: "4.0.0+spec-1", at: "2020-01-01T00:00:00Z" }])?;
    let passing = [
        dependency(cargo, "a", "1.0.0"),
        dependency(cargo, "ab", "2.0.0"),
        dependency(cargo, "abc", "3.0.0"),
        dependency(cargo, "AbCd", "4.0.0+spec-1"),
    ];
    assert_eq!(aged(&passing, TODAY), Vec::<String>::new());
    let advice = "less than 7 days ago: wait, or pick an older release";
    assert_eq!(
        aged(&[dependency(cargo, "a", "1.0.1")], TODAY),
        [format!("a 1.0.1 was published on 2026-12-14, {advice}")]
    );
    Ok(())
}

#[test]
fn a_release_whose_date_the_index_does_not_name_is_a_fault_and_a_member_is_asked_for_none() -> Tested {
    let folder = tempdir()?;
    let cargo = folder.path();
    let undated = Release { version: "1.0.0", at: "" };
    indexed(cargo, "on/ce", "oncely", &[undated, Release { version: "1.0.1", at: "yesterday" }])?;
    let of = |version: &str| [format!("oncely {version} {UNNAMED_DATE}")];
    assert_eq!(aged(&[dependency(cargo, "oncely", "1.0.0")], TODAY), of("1.0.0"));
    assert_eq!(aged(&[dependency(cargo, "oncely", "1.0.1")], TODAY), of("1.0.1"));
    assert_eq!(aged(&[dependency(cargo, "oncely", "9.9.9")], TODAY), of("9.9.9"));
    assert_eq!(aged(&[dependency(cargo, "nowhere", "1.0.0")], TODAY), [format!("nowhere 1.0.0 {UNNAMED_DATE}")]);
    let member = Dependency { origin: Origin::Member, ..dependency(cargo, "nowhere", "1.0.0") };
    assert_eq!(aged(&[member], TODAY), Vec::<String>::new());
    Ok(())
}

#[test]
fn a_date_typed_into_an_audit_is_the_one_the_registry_names() -> Tested {
    let folder = tempdir()?;
    let cargo = folder.path();
    let earlier = Release { version: "0.0.9", at: "2026-10-01T10:00:00Z" };
    indexed(cargo, "3/o", "one", &[earlier, Release { version: "0.1.0", at: "2026-11-01T10:00:00Z" }])?;
    let held = [dependency(cargo, "one", "0.1.0")];
    assert_eq!(dated(&[reviewed("Published 2026-11-01. Read.")], &held, TODAY), Vec::<String>::new());
    let typed = [reviewed("Published 2026-10-01. Read.")];
    let said = "audits.one names publish date 2026-10-01, and the registry says 2026-11-01 of 0.1.0: mend the note";
    assert_eq!(dated(&typed, &held, TODAY), [said]);
    let delta = Reviewed { version: "0.0.8 -> 0.0.9".to_owned(), ..reviewed("Published 2026-11-01. Read.") };
    let of_delta = "audits.one names publish date 2026-11-01, and the registry says 2026-10-01 of 0.0.9: mend the note";
    assert_eq!(dated(&[delta], &held, TODAY), [of_delta]);
    let unknown = Reviewed { version: "7.0.0".to_owned(), ..reviewed("Published 2026-11-01. Read.") };
    assert_eq!(dated(&[unknown], &held, TODAY), Vec::<String>::new());
    Ok(())
}

#[test]
fn an_audit_says_after_its_date_what_was_read() {
    let audit = |notes: &str| sentences(&[reviewed(notes)]);
    assert_eq!(audit("Published 2026-12-01. Macro and iterator additions; no unsafe."), Vec::<String>::new());
    assert_eq!(audit("Published 2026-12-01. Read."), [format!("audits.one 0.1.0 {NO_SENTENCE}")]);
    assert_eq!(audit("Published 2026-12-01."), [format!("audits.one 0.1.0 {NO_SENTENCE}")]);
}

#[test]
fn both_files_are_read_entry_by_entry_and_text_that_is_no_toml_is_an_error() -> Tested {
    let text = "[[exemptions.one]]\nversion = \"1.0.0\"\ncriteria = \"safe-to-deploy\"\nnotes = \"Why.\"\n\n[[exemptions.one]]\nversion = \"2.0.0\"\ncriteria = \"safe-to-run\"\n\n[[exemptions.two]]\ndelta = \"1.0.0 -> 1.1.0\"\n";
    let shown = |entries: &[Reviewed]| -> Vec<String> {
        entries.iter().map(|entry| format!("{} {} {}", entry.name, entry.version, entry.notes)).collect()
    };
    assert_eq!(shown(&read(text, "exemptions")?), ["one 1.0.0 Why.", "one 2.0.0 ", "two 1.0.0 -> 1.1.0 "]);
    assert_eq!(shown(&audits::read(text, "audits")?), Vec::<String>::new());
    assert!(failure(read("no table", "exemptions")).contains("expected"));
    Ok(())
}
