use std::cell::{Cell, RefCell};
use std::fs;
use std::path::PathBuf;
use std::process::{Child, Stdio};

use serde_json::{Value, json};
use sift_testkit::clock::until;

use crate::common::{Tested, at, command, json, refused, sandbox, sift, text, waited};

const PATIENCE_POLLS: u32 = 8_000;

struct Killing(RefCell<Vec<Child>>);

impl Drop for Killing {
    fn drop(&mut self) {
        for child in self.0.borrow_mut().iter_mut() {
            child.kill().ok();
            child.wait().ok();
        }
    }
}

fn refused_home(
    home: &std::path::Path,
    arguments: &[&str],
) -> Result<(Option<i32>, String), Box<dyn std::error::Error>> {
    Ok(refused(&sift(home, arguments)?))
}

#[test]
fn a_home_that_is_a_file_is_refused_with_the_plain_reason() -> Tested {
    let kit = sandbox()?;
    fs::write(&kit.home, "not a folder")?;
    let notes = text(&kit.notes);
    let said = format!("sift: `{}` is a file, not a folder: give a folder for the home", text(&kit.home));
    for arguments in [vec!["collections"], vec!["stop"], vec!["add", "notes", &notes]] {
        assert_eq!(refused_home(&kit.home, &arguments)?, (Some(1), said.clone()), "{arguments:?}");
    }
    Ok(())
}

#[test]
fn a_home_under_a_file_is_refused_at_once_with_the_plain_reason() -> Tested {
    let kit = sandbox()?;
    fs::write(&kit.home, "not a folder")?;
    let under = kit.home.join("child");
    let said = format!(
        "sift: `{}` cannot be a folder: `{}` is a file, not a folder: give a folder for the home",
        text(&under),
        text(&kit.home)
    );
    assert_eq!(refused_home(&under, &["collections"])?, (Some(1), said));
    Ok(())
}

#[test]
fn a_home_whose_path_cannot_be_read_says_so() -> Tested {
    if !cfg!(windows) {
        return Ok(());
    }
    let kit = sandbox()?;
    let bad = kit.root.join("bad<name");
    let (code, said) = refused_home(&bad, &["collections"])?;
    let prefix = format!("sift: the home folder `{}` cannot be read: ", text(&bad));
    assert_eq!(code, Some(1));
    assert!(said.starts_with(&prefix), "{said}");
    Ok(())
}

fn opened(file: PathBuf) -> Result<Stdio, std::io::Error> {
    Ok(Stdio::from(fs::File::create(file)?))
}

#[test]
fn two_engines_started_in_the_same_instant_leave_one_serving() -> Tested {
    let kit = sandbox()?;
    sift(&kit.home, &["add", "notes", &text(&kit.notes)])?;
    let paths = |suffix: &str| kit.root.join(suffix);
    let mut children = Vec::new();
    for name in ["first", "second"] {
        let child = command(Some(&kit.home), &["serve"])
            .stdin(Stdio::null())
            .stdout(opened(paths(&format!("{name}.out")))?)
            .stderr(opened(paths(&format!("{name}.err")))?)
            .spawn()?;
        children.push(child);
    }
    let killing = Killing(RefCell::new(children));
    waited(|| kit.home.join("door.json").is_file());
    let stopping = json(&sift(&kit.home, &["stop"])?)?;
    assert_eq!(at(&stopping, "/stopping"), json!(true));
    let statuses: Vec<Cell<Option<i32>>> = (0..2).map(|_| Cell::new(None)).collect();
    let polls = Cell::new(0_u32);
    until(|| {
        polls.set(polls.get().saturating_add(1));
        let mut done = true;
        for (status, child) in statuses.iter().zip(killing.0.borrow_mut().iter_mut()) {
            if status.get().is_some() {
                continue;
            }
            match child.try_wait().ok().flatten() {
                Some(finished) => status.set(Some(finished.code().unwrap_or(-1))),
                None => done = false,
            }
        }
        done || polls.get() > PATIENCE_POLLS
    });
    let codes: Vec<Option<i32>> = statuses.iter().map(Cell::get).collect();
    let first_won = match codes.as_slice() {
        [Some(0), Some(1)] => true,
        [Some(1), Some(0)] => false,
        other => return Err(format!("the two engines ended as {other:?}").into()),
    };
    let (winner, loser) = if first_won { ("first", "second") } else { ("second", "first") };
    let winner_out: Value = serde_json::from_str(&fs::read_to_string(paths(&format!("{winner}.out")))?)?;
    assert_eq!(at(&winner_out, "/stopped"), json!(text(&kit.home)));
    let loser_err = fs::read_to_string(paths(&format!("{loser}.err")))?;
    let said = format!("sift: another sift process owns the store at {}: stop it first\n", text(&kit.home));
    assert_eq!(loser_err, said);
    Ok(())
}
