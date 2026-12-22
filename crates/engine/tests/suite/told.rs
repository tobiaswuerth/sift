use sift_engine::access::{Granted, Rights};
use sift_engine::call::{Call, Syncing, Wait};
use sift_engine::engine::{Engine, call_with};
use sift_engine::fault::Fault;
use sift_engine::home::CONFIG;
use sift_engine::reply::{Described, Reply, Synced};
use sift_store::lock::Lock;
use sift_testkit::kit::VPN;

use crate::rig::{PATIENCE, Rig, Tested, reading, searching, settled};
use crate::tokens::granted;

const UNTOLD: &str = "this did not work where the collection is served: whoever runs that sift can see why";

struct Served {
    rig: Rig,
    engine: Engine,
    reach: Granted,
    _held: Lock,
}

fn served() -> Result<Served, Box<dyn std::error::Error>> {
    let rig = Rig::new()?;
    let notes = rig.folder("notes", &[("vpn.md", VPN), ("blob.bin", "no text")])?;
    let locked = rig.folder("locked", &[("vpn.md", VPN)])?;
    rig.add("notes", &notes)?;
    rig.add("locked", &locked)?;
    let reach = granted(&rig, "wide", &["notes", "locked"], Rights { sync: true })?;
    let held = Lock::hold(&rig.home.store("locked"))?;
    let engine = rig.engine()?;
    Ok(Served { rig, engine, reach, _held: held })
}

const fn syncing() -> Call {
    Call::Sync(Syncing { collections: Vec::new(), wait: Wait::Words, patience: PATIENCE })
}

fn unplaced(served: &Served, reply: &Reply) -> bool {
    let folder = format!("{:?}", served.rig.dir.path().to_string_lossy());
    !format!("{reply:?}").contains(folder.trim_matches('"'))
}

#[test]
fn a_named_token_is_told_of_a_collection_its_name_and_counts_and_of_a_broken_one_only_that_it_does_not_work() -> Tested
{
    let served = served()?;
    let synced = call_with(&served.engine, &syncing(), &served.reach)?;
    let Reply::Synced(reports) = &synced else { return Err("no sync".into()) };
    let wanted = [
        Synced { name: "notes".to_owned(), added: 1, skipped: 1, passages: 2, ..done(reports, "notes") },
        Synced { name: "locked".to_owned(), fault: Some(UNTOLD.to_owned()), ..done(reports, "locked") },
    ];
    assert_eq!(*reports, wanted);
    assert!(unplaced(&served, &synced));
    settled(&served.engine);
    let listed = call_with(&served.engine, &Call::Collections, &served.reach)?;
    let Reply::Collections(found) = &listed else { return Err("no collections".into()) };
    let told: Vec<Described> = found.iter().map(|one| Described { fields: Vec::new(), ..one.clone() }).collect();
    let described = [
        Described { name: "locked".to_owned(), fault: Some(UNTOLD.to_owned()), ..Described::default() },
        Described { name: "notes".to_owned(), documents: 1, passages: 2, ..Described::default() },
    ];
    assert_eq!(told, described);
    assert!(unplaced(&served, &listed));
    Ok(())
}

fn done(reports: &[Synced], name: &str) -> Synced {
    let elapsed_ms = reports.iter().find(|report| report.name == name).map_or(0, |report| report.elapsed_ms);
    Synced { phase: sift_engine::reply::SyncPhase::Done, elapsed_ms, ..Synced::default() }
}

#[test]
fn a_named_token_reads_and_searches_past_a_broken_collection_without_its_reason() -> Tested {
    let served = served()?;
    call_with(&served.engine, &syncing(), &served.reach)?;
    settled(&served.engine);
    let answered = call_with(&served.engine, &searching(&["wireguard"], &[], 4_000), &served.reach)?;
    let Reply::Answer(answer) = &answered else { return Err("no answer".into()) };
    assert_eq!(answer.hits.iter().map(|hit| hit.at.as_str()).collect::<Vec<_>>(), ["notes/vpn.md:1-7"]);
    assert_eq!(answer.partial, Some(format!("locked was left out: {UNTOLD}")));
    assert!(unplaced(&served, &answered));
    let read = call_with(&served.engine, &reading(&["locked/vpn.md", "notes/ghost.md"], 1_000), &served.reach)?;
    let Reply::Documents(documents) = &read else { return Err("no read".into()) };
    let reasons: Vec<&str> = documents.failed.iter().map(|missed| missed.reason.as_str()).collect();
    assert_eq!(reasons, [UNTOLD, "no document `notes/ghost.md` is held: take the pointer from a search hit"]);
    assert!(unplaced(&served, &read));
    Ok(())
}

#[test]
fn a_call_that_fails_where_it_is_served_tells_a_named_token_only_that_and_the_local_caller_why() -> Tested {
    let served = served()?;
    served.rig.home.put(CONFIG, b"not json")?;
    for call in [searching(&["wireguard"], &[], 4_000), Call::Collections, syncing(), reading(&["notes/vpn.md"], 100)] {
        assert_eq!(call_with(&served.engine, &call, &served.reach), Err(Fault::Failed(UNTOLD.to_owned())));
        let local = call_with(&served.engine, &call, &Granted::Everything).err().ok_or("a fault")?;
        assert!(local.to_string().contains("sift.json"), "{local}");
    }
    let refused = call_with(&served.engine, &Call::Status, &served.reach);
    assert_eq!(
        refused,
        Err(Fault::Refused("this token reaches search, read, collections and sync only, not status".to_owned()))
    );
    Ok(())
}
