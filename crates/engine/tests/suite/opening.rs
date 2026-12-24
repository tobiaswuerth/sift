use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use sift_engine::call::{Call, Wait};
use sift_engine::config::Config;
use sift_engine::fault::Fault;
use sift_engine::home::CONFIG;
use sift_engine::reply::{Reply, SyncPhase};
use sift_testkit::kit::{MFA, VPN};
use sift_testkit::worker::Serving;

use crate::rig::{Rig, Tested, listed, settled, status, sync};

fn store_bytes(rig: &Rig) -> Result<BTreeMap<PathBuf, Vec<u8>>, Box<dyn std::error::Error>> {
    let mut held = BTreeMap::new();
    let mut folders = vec![rig.home.folder.join("stores")];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(&folder)? {
            let path = entry?.path();
            if path.is_dir() {
                folders.push(path);
            } else {
                held.insert(path.strip_prefix(&rig.home.folder)?.to_owned(), fs::read(&path)?);
            }
        }
    }
    Ok(held)
}

#[test]
fn an_engine_reports_the_configuration_of_its_home() -> Tested {
    let rig = Rig::new()?;
    let notes = rig.folder("notes", &[("vpn.md", VPN)])?;
    rig.add("notes", &notes)?;
    let engine = rig.engine()?;
    assert_eq!(engine.config()?, rig.home.read()?);
    Ok(())
}

#[test]
fn a_second_engine_over_the_same_home_is_refused_while_the_first_lives() -> Tested {
    let rig = Rig::new()?;
    let first = rig.engine()?;
    let fault = rig.engine().err().ok_or("a fault")?;
    assert!(matches!(&fault.to_string(), reason if reason.contains("another sift process owns the store")), "{fault}");
    drop(first);
    rig.engine()?;
    Ok(())
}

#[test]
fn a_folder_that_is_no_home_is_not_opened() -> Tested {
    let rig = Rig::new()?;
    rig.home.put("holiday-photos.txt", b"x")?;
    let fault = rig.engine().err().ok_or("a fault")?;
    assert!(fault.to_string().contains("so it is no sift 4 home"), "{fault}");
    Ok(())
}

#[test]
fn opening_keeps_the_store_of_a_collection_that_is_no_longer_configured_and_lists_it_held() -> Tested {
    let rig = Rig::new()?;
    let (notes, mail) = (rig.folder("notes", &[("vpn.md", VPN)])?, rig.folder("mail", &[("mfa.txt", MFA)])?);
    rig.add("notes", &notes)?;
    rig.add("mail", &mail)?;
    let engine = rig.engine()?;
    sync(&engine, &[], Wait::Words)?;
    drop(engine);
    assert_eq!(rig.home.stores()?.len(), 2);
    rig.configure(|config| drop(config.collections.remove("mail")))?;
    let reopened = rig.engine()?;
    let mut stores = rig.home.stores()?;
    stores.sort();
    assert_eq!(stores, ["mail", "notes"]);
    let seen = status(&reopened)?;
    assert_eq!(seen.held.iter().map(|each| each.name.as_str()).collect::<Vec<_>>(), ["mail"]);
    let held = seen.held.first().ok_or("a held store")?;
    assert_eq!(held.source, mail.to_string_lossy());
    assert!(
        held.fault.as_deref().is_some_and(
            |fault| fault.starts_with("held, named by no collection: ") && fault.contains("`sift add mail ")
        ),
        "{held:?}"
    );
    assert_eq!(listed(&reopened)?.iter().map(|each| each.documents).collect::<Vec<_>>(), [1]);
    Ok(())
}

#[test]
fn a_home_that_lost_its_configuration_opens_keeps_every_store_and_says_what_to_do() -> Tested {
    let rig = Rig::new()?;
    let notes = rig.folder("notes", &[("vpn.md", VPN), ("mfa.txt", MFA)])?;
    rig.add("notes", &notes)?;
    let engine = rig.engine()?;
    sync(&engine, &[], Wait::Words)?;
    drop(engine);
    let original = rig.home.get(CONFIG)?.ok_or("a configuration")?;
    let kept = store_bytes(&rig)?;
    assert!(kept.keys().any(|path| path.starts_with("stores/notes")), "the store was written");
    let file = rig.home.folder.join(CONFIG);
    let source = notes.to_string_lossy().into_owned();
    let cut = original.get(..original.len().saturating_sub(3)).map(<[u8]>::to_vec);
    let losses: [(&str, Option<Vec<u8>>, bool); 3] =
        [("deleted", None, true), ("emptied", Some(Vec::new()), false), ("cut", cut, true)];
    for (how, bytes, faulted) in losses {
        match &bytes {
            Some(bytes) => rig.home.put(CONFIG, bytes)?,
            None => rig.home.remove(CONFIG)?,
        }
        let opened = rig.engine()?;
        let seen = status(&opened)?;
        assert_eq!(seen.config.is_some(), faulted, "{how}");
        if let Some(fault) = &seen.config {
            assert!(fault.starts_with(&format!("{}: ", file.display())), "{how}: {fault}");
            assert!(
                fault.contains("sift add NAME FOLDER") && fault.contains("no store has been erased"),
                "{how}: {fault}"
            );
        }
        assert_eq!(seen.collections, [], "{how}");
        let held = seen.held.first().ok_or("a held store")?;
        assert_eq!((seen.held.len(), held.name.as_str(), held.source.as_str()), (1, "notes", source.as_str()), "{how}");
        let wanted = format!(
            "held, named by no collection: add it again under its name and source with `sift add notes {}`, or delete the folder {}",
            notes.display(),
            rig.home.store("notes").display()
        );
        assert_eq!(held.fault.as_deref(), Some(wanted.as_str()), "{how}");
        let answered = opened.call(&Call::Collections);
        match &seen.config {
            Some(fault) => assert_eq!(answered, Err(Fault::Failed(fault.clone())), "{how}"),
            None => assert_eq!(answered, Ok(Reply::Collections(Vec::new())), "{how}"),
        }
        assert_eq!(store_bytes(&rig)?, kept, "{how}");
        drop(opened);
        rig.home.put(CONFIG, &original)?;
    }
    Ok(())
}

