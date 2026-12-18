use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::Clock;
use sift_serve::home::{CONFIG, Config, Home, Remote, Source, named};
use sift_store::disk::Disk;
use sift_store::failure::Failure;
use sift_store::lock::Lock;
use sift_testkit::clock::{Still, Ticking};
use sift_testkit::memory::Memory;
use sift_testkit::seeded::Seeded;

use crate::common::{Site, Tested, opened};

const CHARSET: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789-_";

#[test]
fn a_name_of_64_characters_names_a_collection_and_one_of_65_does_not() {
    assert!(named(&"a".repeat(64)).is_ok());
    assert!(named(&"a".repeat(65)).is_err());
    assert!(named("a").is_ok());
    assert!(named("0-9_z").is_ok());
}

#[test]
fn names_that_start_badly_or_use_other_characters_are_refused_with_the_rule() {
    for bad in ["", "-a", "_a", "Notes", "nOtes", "a b", "a.b", "a/b", "..", "ä", "a\\b", "a:b"] {
        let refusal = named(bad).err().unwrap_or_default();
        assert!(refusal.contains("cannot name a collection"), "`{bad}` gave `{refusal}`");
        assert!(refusal.contains("up to 64 lower-case letters"), "`{bad}` gave `{refusal}`");
    }
}

fn read_error(json: &str) -> Result<String, Box<dyn std::error::Error>> {
    let site = Site::new()?;
    let home = site.home("home");
    home.put(CONFIG, json.as_bytes())?;
    Ok(home.read().err().unwrap_or_default())
}

#[test]
fn every_malformed_config_is_refused_with_a_message_that_says_what_to_change() -> Tested {
    let cases = [
        ("{\"nope\": 1}", "the unknown key `nope`: the keys are model, worker, listen, token, collections"),
        ("{\"model\": 5}", "`model` must be a text"),
        ("{\"model\": \"\"}", "`model` must not be empty"),
        ("{\"worker\": \"\"}", "`worker` must not be empty"),
        ("{\"listen\": \"\"}", "`listen` must not be empty"),
        ("{\"token\": \"\"}", "`token` must not be empty"),
        ("{", "is not JSON"),
        ("", "is not JSON"),
        ("[]", "the file is not an object"),
        ("{\"collections\": []}", "`collections` is not an object"),
        ("{\"collections\": {\"a\": 1}}", "collection `a` is not an object"),
        ("{\"collections\": {\"Big\": {\"folder\": \"x\"}}}", "cannot name a collection"),
        ("{\"collections\": {\"a\": {\"folder\": \"\"}}}", "`folder` must not be empty"),
        ("{\"collections\": {\"a\": {\"folder\": null}}}", "collection `a` names no folder"),
        ("{\"collections\": {\"a\": {\"folder\": \"x\", \"nope\": 1}}}", "the unknown key `nope`: the keys are folder"),
        (
            "{\"collections\": {\"a\": {\"folder\": \"x\", \"token\": \"t\"}}}",
            "the unknown key `token`: the keys are folder",
        ),
        ("{\"collections\": {\"a\": {\"folder\": \"x\", \"remote\": \"h:1\"}}}", "the unknown key `remote`"),
        ("{\"collections\": {\"a\": {\"remote\": \"h:1\"}}}", "collection `a` lacks `token`"),
        ("{\"collections\": {\"a\": {\"token\": \"t\"}}}", "collection `a` lacks `remote`"),
        ("{\"collections\": {\"a\": {}}}", "collection `a` lacks `remote`"),
        ("{\"collections\": {\"a\": {\"remote\": \"\", \"token\": \"t\"}}}", "`remote` must not be empty"),
        ("{\"collections\": {\"a\": {\"remote\": \"h:1\", \"token\": \"\"}}}", "`token` must not be empty"),
        (
            "{\"collections\": {\"a\": {\"remote\": \"h:1\", \"token\": \"t\", \"collection\": \"\"}}}",
            "`collection` must not be empty",
        ),
        (
            "{\"collections\": {\"a\": {\"remote\": \"h:1\", \"token\": \"t\", \"collection\": \"Up\"}}}",
            "cannot name a collection",
        ),
        (
            "{\"collections\": {\"a\": {\"remote\": \"h:1\", \"token\": \"t\", \"nope\": 1}}}",
            "the keys are remote, token, collection",
        ),
    ];
    for (json, expected) in cases {
        let message = read_error(json)?;
        assert!(message.contains(expected), "`{json}` gave `{message}`, which lacks `{expected}`");
        assert!(message.contains(CONFIG), "`{json}` gave `{message}`, which does not name the file");
    }
    Ok(())
}

