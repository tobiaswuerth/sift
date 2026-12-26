use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Output;
use std::sync::{Arc, Mutex};

use sift_cli::start::{Launcher, engine_start};
use sift_core::held::locked;
use sift_core::time::Clock;
use sift_engine::home::Home;
use sift_store::disk::Disk;
use sift_testkit::clock::Still;
use sift_testkit::homes::HOME_VARIABLE;
#[cfg(unix)]
use sift_testkit::programs::{PROGRAM_AS_INPUT, vanished};

#[cfg(unix)]
use crate::rig::command_of;
use crate::rig::{Sandbox, Tested, at, binary, command, json, quiet, refused, sandbox, sift, text};

#[cfg(windows)]
const VERBATIM: &str = r"\\?\";
#[cfg(windows)]
const PART: &str = "hhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhh";
#[cfg(windows)]
const PARTED: usize = PART.len() + "\\".len();
#[cfg(windows)]
const LINE: usize = 32_765;
#[cfg(windows)]
const OTHER_ARGUMENTS: usize = "\"\"".len() + " --home ".len() + " collections".len();

#[cfg(windows)]
fn without_an_engine(kit: &Sandbox) -> Result<Output, std::io::Error> {
    let program = text(&binary()).len();
    let prefix = format!("{VERBATIM}{}", text(&kit.root));
    let remaining = LINE.saturating_sub([program, OTHER_ARGUMENTS, prefix.len()].iter().sum());
    let rest = "h".repeat((remaining % PARTED).saturating_sub(1));
    let parts = [vec![PART; remaining / PARTED], vec![rest.as_str()]].concat();
    let home = format!("{prefix}\\{}", parts.join("\\"));
    command(Some(Path::new(&home)), &["collections"]).output()
}

#[cfg(unix)]
fn without_an_engine(kit: &Sandbox) -> Result<Output, std::io::Error> {
    let program = vanished(&binary(), &kit.root)?;
    command_of(Path::new(PROGRAM_AS_INPUT), Some(&kit.home), &["collections"]).stdin(program).output()
}

#[test]
fn an_engine_that_cannot_be_started_says_so_and_exits_with_one() -> Tested {
    let kit = sandbox()?;
    let (code, said) = refused(&without_an_engine(&kit)?);
    assert_eq!(code, Some(1));
    assert!(said.starts_with("sift: the engine could not be started: "), "{said}");
    Ok(())
}

fn launched(idle: Option<u64>, deadline: Option<u64>) -> Result<Vec<Vec<String>>, Box<dyn std::error::Error>> {
    launched_over(None, idle, deadline)
}

fn launched_over(
    written: Option<(&str, &str)>,
    idle: Option<u64>,
    deadline: Option<u64>,
) -> Result<Vec<Vec<String>>, Box<dyn std::error::Error>> {
    let folder = tempfile::tempdir()?;
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let home = Home::new(&folder.path().join("home"), Arc::new(Disk::from(Arc::clone(&clock))), clock);
    if let Some((name, held)) = written {
        home.put(name, held.as_bytes())?;
    }
    let seen: Arc<Mutex<Vec<Vec<String>>>> = Arc::new(Mutex::new(Vec::new()));
    let recording = Arc::clone(&seen);
    let named = text(&home.folder);
    let launch: Launcher = Arc::new(move |program: &Path, arguments: &[OsString]| {
        let given = arguments.iter().map(|argument| argument.to_string_lossy().into_owned());
        let shown = given.map(|argument| if argument == named { "the-home".to_owned() } else { argument });
        locked(&recording).push(std::iter::once(text(program)).chain(shown).collect());
        Ok(())
    });
    engine_start(PathBuf::from("sift-for-the-test"), idle, deadline, launch)(&home)?;
    Ok(locked(&seen).clone())
}

fn idling(seconds: &str) -> Vec<Vec<String>> {
    vec![["sift-for-the-test", "--home", "the-home", "serve", "--idle", seconds].map(str::to_owned).to_vec()]
}

#[test]
fn the_idle_time_of_the_settings_is_given_to_a_started_engine_unless_the_environment_names_one() -> Tested {
    let written = Some(("sift.toml", "[engine]\nidle_minutes = 7\n"));
    assert_eq!(launched_over(written, None, None)?, idling("420"));
    assert_eq!(launched_over(written, Some(20), None)?, idling("20"));
    assert_eq!(launched_over(Some(("sift.toml", "not toml")), None, None)?, idling("300"));
    Ok(())
}

#[test]
fn a_home_with_an_earlier_configuration_starts_no_engine() -> Tested {
    let refused = launched_over(Some(("sift.json", "{}")), None, None).err().ok_or("a fault")?.to_string();
    let advice = "`sift.json`, the configuration of an earlier sift 4: delete that file, then add each collection again \
                  under its old name and source with `sift add NAME FOLDER`; no store has been erased";
    assert_eq!(refused.split_once(" holds ").map(|(_, said)| said), Some(advice));
    Ok(())
}

#[test]
fn a_command_starts_its_engine_to_end_after_five_idle_minutes_unless_told_otherwise() -> Tested {
    let plain = ["sift-for-the-test", "--home", "the-home", "serve", "--idle", "300"];
    assert_eq!(launched(None, None)?, [plain.map(str::to_owned).to_vec()]);
    let told = ["sift-for-the-test", "--home", "the-home", "serve", "--idle", "20", "--deadline", "100"];
    assert_eq!(launched(Some(20), Some(100))?, [told.map(str::to_owned).to_vec()]);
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
fn a_sealed_environment_names_no_home_so_the_program_asks_for_one() -> Tested {
    let (code, said) = refused(&command(None, &["collections"]).output()?);
    assert_eq!(code, Some(1));
    assert_eq!(said, format!("sift: no home folder is known: give --home or set {HOME_VARIABLE}"));
    Ok(())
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
