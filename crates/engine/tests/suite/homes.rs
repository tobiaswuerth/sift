use std::path::{Path, PathBuf};
use std::time::Duration;

use sift_core::time::{Clock, Moment};
use sift_engine::call::Wait;
use sift_engine::changes::change;
use sift_engine::config::{Config, Origin, Remote, Secret, WorkerAt};
use sift_engine::fault::Fault;
use sift_engine::home::{CONFIG, stored_source};
use sift_store::lock::Lock;
use sift_testkit::kit::VPN;

use crate::rig::{Rig, Tested, sync};

fn full() -> Result<Config, Fault> {
    let mut config = Config {
        model: Some(PathBuf::from("models/small")),
        worker: Some(WorkerAt::parse("tok@127.0.0.1:4000")?),
        ranker: Some(PathBuf::from("models/ranker")),
        ranker_worker: Some(WorkerAt::parse("rank-tok@127.0.0.1:4001")?),
        listen: Some("0.0.0.0:7000".to_owned()),
        runtime: Some(PathBuf::from("runtime")),
        device: Some(sift_encode::worker::WorkerDevice::Cpu),
        ..Config::default()
    };
    config.collections.insert("notes".to_owned(), Origin::Folder(PathBuf::from("data/notes")));
    config.collections.insert(
        "team".to_owned(),
        Origin::Remote(Remote {
            address: "127.0.0.1:9".to_owned(),
            token: Secret::new("peer"),
            collection: "shared".to_owned(),
        }),
    );
    Ok(config)
}

#[test]
fn a_home_that_does_not_exist_yet_reads_as_the_default_configuration() -> Tested {
    let rig = Rig::new()?;
    assert_eq!(rig.home.read()?, Config::default());
    Ok(())
}

#[test]
fn a_written_configuration_reads_back_equal() -> Tested {
    let rig = Rig::new()?;
    rig.home.write(&full()?)?;
    assert_eq!(rig.home.read()?, full()?);
    Ok(())
}

#[test]
fn a_default_configuration_is_written_without_keys_and_reads_back() -> Tested {
    let rig = Rig::new()?;
    rig.home.write(&Config::default())?;
    let bytes = rig.home.get(CONFIG)?.ok_or("a file")?;
    assert_eq!(String::from_utf8(bytes)?, "{\n  \"collections\": {}\n}\n");
    assert_eq!(rig.home.read()?, Config::default());
    Ok(())
}

#[test]
fn a_folder_that_holds_other_files_but_no_configuration_is_no_home() -> Tested {
    let rig = Rig::new()?;
    rig.home.put("holiday-photos.txt", b"x")?;
    let fault = rig.home.read().err().ok_or("a fault")?;
    let wanted = format!(
        "{} holds `holiday-photos.txt` but no sift.json, so it is no sift 4 home: give an empty or new folder",
        rig.home.folder.display()
    );
    assert_eq!(fault, Fault::Refused(wanted));
    Ok(())
}

#[test]
fn the_locks_the_door_and_the_stores_belong_to_a_home_without_a_configuration() -> Tested {
    let rig = Rig::new()?;
    let _held = Lock::hold(&rig.home.folder)?;
    rig.home.put("door.json", b"{}")?;
    rig.home.files.write(&rig.home.store("notes").join("segment"), b"x")?;
    assert_eq!(rig.home.read()?, Config::default());
    Ok(())
}

#[test]
fn a_configuration_that_is_not_json_fails_naming_the_file() -> Tested {
    let rig = Rig::new()?;
    rig.home.put(CONFIG, b"{ not json")?;
    let fault = rig.home.read().err().ok_or("a fault")?;
    let Fault::Failed(reason) = fault else { return Err("a failure".into()) };
    assert!(reason.starts_with(&rig.home.folder.join(CONFIG).display().to_string()), "{reason}");
    assert!(reason.contains("is not a sift configuration"), "{reason}");
    Ok(())
}

