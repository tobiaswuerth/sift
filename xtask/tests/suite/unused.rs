use tempfile::tempdir;
use xtask::processes::Run;
use xtask::steps::{Check, Step};

use crate::steps::passed;
use crate::{Tested, fail, failure, pass, repository};

const UNSEARCHED: &str = "the search for unused dependencies left out what it could not read, so its verdict covers less \
                      than the workspace: mend what it names above";

const fn searching(arguments: &'static [&'static str]) -> Step {
    Step { name: "unused", check: Check::Unused(Run::plain("git", arguments)) }
}

#[test]
fn a_search_that_could_not_read_a_manifest_fails_though_its_tool_ends_well() -> Tested {
    let folder = tempdir()?;
    repository(folder.path())?;
    let told = searching(&[
        "-c",
        "alias.told=!echo 'Good job!'; echo 'error when handling one/Cargo.toml: TOML parse error' >&2; :",
        "told",
    ]);
    let error = "error when handling one/Cargo.toml: TOML parse error";
    assert_eq!(passed(&told, folder.path()), fail(&["Good job!", error, UNSEARCHED]));
    Ok(())
}

#[test]
fn a_search_passes_when_its_tool_ends_well_without_an_error_and_fails_with_what_it_found() -> Tested {
    let folder = tempdir()?;
    repository(folder.path())?;
    let sound = searching(&["-c", "alias.told=!echo \"The log is $RUST_LOG.\"; echo >&2; :", "told"]);
    assert_eq!(passed(&sound, folder.path()), pass(&["The log is off.", ""]));
    let found = searching(&["-c", "alias.told=!echo 'one -- one/Cargo.toml:'; exit 1; :", "told"]);
    assert_eq!(passed(&found, folder.path()), fail(&["one -- one/Cargo.toml:"]));
    let absent = Step { name: "unused", check: Check::Unused(Run::plain("no-such-program-for-the-gate", &[])) };
    let why = failure(std::process::Command::new("no-such-program-for-the-gate").status());
    let said = format!("no-such-program-for-the-gate did not start: {why}");
    assert_eq!(passed(&absent, folder.path()), fail(&[said.as_str()]));
    Ok(())
}