#[test]
fn a_remote_collection_defaults_to_the_name_it_is_held_under() -> Tested {
    let site = Site::new()?;
    let home = site.home("home");
    home.put(CONFIG, b"{\"collections\": {\"far\": {\"remote\": \"10.0.0.1:9\", \"token\": \"t\"}}}")?;
    let (config, _) = home.read()?;
    let expected = Source::Remote(Remote {
        address: "10.0.0.1:9".to_owned(),
        token: "t".to_owned(),
        collection: "far".to_owned(),
    });
    assert_eq!(config.collections.get("far"), Some(&expected));
    Ok(())
}

#[test]
fn a_missing_config_reads_as_the_empty_one_and_an_empty_object_too() -> Tested {
    let site = Site::new()?;
    let home = site.home("home");
    assert_eq!(home.read()?, (Config::default(), Vec::new()));
    home.put(CONFIG, b"{}")?;
    assert_eq!(home.read()?, (Config::default(), b"{}".to_vec()));
    Ok(())
}

fn drawn(seeded: &mut Seeded) -> String {
    let length = 1 + seeded.below(64);
    let first = CHARSET.get(..36).unwrap_or_default();
    let mut name = String::new();
    for place in 0..length {
        let set = if place == 0 { first } else { CHARSET };
        let pick = usize::try_from(seeded.below(u64::try_from(set.len()).unwrap_or(1))).unwrap_or(0);
        name.push(set.get(pick).copied().map_or('a', char::from));
    }
    name
}

fn text(seeded: &mut Seeded) -> String {
    let pieces = ["a", " ", "\"", "\\", "é", "日本", "/", "\n", "🙂", "x y", "{}", "\t"];
    let mut out = String::from("t");
    for _ in 0..=seeded.below(6) {
        let pick = usize::try_from(seeded.below(u64::try_from(pieces.len()).unwrap_or(1))).unwrap_or(0);
        out.push_str(pieces.get(pick).copied().unwrap_or("a"));
    }
    out
}

fn config(seeded: &mut Seeded) -> Config {
    let mut config = Config::default();
    let optional = |seeded: &mut Seeded| (seeded.below(2) == 0).then(|| text(seeded));
    config.model = optional(seeded).map(PathBuf::from);
    config.worker = optional(seeded);
    config.listen = optional(seeded);
    config.token = optional(seeded);
    for _ in 0..seeded.below(5) {
        let name = drawn(seeded);
        let source = if seeded.below(2) == 0 {
            Source::Folder(PathBuf::from(text(seeded)))
        } else {
            Source::Remote(Remote { address: text(seeded), token: text(seeded), collection: drawn(seeded) })
        };
        config.collections.insert(name, source);
    }
    config
}

#[test]
fn a_config_that_is_printed_reads_back_as_the_same_config_for_any_seeded_config() -> Tested {
    let site = Site::new()?;
    let home = site.home("home");
    let mut seeded = Seeded::new(4);
    for _ in 0..60 {
        let wanted = config(&mut seeded);
        home.write(&wanted)?;
        let (read, bytes) = home.read()?;
        assert_eq!(read, wanted);
        assert_eq!(Some(bytes), home.get(CONFIG)?);
        home.write(&read)?;
        assert_eq!(home.read()?.0, wanted, "printing again must change nothing");
    }
    Ok(())
}

#[test]
fn a_folder_with_a_foreign_file_and_no_config_is_no_home_and_is_not_locked() -> Tested {
    let site = Site::new()?;
    let home = site.home("home");
    fs::create_dir_all(&home.folder)?;
    fs::write(home.folder.join("holiday.jpg"), b"not ours")?;
    let message = home.read().err().unwrap_or_default();
    assert!(message.contains("`holiday.jpg`") && message.contains("no sift 4 home"), "{message}");
    let refused = opened(&home).err();
    assert!(
        matches!(refused, Some(Failure::Refused { ref reason, .. }) if reason.contains("no sift 4 home")),
        "{refused:?}"
    );
    assert!(!home.folder.join("LOCK").exists(), "a refused folder must not get a LOCK file");
    assert!(!home.folder.join("stores").exists());
    Ok(())
}

