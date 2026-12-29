use std::ffi::OsStr;
use std::fs;
use std::time::Duration;

use sift_core::held::Asker;
use sift_engine::access::Granted;
use sift_engine::call::{Call, Searched, Wait};
use sift_engine::engine::call_with;
use sift_engine::fault::Fault;
use sift_engine::reply::Reply;
use sift_search::answer::LACKING;
use sift_store::lock::Lock;
use sift_store::manifest::{FORMAT, Manifest, Segment};
use sift_store::publish::publish;
use sift_sync::report::Loss;
use sift_testkit::kit::{MFA, VPN};

use crate::rig::{Rig, Tested, answered, listed, read, reading, searched, searching, settled, status, sync};

const UNOPENED: &str = "its store could not be opened: `sift status` says why and what to do";

fn owned_by_another(rig: &Rig) -> String {
    format!("another sift process owns the store at {}: stop it first", rig.home.store("notes").display())
}

#[test]
fn a_collection_whose_store_another_process_holds_is_left_out_of_a_search_with_the_reason() -> Tested {
    let rig = Rig::new()?;
    let folder = rig.folder("notes", &[("vpn.md", VPN)])?;
    rig.add("notes", &folder)?;
    let _other = Lock::hold(&rig.home.store("notes"))?;
    let engine = rig.engine()?;
    let found = answered(&engine, &searching(&["wireguard"], &[], 4_000))?;
    assert_eq!(found.hits, []);
    assert_eq!(found.partial, Some(format!("notes was left out: {UNOPENED}")));
    Ok(())
}

#[test]
fn what_a_collection_that_cannot_be_opened_may_hold_is_neither_refused_nor_called_absent() -> Tested {
    let rig = Rig::new()?;
    let notes = rig.folder("notes", &[("vpn.md", VPN)])?;
    rig.add("notes", &notes)?;
    let folder = rig.folder("birds", &[("gull.md", "a gull cries")])?;
    rig.add("birds", &folder)?;
    let _other = Lock::hold(&rig.home.store("notes"))?;
    let engine = rig.engine()?;
    sync(&engine, &["birds"], Wait::Words)?;
    let left = format!("notes was left out: {UNOPENED}");
    let found = answered(&engine, &searching(&["gull wireguard"], &[], 4_000))?;
    assert_eq!((found.hits.len(), found.absent, found.partial.as_ref()), (1, Vec::new(), Some(&left)));
    let filter = Some("year = 2020".to_owned());
    let filtered = answered(&engine, &Call::Search(Searched { filter, ..searched(&["gull"], &[], 4_000) }))?;
    assert_eq!((filtered.hits.len(), filtered.partial), (0, Some(format!("{left}; birds holds no field `year`"))));
    Ok(())
}

#[test]
fn a_broken_collection_is_listed_with_its_fault_synced_as_failed_and_read_as_missed() -> Tested {
    let rig = Rig::new()?;
    let folder = rig.folder("notes", &[("vpn.md", VPN)])?;
    rig.add("notes", &folder)?;
    let _other = Lock::hold(&rig.home.store("notes"))?;
    let engine = rig.engine()?;
    let reason = owned_by_another(&rig);
    let all = listed(&engine)?;
    assert_eq!(all.iter().map(|each| each.fault.clone()).collect::<Vec<_>>(), [Some(reason.clone())]);
    assert_eq!(all.iter().map(|each| each.source.clone()).collect::<Vec<_>>(), [folder.to_string_lossy()]);
    let synced = sync(&engine, &[], Wait::Meaning)?;
    assert_eq!(synced.iter().map(|each| each.fault.clone()).collect::<Vec<_>>(), [Some(reason)]);
    assert!(Reply::Synced(synced).faulted());
    let documents = read(&engine, &["notes/vpn.md:1-2"], 1_000)?;
    assert_eq!(documents.failed.iter().map(|missed| &missed.reason).collect::<Vec<_>>(), [UNOPENED]);
    assert!(Reply::Documents(documents).faulted());
    let seen = status(&engine)?;
    assert_eq!(seen.collections, []);
    assert_eq!(seen.broken.iter().map(|each| each.name.as_str()).collect::<Vec<_>>(), ["notes"]);
    Ok(())
}

