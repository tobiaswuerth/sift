use std::ffi::OsStr;
use std::fs;
use std::net::TcpListener;

use sift_engine::access::{Granted, Rights};
use sift_engine::call::{Call, Syncing, Wait};
use sift_engine::config::{ModelChoice, WorkerAt};
use sift_engine::engine::{Engine, call_with};
use sift_engine::fault::Fault;
use sift_engine::home::CONFIG;
use sift_engine::reply::{Described, ModelStatus, Reply, Synced};
use sift_search::answer::LACKING;
use sift_store::lock::Lock;
use sift_testkit::clock::until;
use sift_testkit::kit::VPN;

use crate::ranking::ranker_folder;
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
fn a_named_token_is_not_told_why_a_model_did_not_start_but_that_it_is_still_loading() -> Tested {
    let served = served()?;
    let ranker = served.rig.dir.path().join("no-ranker");
    served.rig.configure(|config| config.ranker = ModelChoice::Package(ranker.clone()))?;
    let Reply::Loaded(models) = served.engine.call(&Call::Load(PATIENCE))? else { return Err("no models".into()) };
    assert!(matches!(models.ranker, ModelStatus::Failed(_)), "{models:?}");
    call_with(&served.engine, &syncing(), &Granted::Everything)?;
    settled(&served.engine);
    let query = searching(&["wireguard"], &["notes"], 4_000);
    let partial = |reach: &Granted| -> Result<String, Box<dyn std::error::Error>> {
        let reply = call_with(&served.engine, &query, reach)?;
        let Reply::Answer(answer) = reply else { return Err("no answer".into()) };
        Ok(answer.partial.unwrap_or_default())
    };
    until(|| partial(&Granted::Everything).is_ok_and(|said| said.contains("did not start")));
    assert!(partial(&Granted::Everything)?.contains("no-ranker"));
    assert_eq!(partial(&served.reach)?, format!("ranking was left out: {UNTOLD}"));
    let silent = TcpListener::bind("127.0.0.1:0")?;
    let worker = WorkerAt::parse(&format!("tok@{}", silent.local_addr()?))?;
    let (folder, _front) = ranker_folder(&served.rig)?;
    served
        .rig
        .configure(|config| (config.ranker, config.ranker_worker) = (ModelChoice::Package(folder), Some(worker)))?;
    assert_eq!(partial(&served.reach)?, "ranking was left out: the model is still loading");
    drop(silent);
    Ok(())
}

#[test]
fn a_call_that_fails_where_it_is_served_tells_a_named_token_only_that_and_the_local_caller_why() -> Tested {
    let served = served()?;
    served.rig.home.put(CONFIG, b"not toml")?;
    for call in [searching(&["wireguard"], &[], 4_000), Call::Collections, syncing(), reading(&["notes/vpn.md"], 100)] {
        assert_eq!(call_with(&served.engine, &call, &served.reach), Err(Fault::Failed(UNTOLD.to_owned())));
        let local = call_with(&served.engine, &call, &Granted::Everything).err().ok_or("a fault")?;
        assert!(local.to_string().contains("sift.toml"), "{local}");
    }
    let refused = call_with(&served.engine, &Call::Status, &served.reach);
    assert_eq!(
        refused,
        Err(Fault::Misasked("this token reaches search, read, collections and sync only, not status".to_owned()))
    );
    Ok(())
}

#[test]
fn an_answer_says_that_a_collection_is_searched_in_part_and_only_the_listing_names_the_store_file() -> Tested {
    let served = served()?;
    call_with(&served.engine, &syncing(), &served.reach)?;
    settled(&served.engine);
    let seg = served.rig.home.store("notes").join("seg");
    let held = fs::read_dir(&seg)?.filter_map(Result::ok).map(|entry| entry.path());
    let text = held.into_iter().find(|path| path.extension() == Some(OsStr::new("text"))).ok_or("a text file")?;
    let mut bytes = fs::read(&text)?;
    let Some(byte) = bytes.get_mut(30) else { return Err("a byte".into()) };
    *byte ^= 0xff;
    fs::write(&text, bytes)?;
    let in_part = format!("locked was left out: {UNTOLD}; notes {LACKING}");
    for reach in [&served.reach, &Granted::Everything] {
        let answered = call_with(&served.engine, &searching(&["wireguard"], &["notes"], 4_000), reach)?;
        let Reply::Answer(answer) = &answered else { return Err("no answer".into()) };
        assert_eq!(answer.partial, Some(format!("notes {LACKING}")));
        assert!(unplaced(&served, &answered));
        let read = call_with(&served.engine, &reading(&["notes/vpn.md"], 1_000), reach)?;
        let Reply::Documents(documents) = &read else { return Err("no read".into()) };
        let reasons: Vec<&str> = documents.failed.iter().map(|missed| missed.reason.as_str()).collect();
        assert_eq!(reasons, [format!("`notes/vpn.md` cannot be read now: its collection {LACKING}")]);
        assert!(unplaced(&served, &read));
    }
    let everywhere = call_with(&served.engine, &searching(&["wireguard"], &[], 4_000), &served.reach)?;
    let Reply::Answer(answer) = &everywhere else { return Err("no answer".into()) };
    assert_eq!(answer.partial, Some(in_part));
    let Reply::Collections(listed) = call_with(&served.engine, &Call::Collections, &Granted::Everything)? else {
        return Err("no collections".into());
    };
    let named = listed.iter().find(|one| one.name == "notes").and_then(|one| one.fault.clone());
    let file = text.file_name().map(|name| name.to_string_lossy().into_owned()).ok_or("a file name")?;
    let stored = served.rig.home.store("notes").join(format!("seg/{file}"));
    assert_eq!(named, Some(format!("{LACKING}: {}", stored.display())));
    Ok(())
}