#[test]
fn a_foreign_file_next_to_a_config_is_left_alone() -> Tested {
    let site = Site::new()?;
    let home = site.home("home");
    home.write(&Config::default())?;
    fs::write(home.folder.join("holiday.jpg"), b"kept")?;
    let engine = opened(&home)?;
    drop(engine);
    assert_eq!(fs::read(home.folder.join("holiday.jpg"))?, b"kept");
    Ok(())
}

#[test]
fn a_home_that_was_opened_once_opens_again_without_a_config() -> Tested {
    let site = Site::new()?;
    let home = site.home("home");
    drop(opened(&home)?);
    assert!(home.folder.join("LOCK").exists());
    assert_eq!(home.read()?.0, Config::default());
    drop(opened(&home)?);
    Ok(())
}

#[test]
fn put_replaces_the_file_whole_and_clears_a_stale_draft() -> Tested {
    let site = Site::new()?;
    let home = site.home("home");
    home.put("thing.json", b"first")?;
    fs::write(home.folder.join("thing.json.new"), b"a draft that a crash left behind")?;
    home.put("thing.json", b"second, and longer")?;
    assert_eq!(fs::read(home.folder.join("thing.json"))?, b"second, and longer");
    assert!(!home.folder.join("thing.json.new").exists());
    home.put("thing.json", b"")?;
    assert_eq!(home.get("thing.json")?, Some(Vec::new()));
    Ok(())
}

#[test]
fn get_of_a_missing_file_is_none_and_dropping_it_is_no_error() -> Tested {
    let site = Site::new()?;
    let home = site.home("home");
    assert_eq!(home.get("nothing")?, None);
    home.drop_file("nothing")?;
    home.put("something", b"x")?;
    home.drop_file("something")?;
    assert_eq!(home.get("something")?, None);
    Ok(())
}

#[test]
fn erase_refuses_a_bad_name_and_keeps_every_store_while_it_erases_a_good_one() -> Tested {
    let site = Site::new()?;
    let home = site.home("home");
    for name in ["keep", "other"] {
        fs::create_dir_all(home.store(name))?;
        fs::write(home.store(name).join("file"), b"x")?;
    }
    for bad in ["..", "../keep", "Keep", "", "a/b", "-x"] {
        assert!(home.erase(bad).is_err(), "`{bad}` must be refused");
    }
    assert_eq!(home.stores()?, ["keep", "other"]);
    home.erase("keep")?;
    assert_eq!(home.stores()?, ["other"]);
    home.erase("keep")?;
    Ok(())
}

#[test]
fn a_file_that_cannot_be_replaced_or_dropped_is_reported_with_the_reason() -> Tested {
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    for change in 0..3 {
        let files = Arc::new(Memory::new(Arc::clone(&clock)));
        let home = Home::new(Path::new("home"), files.clone(), Arc::clone(&clock));
        files.crash_at(change);
        let refused = home.put("door.json", b"{}").err().unwrap_or_default();
        assert!(refused.contains("the process crashed"), "change {change}: {refused}");
    }
    let files = Arc::new(Memory::new(Arc::clone(&clock)));
    let home = Home::new(Path::new("home"), files.clone(), clock);
    home.put("door.json", b"{}")?;
    files.crash_at(files.changes());
    assert!(home.drop_file("door.json").err().unwrap_or_default().contains("the process crashed"));
    Ok(())
}

#[test]
fn names_windows_keeps_for_devices_are_refused_and_longer_ones_are_not() {
    for device in ["con", "prn", "aux", "nul", "com1", "com9", "lpt1", "lpt9"] {
        let refusal = named(device).err().unwrap_or_default();
        assert!(refusal.contains("names a device on Windows"), "{device}: {refusal}");
    }
    for fine in ["console", "nullable", "com10", "com0", "lpt", "auxiliary"] {
        assert!(named(fine).is_ok(), "{fine}");
    }
}

#[test]
fn a_config_change_waits_for_another_process_and_gives_up_after_five_seconds() -> Tested {
    let site = Site::new()?;
    let folder = site.dir.path().join("home");
    std::fs::create_dir_all(&folder)?;
    let ticking = Arc::new(Ticking::default());
    ticking.tick(Duration::from_secs(2));
    let clock: Arc<dyn Clock> = Arc::<Ticking>::clone(&ticking);
    let home = Home::new(&folder, Arc::new(Disk::new(Arc::clone(&clock))), clock);
    let _other = Lock::file(&folder.join("sift.json.lock"))?;
    let refused = home.changing(|_| Ok(())).err().ok_or("a refusal")?;
    assert!(refused.starts_with("another sift process is changing the configuration in "), "{refused}");
    Ok(())
}