#[test]
fn a_broken_collection_is_opened_again_after_thirty_seconds_once_the_store_is_free() -> Tested {
    let rig = Rig::new()?;
    let folder = rig.folder("notes", &[("vpn.md", VPN), ("mfa.txt", MFA)])?;
    rig.add("notes", &folder)?;
    let other = Lock::hold(&rig.home.store("notes"))?;
    let engine = rig.engine()?;
    drop(other);
    rig.clock.advance(Duration::from_secs(29));
    assert_eq!(listed(&engine)?.iter().filter(|each| each.fault.is_some()).count(), 1);
    rig.clock.advance(Duration::from_secs(1));
    assert_eq!(listed(&engine)?.iter().filter(|each| each.fault.is_some()).count(), 0);
    sync(&engine, &[], Wait::Words)?;
    let found = answered(&engine, &searching(&["authenticator"], &[], 4_000))?;
    assert_eq!(found.hits.len(), 1);
    assert_eq!(found.partial, None);
    Ok(())
}

#[test]
fn a_read_naming_a_broken_collection_fails_with_its_fault_while_others_are_read() -> Tested {
    let rig = Rig::new()?;
    let (notes, mail) = (rig.folder("notes", &[("vpn.md", VPN)])?, rig.folder("mail", &[("mfa.txt", MFA)])?);
    rig.add("notes", &notes)?;
    rig.add("mail", &mail)?;
    let _other = Lock::hold(&rig.home.store("notes"))?;
    let engine = rig.engine()?;
    sync(&engine, &["mail"], Wait::Words)?;
    let fault = engine.call(&reading(&["notes/vpn.md:1-2"], 1_000));
    let Ok(Reply::Documents(documents)) = fault else { return Err("documents".into()) };
    assert_eq!(documents.failed.len(), 1);
    assert_eq!(read(&engine, &["mail/mfa.txt:1-1"], 1_000)?.read.len(), 1);
    let refused = engine.call(&reading(&[], 1)).err();
    assert!(matches!(refused, Some(Fault::Misasked(_))), "{refused:?}");
    Ok(())
}

fn manifest_of(rig: &Rig, name: &str) -> Result<std::path::PathBuf, Box<dyn std::error::Error>> {
    let store = rig.home.store(name);
    let mut names: Vec<String> = fs::read_dir(&store)?
        .filter_map(Result::ok)
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    let manifest = names.into_iter().find(|entry| entry.starts_with("MANIFEST-")).ok_or("a manifest")?;
    Ok(store.join(manifest))
}

#[test]
fn a_store_that_does_not_open_is_listed_with_its_reason_while_others_serve() -> Tested {
    let rig = Rig::new()?;
    let (notes, mail) = (rig.folder("notes", &[("vpn.md", VPN)])?, rig.folder("mail", &[("mfa.txt", MFA)])?);
    rig.add("notes", &notes)?;
    rig.add("mail", &mail)?;
    let engine = rig.engine()?;
    sync(&engine, &[], Wait::Words)?;
    settled(&engine);
    drop(engine);
    let another = Manifest { number: 99, format: FORMAT + 1, ..Manifest::default() };
    fs::write(rig.home.store("notes").join("MANIFEST-99"), another.encode())?;
    let reopened = rig.engine()?;
    let seen = status(&reopened)?;
    assert_eq!(seen.collections.iter().map(|each| each.described.name.as_str()).collect::<Vec<_>>(), ["mail"]);
    let broken = seen.broken.first().ok_or("a broken collection")?;
    assert_eq!(broken.name, "notes");
    let fault = broken.fault.as_deref().ok_or("a fault")?;
    assert!(fault.ends_with("the store is of another format: delete it and sync anew"), "{fault}");
    let all = listed(&reopened)?;
    assert_eq!(all.iter().map(|each| each.name.as_str()).collect::<Vec<_>>(), ["mail", "notes"]);
    let found = answered(&reopened, &searching(&["authenticator"], &[], 4_000))?;
    assert_eq!(found.hits.len(), 1);
    assert!(found.hits.first().is_some_and(|hit| hit.at.starts_with("mail/")), "{found:?}");
    assert_eq!(found.partial, Some(format!("notes was left out: {UNOPENED}")));
    Ok(())
}

