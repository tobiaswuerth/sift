use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::json;

use crate::common::{Tested, at, command, json, sandbox, text};

fn in_data(command: &mut Command, data: &Path) -> PathBuf {
    if cfg!(windows) {
        command.env("LOCALAPPDATA", data);
    } else {
        command.env("XDG_DATA_HOME", data).env("HOME", data.join("user"));
    }
    data.join("sift4")
}

#[test]
fn without_a_given_home_the_data_folders_sift4_holds_the_configuration() -> Tested {
    let kit = sandbox()?;
    let mut added = command(None, &["add", "notes", &text(&kit.notes)]);
    let home = in_data(&mut added, &kit.root.join("data"));
    let shown = json(&added.output()?)?;
    assert_eq!(at(&shown, "/added"), json!("notes"));
    assert!(home.join("sift.json").is_file());
    let mut listed = command(None, &["collections"]);
    in_data(&mut listed, &kit.root.join("data"));
    assert_eq!(at(&json(&listed.output()?)?, "/collections/0/name"), json!("notes"));
    Ok(())
}

#[test]
fn the_environment_home_wins_over_the_data_folder() -> Tested {
    let kit = sandbox()?;
    let mut added = command(None, &["add", "notes", &text(&kit.notes)]);
    let data = kit.root.join("data");
    in_data(&mut added, &data);
    json(&added.env("SIFT4_HOME", &kit.home).output()?)?;
    assert!(kit.home.join("sift.json").is_file());
    assert!(!data.exists());
    Ok(())
}

#[test]
fn the_given_home_wins_over_the_environment_and_the_data_folder() -> Tested {
    let kit = sandbox()?;
    let mut added = command(Some(&kit.home), &["add", "notes", &text(&kit.notes)]);
    let data = kit.root.join("data");
    in_data(&mut added, &data);
    json(&added.env("SIFT4_HOME", kit.root.join("environment")).output()?)?;
    assert!(kit.home.join("sift.json").is_file());
    assert!(!data.exists() && !kit.root.join("environment").exists());
    assert!(fs::read_to_string(kit.home.join("sift.json"))?.contains("notes"));
    Ok(())
}