#[test]
fn a_configuration_with_an_unknown_key_an_empty_value_or_a_mixed_collection_says_what_is_wrong() -> Tested {
    let rig = Rig::new()?;
    let cases = [
        (r#"{"colour": "red"}"#, "is not a sift configuration"),
        (r#"{"model": ""}"#, "`model` must not be empty"),
        (r#"{"worker": "nowhere"}"#, "`nowhere` names no worker"),
        (r#"{"device": "quantum"}"#, "`quantum` is not a device: give auto, gpu or cpu"),
        (r#"{"collections": {"Bad Name": {"folder": "x"}}}"#, "cannot name a collection"),
        (r#"{"collections": {"a": {"folder": "x", "token": "t"}}}"#, "collection `a` holds `folder` and `token`"),
        (r#"{"collections": {"a": {"remote": "h:1"}}}"#, "collection `a` lacks `token`"),
        (r#"{"collections": {"a": {"token": "t"}}}"#, "collection `a` lacks `remote`"),
        (r#"{"collections": {"a": {"remote": "h:1", "token": "t", "collection": "Up"}}}"#, "cannot name a collection"),
        (r#"{"collections": {"a": {"folder": ""}}}"#, "`folder` must not be empty"),
    ];
    for (written, said) in cases {
        rig.home.put(CONFIG, written.as_bytes())?;
        let fault = rig.home.read().err().ok_or("a fault")?;
        assert!(fault.to_string().contains(said), "{written}: {fault}");
    }
    Ok(())
}

#[test]
fn a_remote_without_a_collection_names_the_collection_after_itself() -> Tested {
    let rig = Rig::new()?;
    rig.home.put(CONFIG, br#"{"collections": {"team": {"remote": "h:1", "token": "t"}}}"#)?;
    let origin = rig.home.read()?.collections.remove("team").ok_or("an origin")?;
    let wanted = Remote { address: "h:1".to_owned(), token: Secret::new("t"), collection: "team".to_owned() };
    assert_eq!(origin, Origin::Remote(wanted));
    Ok(())
}

#[test]
fn a_file_put_into_the_home_is_read_back_replaced_and_removed() -> Tested {
    let rig = Rig::new()?;
    assert_eq!(rig.home.get("note.txt")?, None);
    rig.home.put("note.txt", b"one")?;
    rig.home.put("note.txt", b"two")?;
    assert_eq!(rig.home.get("note.txt")?, Some(b"two".to_vec()));
    assert_eq!(rig.home.get("note.txt.new")?, None);
    rig.home.remove("note.txt")?;
    rig.home.remove("note.txt")?;
    assert_eq!(rig.home.get("note.txt")?, None);
    Ok(())
}

#[test]
fn stores_are_listed_and_a_store_is_erased_by_name() -> Tested {
    let rig = Rig::new()?;
    assert_eq!(rig.home.stores()?, Vec::<String>::new());
    rig.home.files.write(&rig.home.store("notes").join("segment"), b"x")?;
    rig.home.files.write(&rig.home.store("mail").join("segment"), b"y")?;
    let mut stores = rig.home.stores()?;
    stores.sort();
    assert_eq!(stores, ["mail", "notes"]);
    rig.home.erase("notes")?;
    assert_eq!(rig.home.stores()?, ["mail"]);
    Ok(())
}

#[test]
fn a_store_records_its_source_or_none_when_it_has_no_readable_manifest() -> Tested {
    let rig = Rig::new()?;
    let folder = rig.folder("notes", &[("vpn.md", VPN)])?;
    rig.add("notes", &folder)?;
    let engine = rig.engine()?;
    sync(&engine, &[], Wait::Words)?;
    drop(engine);
    assert_eq!(stored_source(&rig.home, "notes")?, Some(folder.to_string_lossy().into_owned()));
    rig.home.files.write(&rig.home.store("damaged").join("MANIFEST-1"), b"not a manifest")?;
    assert_eq!(stored_source(&rig.home, "damaged")?, None);
    rig.home.files.write(&rig.home.store("mail").join("junk"), b"x")?;
    assert_eq!(stored_source(&rig.home, "mail")?, None);
    rig.home.files.write(&rig.home.folder.join("stores").join("flat"), b"x")?;
    let refused = stored_source(&rig.home, "flat").err().ok_or("a fault")?;
    let Fault::Refused(reason) = &refused else { return Err(format!("{refused:?}").into()) };
    assert!(reason.contains("stores"), "{reason}");
    Ok(())
}

#[test]
fn a_store_cannot_be_erased_by_a_name_that_names_no_collection() -> Tested {
    let rig = Rig::new()?;
    let fault = rig.home.erase("../home").err().ok_or("a fault")?;
    assert!(matches!(fault, Fault::Refused(_)), "{fault:?}");
    Ok(())
}

#[test]
fn a_change_reads_edits_and_writes_the_configuration_and_returns_what_the_edit_gives() -> Tested {
    let rig = Rig::new()?;
    let count = change(&rig.home, |config| {
        config.listen = Some("127.0.0.1:7000".to_owned());
        Ok(config.collections.len())
    })?;
    assert_eq!(count, 0);
    assert_eq!(rig.home.read()?.listen.as_deref(), Some("127.0.0.1:7000"));
    Ok(())
}

#[test]
fn a_change_that_fails_leaves_the_configuration_as_it_was() -> Tested {
    let rig = Rig::new()?;
    rig.home.write(&full()?)?;
    let fault = change::<()>(&rig.home, |config| {
        config.listen = None;
        Err(Fault::refused("not this"))
    });
    assert_eq!(fault, Err(Fault::Refused("not this".to_owned())));
    assert_eq!(rig.home.read()?, full()?);
    Ok(())
}

#[test]
fn a_change_while_another_process_changes_waits_five_seconds_of_the_clock_then_says_so() -> Tested {
    let rig = Rig::new()?;
    let _other = Lock::file(&rig.home.folder.join("sift.json.lock"))?;
    let before = rig.clock.now();
    let fault = change(&rig.home, |_| Ok(())).err().ok_or("a fault")?;
    let wanted =
        format!("another sift process is changing the configuration in {}: try again", rig.home.folder.display());
    assert_eq!(fault, Fault::Failed(wanted));
    assert_eq!(rig.clock.now().since(before), Duration::from_secs(5));
    assert!(rig.clock.now() > Moment::at(0));
    Ok(())
}

#[test]
fn retargeting_a_folder_collection_changes_only_its_source() -> Tested {
    let mut config = full()?;
    config.retarget("notes", Path::new("data/moved"))?;
    let moved = Origin::Folder(PathBuf::from("data/moved"));
    assert_eq!(config.collections.get("notes"), Some(&moved));
    assert_eq!(config.collections.get("team"), full()?.collections.get("team"));
    Ok(())
}

#[test]
fn retargeting_a_missing_remote_or_badly_named_collection_is_refused() -> Tested {
    let mut config = full()?;
    assert_eq!(
        config.retarget("ghost", Path::new("x")),
        Err(Fault::Refused("there is no collection `ghost`".to_owned()))
    );
    assert_eq!(
        config.retarget("team", Path::new("x")),
        Err(Fault::Refused("the collection `team` has a remote source: move changes a folder source only".to_owned()))
    );
    let refused = config.retarget("Bad Name", Path::new("x"));
    assert!(refused.as_ref().is_err_and(|fault| fault.to_string().contains("cannot name a collection")));
    assert_eq!(config, full()?);
    Ok(())
}

#[test]
fn a_configuration_without_a_ranker_worker_reads_as_none_and_one_with_it_reads_it() -> Tested {
    let rig = Rig::new()?;
    rig.home.put(CONFIG, br#"{"ranker": "r", "collections": {}}"#)?;
    assert_eq!(rig.home.read()?.ranker_worker, None);
    rig.home.put(CONFIG, br#"{"ranker": "r", "ranker_worker": "t@h:1", "collections": {}}"#)?;
    assert_eq!(rig.home.read()?.ranker_worker, Some(WorkerAt::parse("t@h:1")?));
    rig.home.put(CONFIG, br#"{"ranker": "r", "ranker_worker": "", "collections": {}}"#)?;
    let fault = rig.home.read().err().ok_or("a fault")?;
    assert!(fault.to_string().contains("`ranker_worker` must not be empty"), "{fault}");
    Ok(())
}

#[test]
fn a_configuration_that_names_a_collection_twice_is_refused_naming_it() -> Tested {
    let rig = Rig::new()?;
    rig.home.put(CONFIG, br#"{"collections": {"notes": {"folder": "a"}, "notes": {"folder": "b"}}}"#)?;
    let fault = rig.home.read().err().ok_or("a fault")?;
    assert!(fault.to_string().contains("`notes` is named twice"), "{fault}");
    Ok(())
}
