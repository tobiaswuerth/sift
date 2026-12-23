use std::cell::Cell;
use std::fs::{self, OpenOptions};
use std::io;
use std::path::Path;
use std::process::Stdio;

use serde_json::{Value, json};
use sift_store::lock::Lock;
use sift_testkit::clock::until;
use sift_testkit::listen::Acceptor;

use crate::rig::{Sandbox, Tested, at, command, hits, json, led, quiet, refused, sandbox, sift, text};

const MOMENTS: u32 = 300;

fn copy_tree(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

#[test]
fn a_moved_folder_syncs_without_reading_any_file_again() -> Tested {
    let kit = sandbox()?;
    sift(&kit.home, &["add", "notes", &text(&kit.notes)])?;
    sift(&kit.home, &["sync", "--wait", "words"])?;
    quiet(&kit.home)?;
    let moved = kit.root.join("moved");
    fs::rename(&kit.notes, &moved)?;
    let notice = json(&sift(&kit.home, &["move", "notes", &text(&moved)])?)?;
    assert_eq!(at(&notice, "/moved"), json!("notes"));
    assert_eq!(at(&notice, "/source"), json!(text(&moved)));
    assert_eq!(at(&notice, "/next"), json!(format!("{} sync notes", led(&kit.home))));
    let synced = json(&sift(&kit.home, &["sync", "--wait", "words"])?)?;
    assert_eq!(at(&synced, "/synced/0/unchanged"), json!(2));
    assert_eq!(at(&synced, "/synced/0/added"), json!(0));
    assert_eq!(at(&synced, "/synced/0/changed"), json!(0));
    assert_eq!(at(&synced, "/synced/0/removed"), json!(0));
    let status = json(&sift(&kit.home, &["status"])?)?;
    assert_eq!(at(&status, "/collections/0/source"), json!(text(&moved)));
    assert_eq!(at(&status, "/collections/0/stages/2/stage"), json!("read"));
    assert_eq!(at(&status, "/collections/0/stages/2/units"), json!(0));
    let found = json(&sift(&kit.home, &["search", "amber"])?)?;
    assert!(hits(&found).iter().any(|at| at.starts_with("notes/harbor.md:")), "{found}");
    Ok(())
}

#[test]
fn a_moved_folder_derives_only_the_changed_file() -> Tested {
    let kit = sandbox()?;
    sift(&kit.home, &["add", "notes", &text(&kit.notes)])?;
    sift(&kit.home, &["sync", "--wait", "words"])?;
    quiet(&kit.home)?;
    let moved = kit.root.join("moved");
    fs::rename(&kit.notes, &moved)?;
    fs::write(moved.join("harbor.md"), "# Harbor\n\nquartz basalt cedar delta ember fjord\n")?;
    json(&sift(&kit.home, &["move", "notes", &text(&moved)])?)?;
    let synced = json(&sift(&kit.home, &["sync", "--wait", "words"])?)?;
    assert_eq!(at(&synced, "/synced/0/added"), json!(0));
    assert_eq!(at(&synced, "/synced/0/changed"), json!(1));
    assert_eq!(at(&synced, "/synced/0/unchanged"), json!(1));
    assert_eq!(at(&synced, "/synced/0/removed"), json!(0));
    let status = json(&sift(&kit.home, &["status"])?)?;
    assert_eq!(at(&status, "/collections/0/stages/2/units"), json!(1));
    let found = json(&sift(&kit.home, &["search", "quartz"])?)?;
    assert!(hits(&found).iter().any(|at| at.starts_with("notes/harbor.md:")), "{found}");
    assert_eq!(hits(&json(&sift(&kit.home, &["search", "amber"])?)?), Vec::<String>::new());
    Ok(())
}

#[test]
fn a_move_to_a_missing_or_unusable_folder_is_refused_and_changes_nothing() -> Tested {
    let kit = sandbox()?;
    sift(&kit.home, &["add", "notes", &text(&kit.notes)])?;
    let before = fs::read(kit.home.join("sift.toml"))?;
    let absent = kit.root.join("absent");
    let (absent_code, absent_said) = refused(&sift(&kit.home, &["move", "notes", &text(&absent)])?);
    assert_eq!(absent_code, Some(1));
    assert!(absent_said.starts_with("sift: ") && absent_said.contains("absent"), "{absent_said}");
    let file = kit.notes.join("harbor.md");
    let (file_code, file_said) = refused(&sift(&kit.home, &["move", "notes", &text(&file)])?);
    assert_eq!(file_code, Some(1));
    assert!(file_said.contains("is a file, not a folder"), "{file_said}");
    let inside = kit.home.join("inside");
    fs::create_dir_all(&inside)?;
    let (inside_code, inside_said) = refused(&sift(&kit.home, &["move", "notes", &text(&inside)])?);
    assert_eq!(inside_code, Some(1));
    assert!(inside_said.contains("overlaps sift's own folder"), "{inside_said}");
    assert_eq!(fs::read(kit.home.join("sift.toml"))?, before);
    Ok(())
}

#[test]
fn a_move_needs_a_collection_with_a_folder_source() -> Tested {
    let kit = sandbox()?;
    sift(&kit.home, &["add", "notes", &text(&kit.notes)])?;
    sift(&kit.home, &["add", "papers", "--remote", "127.0.0.1:1", "--token", "t"])?;
    let other = kit.root.join("other");
    fs::create_dir_all(&other)?;
    let ghost = refused(&sift(&kit.home, &["move", "ghost", &text(&other)])?);
    assert_eq!(ghost, (Some(1), "sift: there is no collection `ghost`".to_owned()));
    let (remote_code, remote_said) = refused(&sift(&kit.home, &["move", "papers", &text(&other)])?);
    assert_eq!(remote_code, Some(1));
    assert!(remote_said.starts_with("sift: the collection `papers` has a remote source"), "{remote_said}");
    Ok(())
}

#[test]
fn a_move_while_a_sync_holds_the_home_is_refused() -> Tested {
    let kit = sandbox()?;
    sift(&kit.home, &["add", "notes", &text(&kit.notes)])?;
    let other = kit.root.join("other");
    fs::create_dir_all(&other)?;
    let before = fs::read(kit.home.join("sift.toml"))?;
    let lock = OpenOptions::new().write(true).create(true).truncate(false).open(kit.home.join("LOCK"))?;
    lock.try_lock()?;
    let left = Acceptor::start(drop)?;
    let door = json!({"address": left.address, "token": "t"});
    fs::write(kit.home.join("door.json"), door.to_string())?;
    let (code, said) = refused(&sift(&kit.home, &["move", "notes", &text(&other)])?);
    assert_eq!(code, Some(1));
    assert!(
        said.starts_with("sift: a sync of the collection `notes` may be running: the engine holds the home"),
        "{said}"
    );
    assert_eq!(fs::read(kit.home.join("sift.toml"))?, before);
    drop(lock);
    sift(&kit.home, &["sync", "--wait", "words"])?;
    let (engine_code, engine_said) = refused(&sift(&kit.home, &["move", "notes", &text(&other)])?);
    assert_eq!(engine_code, Some(1));
    assert!(engine_said.starts_with("sift: a sync of the collection `notes` may be running"), "{engine_said}");
    assert_eq!(fs::read(kit.home.join("sift.toml"))?, before);
    quiet(&kit.home)?;
    Ok(())
}

#[test]
fn a_home_copied_while_no_engine_runs_opens_and_answers() -> Tested {
    let kit = sandbox()?;
    sift(&kit.home, &["add", "notes", &text(&kit.notes)])?;
    sift(&kit.home, &["sync", "--wait", "words"])?;
    quiet(&kit.home)?;
    let copy = kit.root.join("backup");
    copy_tree(&kit.home, &copy)?;
    fs::remove_dir_all(&kit.home)?;
    let listed = json(&sift(&copy, &["collections"])?)?;
    assert_eq!(at(&listed, "/collections/0/name"), json!("notes"));
    let found = json(&sift(&copy, &["search", "amber"])?)?;
    assert!(hits(&found).iter().any(|at| at.starts_with("notes/harbor.md:")), "{found}");
    quiet(&copy)?;
    Ok(())
}

fn called_while_an_engine_ends(kit: &Sandbox, arguments: &[&str]) -> Result<Value, Box<dyn std::error::Error>> {
    let ending = Lock::hold(&kit.home)?;
    let mut child = command(Some(&kit.home), arguments).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    let polls = Cell::new(0_u32);
    until(|| polls.replace(polls.get().saturating_add(1)) > MOMENTS);
    assert_eq!(child.try_wait()?, None, "{arguments:?} did not wait");
    drop(ending);
    json(&child.wait_with_output()?)
}

#[test]
fn a_move_and_a_removal_right_after_a_stop_wait_until_the_ending_engine_is_gone() -> Tested {
    let kit = sandbox()?;
    let meadow = kit.root.join("meadow");
    fs::create_dir_all(&meadow)?;
    sift(&kit.home, &["add", "notes", &text(&kit.notes)])?;
    let moved = called_while_an_engine_ends(&kit, &["move", "notes", &text(&meadow)])?;
    assert_eq!(at(&moved, "/source"), json!(text(&meadow)));
    let removed = called_while_an_engine_ends(&kit, &["remove", "notes"])?;
    assert_eq!(at(&removed, "/store_erased"), json!("now"));
    Ok(())
}
