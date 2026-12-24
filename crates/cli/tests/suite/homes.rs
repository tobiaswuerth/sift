use std::ffi::OsStr;
use std::fs;
use std::path::{MAIN_SEPARATOR, Path, PathBuf};

use serde_json::{Value, json};
use sift_testkit::homes;

use crate::rig::{Tested, at, command, hits, json, quiet, refused, sandbox, sift, text};

fn first_in(folder: &Path, wanted: impl Fn(&OsStr) -> bool) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let mut paths: Vec<PathBuf> = fs::read_dir(folder)?.filter_map(Result::ok).map(|entry| entry.path()).collect();
    paths.sort();
    paths.into_iter().find(|path| path.file_name().is_some_and(&wanted)).ok_or_else(|| "a file".into())
}

fn manifest_of(home: &Path, name: &str) -> Result<PathBuf, Box<dyn std::error::Error>> {
    first_in(&home.join("stores").join(name), |name| name.to_string_lossy().starts_with("MANIFEST-"))
}

fn text_of(home: &Path, name: &str) -> Result<PathBuf, Box<dyn std::error::Error>> {
    first_in(&home.join("stores").join(name).join("seg"), |name| name.to_string_lossy().ends_with(".text"))
}

#[test]
fn without_a_given_home_the_data_folders_sift4_holds_the_configuration() -> Tested {
    let kit = sandbox()?;
    let mut added = command(None, &["add", "notes", &text(&kit.notes)]);
    let home = homes::data(&mut added, &kit.root.join("data"));
    let shown = json(&added.output()?)?;
    assert_eq!(at(&shown, "/added"), json!("notes"));
    assert!(home.join("sift.toml").is_file());
    let mut listed = command(None, &["collections"]);
    homes::data(&mut listed, &kit.root.join("data"));
    assert_eq!(at(&json(&listed.output()?)?, "/collections/0/name"), json!("notes"));
    quiet(&home)?;
    Ok(())
}

#[test]
fn the_environment_home_wins_over_the_data_folder() -> Tested {
    let kit = sandbox()?;
    let mut added = command(None, &["add", "notes", &text(&kit.notes)]);
    let data = kit.root.join("data");
    homes::data(&mut added, &data);
    json(&homes::environment(&mut added, &kit.home).output()?)?;
    assert!(kit.home.join("sift.toml").is_file());
    assert!(!data.exists());
    Ok(())
}

#[test]
fn the_given_home_wins_over_the_environment_and_the_data_folder() -> Tested {
    let kit = sandbox()?;
    let mut added = command(Some(&kit.home), &["add", "notes", &text(&kit.notes)]);
    let data = kit.root.join("data");
    homes::data(&mut added, &data);
    json(&homes::environment(&mut added, &kit.root.join("environment")).output()?)?;
    assert!(kit.home.join("sift.toml").is_file());
    assert!(!data.exists() && !kit.root.join("environment").exists());
    assert!(fs::read_to_string(kit.home.join("sift.toml"))?.contains("notes"));
    Ok(())
}

#[test]
fn a_folder_added_with_a_remote_collection_name_is_refused() -> Tested {
    let kit = sandbox()?;
    let added = sift(&kit.home, &["add", "notes", &text(&kit.notes), "--as", "other"])?;
    let (code, said) = refused(&added);
    assert_eq!(code, Some(2));
    assert!(said.contains("required arguments were not provided:\n  --remote <REMOTE>"), "{said}");
    let bare = refused(&sift(&kit.home, &["add", "notes"])?);
    assert_eq!(bare, (Some(1), "sift: give a FOLDER, or --remote HOST:PORT with --token TOKEN".to_owned()));
    Ok(())
}

#[test]
fn a_collection_added_with_dimensions_says_so_and_holds_them_in_its_section_until_it_is_removed() -> Tested {
    let kit = sandbox()?;
    let added = sift(&kit.home, &["add", "notes", &text(&kit.notes), "--dimensions", "512"])?;
    assert_eq!(at(&json(&added)?, "/dimensions"), json!("512"));
    let settings = kit.home.join("sift.toml");
    let written = fs::read_to_string(&settings)?;
    assert_eq!(written.lines().last(), Some("dimensions = 512"));
    let plain = sift(&kit.home, &["add", "other", &text(&kit.notes)])?;
    assert_eq!(at(&json(&plain)?, "/dimensions"), Value::Null);
    json(&sift(&kit.home, &["remove", "notes"])?)?;
    let left = fs::read_to_string(&settings)?;
    assert_eq!(left.lines().filter(|line| line.contains("dimensions")).count(), 0);
    Ok(())
}

#[test]
fn dimensions_for_a_collection_another_sift_serves_are_refused_and_so_is_none_at_all() -> Tested {
    let kit = sandbox()?;
    let far = sift(&kit.home, &["add", "papers", "--remote", "127.0.0.1:1", "--token", "t", "--dimensions", "512"])?;
    let elsewhere =
        "sift: a collection another sift serves keeps the dimensions that sift keeps: leave --dimensions out";
    assert_eq!(refused(&far), (Some(1), elsewhere.to_owned()));
    let none = sift(&kit.home, &["add", "notes", &text(&kit.notes), "--dimensions", "0"])?;
    let (code, said) = refused(&none);
    let first = said.lines().next().map(str::to_owned);
    let told = "error: invalid value '0' for '--dimensions <N>': 0 is not in 1..=65535";
    assert_eq!((code, first.as_deref()), (Some(2), Some(told)));
    Ok(())
}

