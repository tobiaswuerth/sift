use std::fs;

use sift_engine::call::Wait;
use sift_engine::engine::Engine;
use sift_testkit::kit::{MFA, VPN};

use crate::rig::{Rig, Tested, answered, places, searching, sync};

const FILES: [(&str, &str); 2] = [("vpn.md", VPN), ("old/mfa.txt", MFA)];

fn assert_kept(engine: &Engine, why: &str) -> Tested {
    let synced = sync(engine, &["notes"], Wait::Words)?;
    let fault = synced.into_iter().find_map(|one| one.fault).ok_or("a sync without a fault")?;
    assert!(fault.contains(&format!("{why}, so nothing was changed among its documents: ")), "{fault}");
    assert!(fault.ends_with("or run `sift remove` if they are meant to be gone"), "{fault}");
    for (query, place) in [("vpn", "notes/vpn.md"), ("authenticator", "notes/old/mfa.txt")] {
        let found = answered(engine, &searching(&[query], &[], 4_000))?;
        assert!(places(&found).iter().any(|at| at.starts_with(place)), "{query}: {found:?}");
    }
    Ok(())
}

#[test]
fn a_folder_that_was_emptied_or_is_gone_keeps_its_documents_and_the_sync_says_the_way_out() -> Tested {
    let rig = Rig::new()?;
    let folder = rig.folder("notes", &FILES)?;
    rig.add("notes", &folder)?;
    let engine = rig.engine()?;
    sync(&engine, &["notes"], Wait::Words)?;
    for (path, _) in FILES {
        fs::remove_file(folder.join(path))?;
    }
    assert!(folder.join("old").is_dir());
    assert_kept(&engine, "its folder holds no file any more")?;
    fs::remove_dir_all(&folder)?;
    assert_kept(&engine, "its folder could not be listed")?;
    rig.folder("notes", &FILES)?;
    let back = sync(&engine, &["notes"], Wait::Words)?;
    let told: Vec<_> = back.into_iter().map(|one| (one.added, one.removed, one.passages, one.fault)).collect();
    assert_eq!(told, [(0, 0, 0, None)]);
    Ok(())
}
