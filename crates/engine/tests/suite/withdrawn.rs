use sift_core::held::Asker;
use sift_encode::ASKER_LEFT;
use sift_engine::access::Granted;
use sift_engine::call::Wait;
use sift_engine::engine::{Engine, call_with};
use sift_engine::fault::Fault;
use sift_engine::reply::Reply;

use crate::rig::{Rig, Tested, searching, settled, sync, syncing};

fn filled() -> Result<(Rig, Engine), Box<dyn std::error::Error>> {
    let rig = Rig::new()?;
    let folder = rig.folder("notes", &[("a.md", "amber cedar")])?;
    rig.add("notes", &folder)?;
    let engine = rig.engine()?;
    sync(&engine, &[], Wait::Words)?;
    settled(&engine);
    Ok((rig, engine))
}

fn gone() -> Asker {
    let asker = Asker::default();
    asker.leave();
    asker
}

#[test]
fn a_search_whose_asker_left_ends_with_a_fault_that_says_so() -> Tested {
    let (_rig, engine) = filled()?;
    let searched = searching(&["amber"], &[], 4_000);
    let fault = call_with(&engine, &searched, &Granted::Everything, &gone()).err().ok_or("an answer")?;
    assert_eq!(fault, Fault::Misasked(ASKER_LEFT.to_owned()));
    Ok(())
}

#[test]
fn a_sync_whose_asker_left_is_started_all_the_same() -> Tested {
    let (rig, engine) = filled()?;
    std::fs::write(rig.folder("notes", &[])?.join("b.md"), "nectar orchid")?;
    let asked = syncing(&[], Wait::Words);
    let Reply::Synced(synced) = call_with(&engine, &asked, &Granted::Everything, &gone())? else {
        return Err("no sync".into());
    };
    assert_eq!(synced.first().map(|one| (one.added, one.fault.clone())), Some((1, None)));
    settled(&engine);
    Ok(())
}