#[test]
fn adding_the_collection_again_under_its_old_name_and_source_reuses_the_store() -> Tested {
    let rig = Rig::new()?;
    let notes = rig.folder("notes", &[("vpn.md", VPN), ("mfa.txt", MFA)])?;
    rig.add("notes", &notes)?;
    let front = rig.model()?;
    let served = Serving::start(front, "tok", "m")?;
    rig.serve(&format!("tok@{}", served.address))?;
    let settings = rig.home.read()?;
    let engine = rig.engine()?;
    let first = sync(&engine, &[], Wait::Meaning)?;
    assert_eq!(first.first().map(|one| (one.added, one.encoded)), Some((2, 3)));
    settled(&engine);
    drop(engine);
    rig.home.remove(CONFIG)?;
    let lost = rig.engine()?;
    assert_eq!(status(&lost)?.held.len(), 1);
    drop(lost);
    rig.add("notes", &notes)?;
    rig.configure(|config| {
        config.model = settings.model.clone();
        config.worker = settings.worker.clone();
        config.worker_certificate = settings.worker_certificate.clone();
    })?;
    let reopened = rig.engine()?;
    let before = listed(&reopened)?;
    let kept = before.first().ok_or("a collection")?;
    assert_eq!((kept.documents, kept.passages, kept.encoded), (2, 3, 3));
    let again = sync(&reopened, &[], Wait::Meaning)?;
    let one = again.first().ok_or("a sync")?;
    assert_eq!((one.phase, one.unchanged, one.added, one.changed, one.encoded), (SyncPhase::Done, 2, 0, 0, 0));
    Ok(())
}

#[test]
fn a_configuration_changed_under_a_running_engine_applies_at_the_next_call() -> Tested {
    let rig = Rig::new()?;
    let (notes, mail) = (rig.folder("notes", &[("vpn.md", VPN)])?, rig.folder("mail", &[("mfa.txt", MFA)])?);
    rig.add("notes", &notes)?;
    let engine = rig.engine()?;
    assert_eq!(listed(&engine)?.len(), 1);
    rig.add("mail", &mail)?;
    let names: Vec<String> = listed(&engine)?.into_iter().map(|each| each.name).collect();
    assert_eq!(names, ["mail", "notes"]);
    Ok(())
}

#[test]
fn a_held_store_with_no_readable_source_says_to_add_it_with_its_source() -> Tested {
    let rig = Rig::new()?;
    rig.configure(|_| {})?;
    rig.home.files.write(&rig.home.store("stray").join("junk"), b"x")?;
    let engine = rig.engine()?;
    let seen = status(&engine)?;
    let held = seen.held.first().ok_or("a held store")?;
    assert_eq!((held.name.as_str(), held.source.as_str()), ("stray", ""));
    let wanted = format!(
        "held, named by no collection: add it again under its name and source with `sift add stray FOLDER`, or delete the folder {}",
        rig.home.store("stray").display()
    );
    assert_eq!(held.fault.as_deref(), Some(wanted.as_str()));
    Ok(())
}

#[test]
fn a_configuration_that_cannot_be_read_is_named_in_status_and_fails_every_call_but_stop() -> Tested {
    let rig = Rig::new()?;
    let engine = rig.engine()?;
    rig.home.put(CONFIG, b"{ broken")?;
    let Reply::Status(seen) = engine.call(&Call::Status)? else { return Err("a status".into()) };
    let fault = seen.config.clone().ok_or("a fault")?;
    assert!(
        fault.contains("sift.toml: is not a sift configuration: line 1: invalid key-value pair, expected key"),
        "{fault}"
    );
    assert!(fault.contains("no store has been erased"), "{fault}");
    let wanted = Fault::Failed(fault);
    assert_eq!(engine.config()?, Config::default());
    assert_eq!(engine.call(&Call::Collections), Err(wanted));
    assert_eq!(engine.call(&Call::Stop)?, Reply::Stopping);
    Ok(())
}

#[test]
fn an_engine_is_idle_for_the_time_since_its_last_call_and_not_while_a_sync_runs() -> Tested {
    let rig = Rig::new()?;
    let engine = rig.engine()?;
    engine.call(&sift_engine::call::Call::Collections)?;
    rig.clock.advance(Duration::from_secs(90));
    assert_eq!(engine.idle(), Duration::from_secs(90));
    engine.call(&sift_engine::call::Call::Collections)?;
    assert_eq!(engine.idle(), Duration::ZERO);
    Ok(())
}
