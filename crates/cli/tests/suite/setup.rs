use std::fs;
use std::path::Path;
use std::process::Output;

use serde_json::{Value, json};

use crate::rig::{Sandbox, Tested, at, hits, json as shown, refused, sandbox, sift, text};

pub(crate) fn lines(output: &Output) -> Result<Vec<Value>, serde_json::Error> {
    String::from_utf8_lossy(&output.stdout).lines().map(serde_json::from_str).collect()
}

pub(crate) fn set_up(kit: &Sandbox, more: &[&str]) -> Result<Output, std::io::Error> {
    let notes = format!("notes={}", text(&kit.notes));
    let words = ["setup", "--collection", &notes, "--route", "cpu", "--model", "none", "--ranker", "none"];
    sift(&kit.home, &[&words, more].concat())
}

fn settings(home: &Path) -> Result<String, std::io::Error> {
    fs::read_to_string(home.join("sift.toml"))
}

#[test]
fn a_new_home_without_a_terminal_is_refused_with_every_flag_that_is_missing_and_nothing_is_made() -> Tested {
    let kit = sandbox()?;
    let all = "sift: nobody is here to ask, and nothing was changed: give --collection NAME=FOLDER, --route ROUTE, \
               --model PACKAGE, --ranker PACKAGE (each may be `none` but the route), or --defaults";
    assert_eq!(refused(&sift(&kit.home, &["setup"])?), (Some(1), all.to_owned()));
    let some = "sift: nobody is here to ask, and nothing was changed: give --route ROUTE, --ranker PACKAGE (each may \
                be `none` but the route), or --defaults";
    let given = sift(&kit.home, &["setup", "--collection", "none", "--model", "none"])?;
    assert_eq!(refused(&given), (Some(1), some.to_owned()));
    assert!(!kit.home.exists());
    Ok(())
}

#[test]
fn a_second_run_says_what_is_there_and_changes_nothing() -> Tested {
    let kit = sandbox()?;
    set_up(&kit, &[])?;
    let before = settings(&kit.home)?;
    let source = text(&kit.notes);
    let told = [
        json!({"step": "collection", "name": "notes", "source": source, "state": "kept"}),
        json!({"step": "route", "route": "cpu", "state": "kept"}),
        json!({"step": "model", "package": null, "state": "kept"}),
        json!({"step": "ranker", "package": null, "state": "kept"}),
        json!({"step": "ready", "ready": true, "missing": [], "next": null}),
    ];
    for again in [sift(&kit.home, &["setup"])?, set_up(&kit, &[])?, sift(&kit.home, &["setup", "--defaults"])?] {
        assert_eq!((lines(&again)?, again.status.code()), (told.to_vec(), Some(0)));
    }
    assert_eq!(settings(&kit.home)?, before);
    Ok(())
}

#[test]
fn one_changed_answer_changes_only_that() -> Tested {
    let kit = sandbox()?;
    set_up(&kit, &[])?;
    let more = kit.root.join("more");
    fs::create_dir(&more)?;
    fs::write(more.join("tide.md"), "obsidian\n")?;
    let output = sift(&kit.home, &["setup", "--collection", &format!("more={}", text(&more))])?;
    let states: Vec<Value> =
        lines(&output)?.iter().map(|line| json!([at(line, "/step"), at(line, "/state")])).collect();
    let told = [
        json!(["collection", "kept"]),
        json!(["collection", "added"]),
        json!(["route", "kept"]),
        json!(["model", "kept"]),
        json!(["ranker", "kept"]),
        json!(["sync", "done"]),
        json!(["ready", null]),
    ];
    assert_eq!((states, output.status.code()), (told.to_vec(), Some(0)));
    assert_eq!(hits(&shown(&sift(&kit.home, &["search", "obsidian"])?)?), ["more/tide.md:1-1"]);
    let route = sift(&kit.home, &["setup", "--route", "auto"])?;
    assert_eq!(at(&json!(lines(&route)?), "/2/state"), json!("set"));
    assert!(settings(&kit.home)?.contains("device = \"auto\""));
    Ok(())
}

