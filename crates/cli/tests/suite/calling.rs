use std::fs;
use std::iter::once;
use std::process::{Command, Output};

use serde_json::json;
use sift_testkit::homes;

use crate::rig::{
    Sandbox, Tested, agent_of, at, binary, command, hinted, json, led, quiet, refused, sandbox, sift, text,
};

fn run_as_printed(kit: &Sandbox, call: &str) -> Result<Output, Box<dyn std::error::Error>> {
    let (shell, flags, name) =
        if cfg!(windows) { ("cmd", ["/D", "/C"], "call.cmd") } else { ("sh", ["-e", "-u"], "call") };
    let elsewhere = kit.root.join("elsewhere");
    fs::create_dir_all(&elsewhere)?;
    let script = elsewhere.join(name);
    fs::write(&script, format!("{}{call}\n", if cfg!(windows) { "@" } else { "" }))?;
    let program = binary();
    let beside = program.parent().ok_or("a folder")?.to_path_buf();
    let known = std::env::var_os("PATH").unwrap_or_default();
    let path = std::env::join_paths(once(beside).chain(std::env::split_paths(&known)))?;
    let mut command = Command::new(shell);
    homes::sealed(&mut command).env("SIFT4_IDLE_S", "20").env("SIFT4_AGENT", agent_of(&kit.home)).env("PATH", path);
    Ok(command.args(flags).arg(script).current_dir(elsewhere).output()?)
}

#[test]
fn a_next_call_that_is_run_as_printed_reaches_the_home_it_speaks_of() -> Tested {
    let mut kit = sandbox()?;
    kit.home = kit.root.join(if cfg!(windows) { "harbor home" } else { "harbor `home` $HOME \"1\" \\" }).join("");
    let added = json(&sift(&kit.home, &["add", "notes", &text(&kit.notes)])?)?;
    let call = at(&added, "/next").as_str().ok_or("a call")?.to_owned();
    assert!(call.starts_with("sift --home \"") && call.ends_with("\" sync notes"), "{call}");
    let synced = json(&run_as_printed(&kit, &call)?)?;
    assert_eq!(at(&synced, "/synced/0/added"), json!(2));
    quiet(&kit.home)?;
    let moved = kit.root.join("moved");
    fs::rename(&kit.notes, &moved)?;
    let notice = json(&sift(&kit.home, &["move", "notes", &text(&moved)])?)?;
    assert_eq!(at(&notice, "/next"), json!(call));
    assert_eq!(at(&json(&run_as_printed(&kit, &call)?)?, "/synced/0/unchanged"), json!(2));
    quiet(&kit.home)?;
    Ok(())
}

#[test]
fn a_home_written_from_where_the_caller_stands_is_named_in_full() -> Tested {
    let kit = sandbox()?;
    let notes = text(&kit.notes);
    let mut near = command(None, &["--home", "home", "add", "notes", &notes]);
    near.env("SIFT4_AGENT", agent_of(&kit.home));
    let added = json(&near.current_dir(&kit.root).output()?)?;
    assert_eq!(at(&added, "/next"), json!(format!("{} sync notes", led(&kit.home))));
    Ok(())
}

#[test]
fn a_home_that_a_plain_call_finds_by_itself_is_not_named() -> Tested {
    let kit = sandbox()?;
    let notes = text(&kit.notes);
    let next = |home, usual, name| {
        let mut adding = command(home, &["add", name, &notes]);
        adding.env("SIFT4_AGENT", agent_of(&kit.home));
        json(&homes::environment(&mut adding, usual).output()?).map(|added| added.pointer("/next").cloned())
    };
    let other = kit.root.join("other");
    assert_eq!(next(None, &kit.home, "one")?, Some(json!("sift sync one")));
    assert_eq!(next(Some(kit.home.as_path()), &kit.home, "two")?, Some(json!("sift sync two")));
    assert_eq!(next(Some(kit.home.as_path()), &other, "three")?, Some(json!(format!("{} sync three", led(&kit.home)))));
    Ok(())
}

#[test]
fn an_error_that_advises_a_call_says_how_calls_for_this_home_begin() -> Tested {
    let kit = sandbox()?;
    let said = "sift: there is no collection yet: add one with `sift add NAME FOLDER`";
    let searched = sift(&kit.home, &["search", "amber"])?;
    assert_eq!(refused(&searched), (Some(1), hinted(said, &kit.home)));
    quiet(&kit.home)?;
    let mut usual = command(None, &["search", "amber"]);
    usual.env("SIFT4_AGENT", agent_of(&kit.home));
    assert_eq!(refused(&homes::environment(&mut usual, &kit.home).output()?), (Some(1), said.to_owned()));
    quiet(&kit.home)?;
    let unknown = sift(&kit.home, &["remove", "notes"])?;
    assert_eq!(refused(&unknown), (Some(1), "sift: there is no collection `notes`".to_owned()));
    let absent = refused(&sift(&kit.home, &["model", "voyage-4-nano"])?).1;
    assert!(absent.contains("only `sift setup` downloads: it brings the "), "{absent}");
    assert!(absent.ends_with(&hinted("", &kit.home)), "{absent}");
    Ok(())
}

#[test]
fn an_answer_that_advises_a_call_is_followed_by_the_same_line_and_one_that_quotes_a_note_is_not() -> Tested {
    let kit = sandbox()?;
    fs::write(kit.notes.join("howto.md"), "# How to\n\nRun `sift sync` after a change of the lantern list.\n")?;
    json(&sift(&kit.home, &["add", "notes", &text(&kit.notes)])?)?;
    json(&sift(&kit.home, &["sync", "--wait", "words"])?)?;
    let found = sift(&kit.home, &["search", "lantern"])?;
    assert!(String::from_utf8_lossy(&found.stdout).contains("`sift sync`"), "{found:?}");
    assert_eq!(refused(&found), (Some(0), String::new()));
    quiet(&kit.home)?;
    fs::remove_file(kit.home.join("sift.toml"))?;
    let status = sift(&kit.home, &["status"])?;
    assert_eq!(at(&json(&status)?, "/held/0/name"), json!("notes"));
    let (code, told) = refused(&status);
    assert_eq!((code, format!("\n{told}")), (Some(0), hinted("", &kit.home)));
    Ok(())
}

#[test]
fn the_door_and_the_engine_name_the_call_that_serves_and_the_one_that_stops_them() -> Tested {
    let kit = sandbox()?;
    let opened = json(&sift(&kit.home, &["door", "127.0.0.1:0"])?)?;
    assert_eq!([at(&opened, "/next"), at(&opened, "/note")], [json!(format!("{} serve", led(&kit.home))), json!(null)]);
    let closed = json(&sift(&kit.home, &["door", "--off"])?)?;
    assert_eq!([at(&closed, "/next"), at(&closed, "/note")], [json!(null), json!(null)]);
    let (code, said) = refused(&sift(&kit.home, &["serve", "--idle", "0"])?);
    let wanted = format!("sift: serving {}; network door closed; stop with `{} stop`", text(&kit.home), led(&kit.home));
    assert_eq!((code, said), (Some(0), wanted));
    Ok(())
}
