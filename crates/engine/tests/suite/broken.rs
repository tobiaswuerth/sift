use std::time::Duration;

use sift_engine::call::Wait;
use sift_engine::fault::Fault;
use sift_engine::reply::Reply;
use sift_store::lock::Lock;
use sift_testkit::kit::{MFA, VPN};

use crate::rig::{Rig, Tested, answered, listed, read, reading, searching, status, sync};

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
    assert_eq!(found.partial, Some(format!("notes was left out: {}", owned_by_another(&rig))));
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
    assert_eq!(synced.iter().map(|each| each.fault.clone()).collect::<Vec<_>>(), [Some(reason.clone())]);
    assert!(Reply::Synced(synced).faulted());
    let documents = read(&engine, &["notes/vpn.md:1-2"], 1_000)?;
    assert_eq!(documents.failed.iter().map(|missed| &missed.reason).collect::<Vec<_>>(), [&reason]);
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
    assert!(matches!(refused, Some(Fault::Refused(_))), "{refused:?}");
    Ok(())
}