#[test]
fn a_package_that_is_not_here_is_refused_until_its_licence_is_accepted() -> Tested {
    let kit = sandbox()?;
    set_up(&kit, &[])?;
    let before = settings(&kit.home)?;
    let said = "sift: nobody is here to ask, and nothing was changed: to download `voyage-4-nano` the licence must be \
                accepted: give --accept Apache-2.0";
    assert_eq!(refused(&sift(&kit.home, &["setup", "--model", "voyage-4-nano"])?), (Some(1), said.to_owned()));
    let other = sift(&kit.home, &["setup", "--model", "voyage-4-nano", "--accept", "MIT"])?;
    let unknown = "sift: no package that sift provides has the licence `MIT`: accept one of Apache-2.0";
    assert_eq!(refused(&other), (Some(1), unknown.to_owned()));
    let both = sift(&kit.home, &["setup", "--model", "voyage-4-nano", "--ranker", "multilingual-reranker-base"])?;
    let names = said.replace("`voyage-4-nano`", "`voyage-4-nano`, `multilingual-reranker-base`");
    assert_eq!(refused(&both), (Some(1), names));
    assert_eq!(settings(&kit.home)?, before);
    Ok(())
}

#[test]
fn the_defaults_accept_no_licence_set_up_the_rest_and_name_the_call_that_finishes() -> Tested {
    let kit = sandbox()?;
    let notes = format!("notes={}", text(&kit.notes));
    let output = sift(&kit.home, &["setup", "--defaults", "--collection", &notes])?;
    let told = lines(&output)?;
    let states: Vec<Value> = told.iter().map(|line| json!([at(line, "/step"), at(line, "/state")])).collect();
    let wanted = [
        json!(["collection", "added"]),
        json!(["route", "set"]),
        json!(["download", "declined"]),
        json!(["model", "kept"]),
        json!(["download", "declined"]),
        json!(["ranker", "kept"]),
        json!(["sync", "done"]),
        json!(["ready", null]),
    ];
    assert_eq!((states, output.status.code()), (wanted.to_vec(), Some(1)));
    let next = format!(
        "sift --home \"{}\" setup --model voyage-4-nano --ranker multilingual-reranker-base --accept Apache-2.0",
        text(&kit.home)
    );
    let last = json!({
        "step": "ready", "ready": false, "missing": ["voyage-4-nano", "multilingual-reranker-base"], "next": next
    });
    assert_eq!(told.last(), Some(&last));
    assert_eq!(hits(&shown(&sift(&kit.home, &["search", "basalt"])?)?), ["notes/harbor.md:1-3"]);
    Ok(())
}

#[test]
fn a_check_shows_the_plan_and_changes_nothing() -> Tested {
    let kit = sandbox()?;
    let output = set_up(&kit, &["--check"])?;
    let states: Vec<Value> = lines(&output)?.iter().map(|line| at(line, "/state")).collect();
    let wanted = [json!("wanted"), json!("wanted"), json!("wanted"), json!("wanted"), json!("wanted"), json!(null)];
    assert_eq!((states, output.status.code()), (wanted.to_vec(), Some(1)));
    assert!(!kit.home.exists());
    set_up(&kit, &[])?;
    let after = sift(&kit.home, &["setup", "--check"])?;
    assert_eq!((at(&json!(lines(&after)?), "/4/ready"), after.status.code()), (json!(true), Some(0)));
    Ok(())
}

#[test]
fn an_answer_that_cannot_hold_is_refused_before_anything_changes() -> Tested {
    let kit = sandbox()?;
    set_up(&kit, &[])?;
    let before = settings(&kit.home)?;
    let other = kit.root.join("other");
    fs::create_dir(&other)?;
    let (twice, gone) = (format!("notes={}", text(&other)), format!("more={}", text(&kit.root.join("gone"))));
    let refusals = [
        (
            vec!["--collection", &twice],
            "the collection `notes` holds another folder: point it there with `sift move".to_owned(),
        ),
        (vec!["--collection", &gone], format!("{} is missing", kit.root.join("gone").display())),
        (vec!["--collection", "Notes=here"], "`Notes` cannot name a collection".to_owned()),
        (vec!["--collection", "notes"], "`notes` names no folder: write NAME=FOLDER, or none".to_owned()),
        (vec!["--route", "fast"], "`fast` is no route: give auto, gpu or cpu".to_owned()),
        (vec!["--model", "no-such-package"], "sift provides no embedding package named `no-such-package`".to_owned()),
    ];
    for (flags, reason) in refusals {
        let (code, said) = refused(&sift(&kit.home, &[&["setup"], flags.as_slice()].concat())?);
        assert_eq!(code, Some(1), "{said}");
        assert!(said.starts_with(&format!("sift: {reason}")), "{said}");
    }
    assert_eq!(settings(&kit.home)?, before);
    Ok(())
}
