use std::fs;
use std::path::Path;

use sift_testkit::homes::HOME_VARIABLE;

use crate::common::{Tested, at, binary, command, json, quiet, refused, sandbox, sift, text};

const VERBATIM: &str = r"\\?\";
const PART: &str = "hhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhh";
const LINE: usize = 32_765;
const OTHER_ARGUMENTS: usize = "\"\"".len() + " --home ".len() + " collections".len();

#[test]
fn an_engine_that_cannot_be_started_says_so_and_exits_with_one() -> Tested {
    if !cfg!(windows) {
        return Ok(());
    }
    let kit = sandbox()?;
    let program = text(&binary()).len();
    let prefix = format!("{VERBATIM}{}", text(&kit.root));
    let remaining = LINE.saturating_sub(program + OTHER_ARGUMENTS + prefix.len());
    let rest = "h".repeat((remaining % (PART.len() + 1)).saturating_sub(1));
    let parts = [vec![PART; remaining / (PART.len() + 1)], vec![rest.as_str()]].concat();
    let home = format!("{prefix}\\{}", parts.join("\\"));
    let (code, said) = refused(&command(Some(Path::new(&home)), &["collections"]).output()?);
    assert_eq!(code, Some(1));
    assert!(said.starts_with("sift: the engine could not be started: "), "{said}");
    Ok(())
}

#[test]
fn a_whole_number_of_seconds_is_the_idle_time_and_anything_else_is_refused() -> Tested {
    let kit = sandbox()?;
    let mut soon = command(Some(&kit.home), &["collections"]);
    let (code, said) = refused(&soon.env("SIFT4_IDLE_S", "soon").output()?);
    assert_eq!(code, Some(1));
    assert_eq!(said, "sift: SIFT4_IDLE_S is `soon`: give whole seconds, as 3600 (invalid digit found in string)");
    let mut empty = command(Some(&kit.home), &["collections"]);
    let listed = json(&empty.env("SIFT4_IDLE_S", "").output()?)?;
    assert_eq!(at(&listed, "/collections"), serde_json::json!([]));
    Ok(())
}

#[test]
fn the_cuda_toolkit_folders_join_the_search_path_of_the_engine_or_are_refused() -> Tested {
    let kit = sandbox()?;
    let toolkit = kit.root.join("toolkit");
    fs::create_dir_all(toolkit.join("bin"))?;
    let mut set = command(Some(&kit.home), &["serve", "--idle", "1"]);
    let stopped = json(&set.env("CUDA_PATH", &toolkit).output()?)?;
    assert_eq!(at(&stopped, "/stopped"), serde_json::json!(text(&kit.home)));
    let mut broken = command(Some(&kit.home), &["serve", "--idle", "0"]);
    let bad_path = if std::env::consts::OS == "windows" { "a\"b" } else { "a:b" };
    let (code, said) = refused(&broken.env("CUDA_PATH", bad_path).output()?);
    assert_eq!(code, Some(1));
    assert!(said.starts_with("sift: path segment contains"), "{said}");
    Ok(())
}

#[test]
fn a_sealed_environment_names_no_home_so_the_program_asks_for_one() -> Tested {
    let (code, said) = refused(&command(None, &["collections"]).output()?);
    assert_eq!(code, Some(1));
    assert_eq!(said, format!("sift: no home folder is known: give --home or set {HOME_VARIABLE}"));
    Ok(())
}

#[test]
fn only_a_refused_breakaway_is_tried_again_without_it() {
    let refused = Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied));
    let broken = Err(std::io::Error::from(std::io::ErrorKind::NotFound));
    assert!(sift_cli::start::retried(&refused));
    assert!(!sift_cli::start::retried(&broken));
    assert!(!sift_cli::start::retried(&Ok(())));
}

#[test]
fn a_whole_number_of_milliseconds_is_the_deadline_of_a_search_that_names_none() -> Tested {
    let kit = sandbox()?;
    let mut soon = command(Some(&kit.home), &["collections"]);
    let (code, said) = refused(&soon.env("SIFT4_DEADLINE_MS", "soon").output()?);
    assert_eq!(code, Some(1));
    assert_eq!(
        said,
        "sift: SIFT4_DEADLINE_MS is `soon`: give whole milliseconds, as 100 (invalid digit found in string)"
    );
    sift(&kit.home, &["add", "notes", &text(&kit.notes)])?;
    let mut hasty = command(Some(&kit.home), &["sync", "--wait", "words"]);
    json(&hasty.env("SIFT4_DEADLINE_MS", "0").output()?)?;
    let mut late = command(Some(&kit.home), &["search", "amber"]);
    let answer = json(&late.env("SIFT4_DEADLINE_MS", "0").output()?)?;
    assert_eq!(at(&answer, "/partial"), serde_json::json!("the deadline passed before the answer was whole"));
    quiet(&kit.home)?;
    Ok(())
}