#[test]
fn a_refused_add_leaves_the_store_that_an_earlier_collection_of_that_name_left() -> Tested {
    let kit = sandbox()?;
    let left = kit.home.join("stores").join("papers").join("left");
    fs::create_dir_all(left.parent().ok_or("a folder")?)?;
    fs::write(&left, "left")?;
    let far = ["add", "papers", "--remote", "127.0.0.1:1", "--token", "t"];
    let refused = sift(&kit.home, &[far.as_slice(), &["--dimensions", "512"]].concat())?;
    assert_eq!((refused.status.code(), fs::read_to_string(&left)?.as_str()), (Some(1), "left"));
    let added = sift(&kit.home, &far)?;
    assert_eq!((added.status.code(), left.exists()), (Some(0), false));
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
        let mut runs = Vec::new();
        for name in &names {
            runs.push(scope.spawn(|| sift(&kit.home, &["add", name, &text(&kit.notes)])));
        }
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
        let (closed, told) = refused(&sift(&kit.home, &["door", bad])?);
        assert!(closed == Some(1) && told.contains("is no address"), "{bad}: {told}");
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

#[test]
fn a_refused_add_leaves_the_store_of_the_same_name_as_it_was() -> Tested {
    let kit = sandbox()?;
    json(&sift(&kit.home, &["add", "other", &text(&kit.notes)])?)?;
    let orphan = kit.home.join("stores").join("notes");
    fs::create_dir_all(&orphan)?;
    fs::write(orphan.join("old.seg"), "kept")?;
    let (code, _) = refused(&sift(&kit.home, &["add", "notes", &text(&kit.root.join("absent"))])?);
    assert_eq!(code, Some(1));
    assert_eq!(fs::read_to_string(orphan.join("old.seg"))?, "kept");
    Ok(())
}

#[test]
fn a_home_that_lost_its_configuration_keeps_its_store_and_add_takes_it_again() -> Tested {
    let kit = sandbox()?;
    let notes = text(&kit.notes);
    sift(&kit.home, &["add", "notes", &notes])?;
    sift(&kit.home, &["sync", "--wait", "words"])?;
    quiet(&kit.home)?;
    let original = fs::read(kit.home.join("sift.toml"))?;
    let cut = original.get(..original.len().saturating_sub(3)).map(<[u8]>::to_vec);
    let losses = [(None, true), (Some(Vec::new()), true), (cut, true)];
    for (bytes, faulted) in losses {
        match &bytes {
            Some(bytes) => fs::write(kit.home.join("sift.toml"), bytes)?,
            None => fs::remove_file(kit.home.join("sift.toml"))?,
        }
        let shown = json(&sift(&kit.home, &["status"])?)?;
        assert_eq!(at(&shown, "/config").is_string(), faulted, "{shown}");
        if let Some(fault) = at(&shown, "/config").as_str() {
            assert!(fault.starts_with(&format!("{}: ", kit.home.join("sift.toml").display())), "{fault}");
            assert!(fault.contains("no store has been erased"), "{fault}");
        }
        assert_eq!(at(&shown, "/held/0/name"), json!("notes"));
        assert_eq!(at(&shown, "/held/0/source"), json!(notes));
        let said = at(&shown, "/held/0/fault").as_str().ok_or("a fault")?.to_owned();
        assert!(said.starts_with("held, named by no collection: "), "{said}");
        assert!(said.contains(&format!("`sift add notes {notes}`")), "{said}");
        quiet(&kit.home)?;
        fs::write(kit.home.join("sift.toml"), &original)?;
    }
    fs::remove_file(kit.home.join("sift.toml"))?;
    let reopened = json(&sift(&kit.home, &["status"])?)?;
    assert_eq!(at(&reopened, "/held/0/name"), json!("notes"));
    json(&sift(&kit.home, &["add", "notes", &format!("{notes}{MAIN_SEPARATOR}")])?)?;
    let synced = json(&sift(&kit.home, &["sync", "--wait", "words"])?)?;
    assert_eq!((at(&synced, "/synced/0/unchanged"), at(&synced, "/synced/0/added")), (json!(2), json!(0)));
    let found = json(&sift(&kit.home, &["search", "amber"])?)?;
    assert!(hits(&found).iter().any(|at| at.contains("harbor.md")), "{found}");
    Ok(())
}

#[test]
fn a_ranker_set_on_a_home_whose_configuration_is_not_sifts_says_why_and_exits_with_one() -> Tested {
    let kit = sandbox()?;
    fs::create_dir_all(&kit.home)?;
    fs::write(kit.home.join("sift.toml"), "not a configuration")?;
    let (code, said) = refused(&sift(&kit.home, &["ranker", "--none"])?);
    let file = kit.home.join("sift.toml");
    let expected =
        format!("sift: {}: is not a sift configuration: line 1: key with no value, expected `=`", file.display());
    assert_eq!((code, said), (Some(1), expected));
    Ok(())
}

#[test]
fn a_store_that_does_not_open_is_listed_by_status_with_its_reason() -> Tested {
    let kit = sandbox()?;
    sift(&kit.home, &["add", "notes", &text(&kit.notes)])?;
    sift(&kit.home, &["sync", "--wait", "words"])?;
    quiet(&kit.home)?;
    fs::write(manifest_of(&kit.home, "notes")?, b"not a manifest")?;
    let shown = json(&sift(&kit.home, &["status"])?)?;
    assert_eq!(at(&shown, "/broken/0/name"), json!("notes"));
    let fault = at(&shown, "/broken/0/fault").as_str().ok_or("a fault")?.to_owned();
    assert!(
        fault.ends_with("is damaged: the next sync derives what it held anew, as a store holds derived data only"),
        "{fault}"
    );
    quiet(&kit.home)?;
    Ok(())
}

#[test]
fn a_sync_report_and_status_name_a_store_file_left_out_and_derived_again() -> Tested {
    let kit = sandbox()?;
    sift(&kit.home, &["add", "notes", &text(&kit.notes)])?;
    sift(&kit.home, &["sync", "--wait", "words"])?;
    quiet(&kit.home)?;
    let file = text_of(&kit.home, "notes")?;
    let name = file.file_name().ok_or("a file name")?.to_string_lossy().into_owned();
    let stored = kit.home.join("stores").join("notes").join(format!("seg/{name}"));
    let mut bytes = fs::read(&file)?;
    let last = bytes.len().saturating_sub(1);
    let Some(byte) = bytes.get_mut(last) else { return Err("a byte".into()) };
    *byte ^= 0xff;
    fs::write(&file, bytes)?;
    let before = json(&sift(&kit.home, &["status"])?)?;
    let fault = at(&before, "/collections/0/fault").as_str().ok_or("a fault")?.to_owned();
    assert!(fault.contains(&text(&stored)), "{fault}");
    let synced = json(&sift(&kit.home, &["sync", "--wait", "words"])?)?;
    assert_eq!(at(&synced, "/synced/0/losses"), json!(1));
    assert_eq!(at(&synced, "/synced/0/lost/0/path"), json!(text(&stored)));
    assert_eq!(at(&synced, "/synced/0/lost/0/reason"), json!("is damaged"));
    let after = json(&sift(&kit.home, &["status"])?)?;
    assert_eq!(at(&after, "/collections/0/last_sync/lost/0/path"), json!(text(&stored)));
    assert_eq!(at(&after, "/collections/0/fault"), json!(null));
    quiet(&kit.home)?;
    Ok(())
}

#[test]
fn a_store_in_a_read_only_folder_is_told_plainly_by_status_and_sync() -> Tested {
    let kit = sandbox()?;
    sift(&kit.home, &["add", "notes", &text(&kit.notes)])?;
    sift(&kit.home, &["sync", "--wait", "words"])?;
    quiet(&kit.home)?;
    let lock = kit.home.join("stores").join("notes").join("LOCK");
    let origin = fs::metadata(&lock)?.permissions();
    let mut readonly = origin.clone();
    readonly.set_readonly(true);
    fs::set_permissions(&lock, readonly)?;
    let shown = json(&sift(&kit.home, &["status"])?)?;
    let fault = at(&shown, "/broken/0/fault").as_str().ok_or("a fault")?.to_owned();
    let output = sift(&kit.home, &["sync", "--wait", "words"])?;
    let report: Value = serde_json::from_slice(&output.stdout)?;
    let sync_fault = at(&report, "/synced/0/fault").as_str().unwrap_or_default().to_owned();
    fs::set_permissions(&lock, origin)?;
    assert!(
        fault.contains("cannot be written: make its folder writable or give permission, then try again"),
        "{fault}"
    );
    assert!(!fault.contains("os error") && !fault.contains("Access is denied"), "{fault}");
    assert_eq!(sync_fault, fault);
    assert_eq!(output.status.code(), Some(1));
    quiet(&kit.home)?;
    let after = json(&sift(&kit.home, &["sync", "--wait", "words"])?)?;
    assert_eq!(at(&after, "/synced/0/state"), json!("done"));
    Ok(())
}

#[cfg(unix)]
#[test]
fn a_data_folder_that_is_empty_or_no_whole_path_is_passed_over_for_the_one_in_the_users_folder() -> Tested {
    let kit = sandbox()?;
    let user = kit.root.join("user");
    for named in ["", "shared"] {
        let mut asking = command(None, &["add", "notes", &text(&kit.notes)]);
        let home = homes::beside_data(&mut asking, &user, named);
        let asked = asking.output()?;
        assert!(asked.status.success(), "{asked:?}");
        fs::remove_file(home.join("sift.toml"))?;
    }
    Ok(())
}
