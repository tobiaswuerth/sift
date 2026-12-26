use std::process::Command;

use sift_testkit::homes::bare;

const SHOWING: &[&str] = if cfg!(windows) { &["cmd", "/c", "set"] } else { &["env"] };
const OWN_OF_THE_SHELL: &[&str] = &["COMSPEC", "PATHEXT", "PROMPT"];

#[test]
fn a_bare_command_gets_what_the_system_needs_and_nothing_of_the_developer() -> Result<(), std::io::Error> {
    let [program, words @ ..] = SHOWING else { return Err(std::io::Error::other("a program that shows them")) };
    let mut command = Command::new(program);
    command.args(words).env("HARBOR_LEFT", "of the developer");
    let shown = bare(&mut command).output()?;
    let said = String::from_utf8_lossy(&shown.stdout).to_uppercase();
    let names: Vec<&str> = said.lines().filter_map(|line| line.split_once('=')).map(|(name, _)| name).collect();
    let needed = ["ORT_DISABLE_TELEMETRY", "SYSTEMROOT", "TEMP", "TMP", "TMPDIR"];
    let others = names.iter().filter(|name| !needed.contains(name) && !OWN_OF_THE_SHELL.contains(name));
    assert_eq!(others.collect::<Vec<_>>(), Vec::<&&str>::new());
    assert_eq!(names.contains(&"SYSTEMROOT"), cfg!(windows));
    Ok(())
}
