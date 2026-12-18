use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::json;

use crate::common::{Tested, at, command, json, refused, sandbox, sift, text};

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

#[test]
fn a_remote_added_without_a_collection_names_the_collection_after_itself() -> Tested {
    let kit = sandbox()?;
    let added = sift(&kit.home, &["add", "papers", "--remote", "127.0.0.1:1", "--token", "t"])?;
    assert_eq!(at(&json(&added)?, "/source"), json!("papers at 127.0.0.1:1"));
    Ok(())
}

#[test]
fn removing_a_collection_whose_home_cannot_be_locked_says_why_and_exits_with_one() -> Tested {
    let kit = sandbox()?;
    json(&sift(&kit.home, &["add", "notes", &text(&kit.notes)])?)?;
    fs::create_dir(kit.home.join("LOCK"))?;
    let (code, said) = refused(&sift(&kit.home, &["remove", "notes"])?);
    assert_eq!(code, Some(1));
    assert!(said.starts_with("sift: ") && said.contains("LOCK"), "{said}");
    Ok(())
}

#[test]
fn collections_added_at_the_same_time_are_all_kept() -> Tested {
    let kit = sandbox()?;
    let names: Vec<String> = (0..8).map(|number| format!("c{number}")).collect();
    let added: Vec<bool> = std::thread::scope(|scope| {
        let runs: Vec<_> =
            names.iter().map(|name| scope.spawn(|| sift(&kit.home, &["add", name, &text(&kit.notes)]))).collect();
        runs.into_iter()
            .map(|run| run.join().is_ok_and(|output| output.is_ok_and(|output| output.status.success())))
            .collect()
    });
    assert!(added.iter().all(|done| *done), "{added:?}");
    let listed = json(&sift(&kit.home, &["collections"])?)?;
    let all = listed.pointer("/collections").and_then(serde_json::Value::as_array).ok_or("a list")?;
    let held: Vec<&str> = all.iter().filter_map(|one| one.pointer("/name")?.as_str()).collect();
    assert_eq!(held, names.iter().map(String::as_str).collect::<Vec<_>>());
    Ok(())
}

#[test]
fn an_address_that_is_no_host_and_port_is_refused_for_a_remote_and_a_door() -> Tested {
    let kit = sandbox()?;
    for bad in ["not an address", "127.0.0.1", ":80", "host:port", "127.0.0.1:99999"] {
        let (code, said) = refused(&sift(&kit.home, &["add", "r", "--remote", bad, "--token", "t"])?);
        assert_eq!(code, Some(1), "{bad}");
        assert!(said.contains("is no address: write HOST:PORT"), "{bad}: {said}");
        let (code, said) = refused(&sift(&kit.home, &["door", bad])?);
        assert!(code == Some(1) && said.contains("is no address"), "{bad}: {said}");
    }
    assert!(sift(&kit.home, &["add", "r", "--remote", "example.org:7461", "--token", "t"])?.status.success());
    Ok(())
}

#[test]
fn a_read_whose_pointers_all_fail_exits_with_one() -> Tested {
    let kit = sandbox()?;
    sift(&kit.home, &["add", "notes", &text(&kit.notes)])?;
    sift(&kit.home, &["sync", "--wait", "words"])?;
    let output = sift(&kit.home, &["read", "notes/none.md"])?;
    assert_eq!(output.status.code(), Some(1));
    assert!(sift(&kit.home, &["read", "notes/harbor.md"])?.status.success());
    Ok(())
}

#[test]
fn adding_a_name_whose_old_store_remains_while_the_home_cannot_be_locked_says_why() -> Tested {
    let kit = sandbox()?;
    json(&sift(&kit.home, &["add", "other", &text(&kit.notes)])?)?;
    fs::create_dir_all(kit.home.join("stores").join("notes"))?;
    fs::create_dir(kit.home.join("LOCK"))?;
    let (code, said) = refused(&sift(&kit.home, &["add", "notes", &text(&kit.notes)])?);
    assert_eq!(code, Some(1));
    assert!(said.starts_with("sift: ") && said.contains("LOCK"), "{said}");
    Ok(())
}

#[test]
fn a_source_folder_that_holds_the_home_or_lies_inside_it_is_refused() -> Tested {
    let kit = sandbox()?;
    assert!(sift(&kit.home, &["add", "notes", &text(&kit.notes)])?.status.success());
    let inside = kit.home.join("inside");
    fs::create_dir_all(&inside)?;
    let parent = kit.home.parent().ok_or("a parent of the home")?.to_path_buf();
    for folder in [&kit.home, &inside, &parent] {
        let (code, said) = refused(&sift(&kit.home, &["add", "own", &text(folder)])?);
        assert_eq!(code, Some(1), "{}", folder.display());
        assert!(said.contains("overlaps sift's own folder") && said.contains("a collection cannot index"), "{said}");
    }
    Ok(())
}