#[test]
fn a_store_whose_manifest_is_damaged_says_so_and_the_next_sync_derives_it_anew() -> Tested {
    let rig = Rig::new()?;
    rig.add("notes", &rig.folder("notes", &[("vpn.md", VPN)])?)?;
    let engine = rig.engine()?;
    sync(&engine, &[], Wait::Words)?;
    settled(&engine);
    drop(engine);
    let manifest = manifest_of(&rig, "notes")?;
    fs::write(&manifest, b"")?;
    let reopened = rig.engine()?;
    let shown = status(&reopened)?;
    let faults: Vec<Option<String>> = shown.collections.into_iter().map(|one| one.described.fault).collect();
    assert_eq!((faults, shown.broken.len()), (vec![Some(format!("{LACKING}: {}", manifest.display()))], 0));
    let before = answered(&reopened, &searching(&["wireguard"], &[], 4_000))?;
    assert_eq!((before.hits.len(), before.partial), (0, Some(format!("notes {LACKING}"))));
    let synced = sync(&reopened, &[], Wait::Words)?;
    let one = synced.first().ok_or("a sync")?;
    let lost = Loss { path: manifest.display().to_string(), reason: "is damaged".to_owned() };
    assert_eq!((one.added, one.lost.clone(), one.fault.clone()), (1, vec![lost], None));
    settled(&reopened);
    let after = answered(&reopened, &searching(&["wireguard"], &[], 4_000))?;
    assert_eq!((after.hits.len(), after.partial), (1, None));
    assert_eq!(status(&reopened)?.collections.into_iter().filter_map(|each| each.described.fault).count(), 0);
    Ok(())
}

#[test]
fn a_store_in_a_read_only_folder_is_told_plainly_in_status_and_a_sync() -> Tested {
    let rig = Rig::new()?;
    let folder = rig.folder("notes", &[("vpn.md", VPN)])?;
    rig.add("notes", &folder)?;
    let engine = rig.engine()?;
    sync(&engine, &[], Wait::Words)?;
    settled(&engine);
    drop(engine);
    let lock = rig.home.store("notes").join("LOCK");
    let origin = fs::metadata(&lock)?.permissions();
    let mut readonly = origin.clone();
    readonly.set_readonly(true);
    fs::set_permissions(&lock, readonly)?;
    let reopened = rig.engine()?;
    let fault = status(&reopened)?.broken.first().and_then(|broken| broken.fault.clone());
    let synced = sync(&reopened, &[], Wait::Words)?;
    let synced_fault = synced.first().and_then(|one| one.fault.clone());
    fs::set_permissions(&lock, origin)?;
    let fault = fault.ok_or("a fault")?;
    assert!(
        fault.contains("cannot be written: make its folder writable or give permission, then try again"),
        "{fault}"
    );
    assert!(!fault.contains("os error") && !fault.contains("Access is denied"), "{fault}");
    assert_eq!(synced_fault.as_deref(), Some(fault.as_str()));
    Ok(())
}

#[test]
fn a_status_lists_a_hundred_unusable_store_files_and_counts_the_rest() -> Tested {
    let rig = Rig::new()?;
    let folder = rig.folder("notes", &[("vpn.md", VPN)])?;
    rig.add("notes", &folder)?;
    let store = rig.home.store("notes");
    let segments: Vec<Segment> = (0..130).map(|id| Segment { id, rows: 1, ..Segment::default() }).collect();
    let manifest = Manifest { number: 1, segments, format: FORMAT, lacking: true, ..Manifest::default() };
    publish(rig.home.files.as_ref(), &store, &manifest)?.settle()?;
    let engine = rig.engine()?;
    let seen = status(&engine)?;
    let fault = seen.collections.first().and_then(|each| each.described.fault.clone()).ok_or("a fault")?;
    assert!(fault.starts_with(LACKING), "{fault}");
    assert_eq!(fault.matches("seg/").count(), 100, "{fault}");
    assert!(fault.ends_with("and 30 more"), "{fault}");
    let named = Granted::Scoped { collections: ["notes".to_owned()].into(), sync: false };
    let Reply::Collections(told) = call_with(&engine, &Call::Collections, &named, &Asker::default())? else {
        return Err("a listing".into());
    };
    assert_eq!(told.first().and_then(|one| one.fault.as_deref()), Some(LACKING), "a token learns no file");
    Ok(())
}

#[test]
fn a_store_marked_lacking_without_a_named_file_is_listed_as_lacking() -> Tested {
    let rig = Rig::new()?;
    let folder = rig.folder("notes", &[("vpn.md", VPN)])?;
    rig.add("notes", &folder)?;
    let manifest = Manifest { number: 1, format: FORMAT, lacking: true, ..Manifest::default() };
    publish(rig.home.files.as_ref(), &rig.home.store("notes"), &manifest)?.settle()?;
    let engine = rig.engine()?;
    let fault = status(&engine)?.collections.first().and_then(|each| each.described.fault.clone());
    assert_eq!(fault, Some(LACKING.to_owned()));
    Ok(())
}

fn damaged_text(rig: &Rig) -> Result<std::path::PathBuf, Box<dyn std::error::Error>> {
    let folder = rig.home.store("notes").join("seg");
    let mut paths: Vec<std::path::PathBuf> =
        fs::read_dir(&folder)?.filter_map(Result::ok).map(|entry| entry.path()).collect();
    paths.sort();
    let path = paths.into_iter().find(|path| path.extension() == Some(OsStr::new("text"))).ok_or("a text file")?;
    let name = path.file_name().ok_or("a file name")?.to_string_lossy().into_owned();
    let mut bytes = fs::read(&path)?;
    let last = bytes.len().saturating_sub(1);
    let Some(byte) = bytes.get_mut(last) else { return Err("a byte".into()) };
    *byte ^= 0xff;
    fs::write(&path, bytes)?;
    Ok(rig.home.store("notes").join(format!("seg/{name}")))
}

#[test]
fn a_sync_names_the_store_file_it_left_out_and_derived_again_in_the_report_and_status() -> Tested {
    let rig = Rig::new()?;
    let folder = rig.folder("notes", &[("vpn.md", VPN)])?;
    rig.add("notes", &folder)?;
    let engine = rig.engine()?;
    sync(&engine, &[], Wait::Words)?;
    settled(&engine);
    drop(engine);
    let path = damaged_text(&rig)?;
    let reopened = rig.engine()?;
    let before = status(&reopened)?;
    let described = before.collections.first().ok_or("a collection")?;
    let fault = described.described.fault.as_deref().ok_or("a fault")?;
    assert!(fault.contains(&path.display().to_string()), "{fault}");
    let synced = sync(&reopened, &[], Wait::Words)?;
    settled(&reopened);
    let one = synced.first().ok_or("a sync")?;
    let wanted = Loss { path: path.display().to_string(), reason: "is damaged".to_owned() };
    assert_eq!((one.losses, one.lost.clone()), (1, vec![wanted.clone()]));
    let after = status(&reopened)?;
    let last = after.collections.first().and_then(|each| each.last.as_ref()).ok_or("a last sync")?;
    assert_eq!((last.losses, last.lost.clone()), (1, vec![wanted]));
    assert_eq!(after.collections.first().and_then(|each| each.described.fault.clone()), None);
    Ok(())
}
