use std::fs;
use std::sync::Arc;

use sift_core::held::Asker;
use sift_engine::access::{Granted, Rights};
use sift_engine::call::{Call, Wait};
use sift_engine::config::{ModelChoice, Origin, Remote, Secret};
use sift_engine::engine::{Engine, call_with};
use sift_engine::far::{CallWait, Far};
use sift_engine::fault::Fault;
use sift_engine::home::CONFIG;
use sift_engine::reply::{LeftUndone, ModelStatus, Reply};
use sift_store::manifest::{FORMAT, Manifest};
use sift_store::publish::publish;
use sift_testkit::clock::until;
use sift_testkit::encoder::{Fake, Manner};
use sift_testkit::kit::VPN;
use sift_testkit::scripted::WorkerScript;
use sift_testkit::worker::Serving;

use crate::rig::{Rig, Tested, modelled, reading, searched, searching, served_by, settled, sync, syncing};
use crate::tokens::granted;

const UNTOLD: &str = "this did not work where the collection is served: whoever runs that sift can see why";

struct Barred {
    said: String,
}

impl Far for Barred {
    fn call(&self, _remote: &Remote, _call: &Call, _wait: CallWait, _: &Asker) -> Result<Reply, Fault> {
        Err(Fault::Refused(self.said.clone()))
    }
}

type Breaking = fn(&Rig) -> Tested;

fn of_another_format(rig: &Rig) -> Tested {
    let folder = rig.home.store("notes");
    let older = Manifest { number: 99, source: "notes".to_owned(), format: FORMAT - 4, ..Manifest::default() };
    Ok(publish(rig.home.files.as_ref(), &folder, &older)?.settle()?)
}

fn garbled(rig: &Rig) -> Tested {
    Ok(rig.home.put(CONFIG, b"not toml")?)
}

fn lost(rig: &Rig) -> Tested {
    Ok(rig.home.remove(CONFIG)?)
}

fn lost_beside_an_unknown_file(rig: &Rig) -> Tested {
    rig.home.put("diary.txt", b"dear diary")?;
    lost(rig)
}

fn lost_beside_an_earlier_one(rig: &Rig) -> Tested {
    rig.home.put("sift.json", b"{}")?;
    lost(rig)
}

fn withered(rig: &Rig) -> Tested {
    let newest = fs::read_dir(rig.home.store("notes"))?.filter_map(Result::ok).map(|entry| entry.path());
    let mut manifests = newest.filter(|path| path.to_string_lossy().contains("MANIFEST-"));
    Ok(manifests.try_for_each(|path| fs::write(path, "withered"))?)
}

struct Told {
    reach: Granted,
    engine: Engine,
}

fn served(rig: &Rig, before: Breaking, after: Breaking) -> Result<Told, Box<dyn std::error::Error>> {
    let notes = rig.folder("notes", &[("vpn.md", VPN)])?;
    rig.add("notes", &notes)?;
    rig.configure(|config| {
        let remote = Remote {
            address: "192.0.2.7:7461".to_owned(),
            token: Secret::new("far-secret"),
            collection: "docs".to_owned(),
            certificate: None,
        };
        config.collections.insert("far".to_owned(), Origin::Remote(remote));
        config.ranker = ModelChoice::Package(rig.dir.path().join("no-ranker"));
    })?;
    let first = rig.engine()?;
    sync(&first, &["notes"], Wait::Words)?;
    settled(&first);
    drop(first);
    before(rig)?;
    let reach = granted(rig, "wide", &["notes", "far"], Rights { sync: true })?;
    let said = format!("the certificate named for 192.0.2.7:7461: {} is missing", rig.dir.path().display());
    let engine = rig.engine_with(Arc::new(Barred { said }))?;
    after(rig)?;
    Ok(Told { reach, engine })
}

fn named(rig: &Rig, told: &str) -> bool {
    let place = rig.dir.path().to_string_lossy();
    told.contains(place.as_ref()) || told.contains(&place.escape_debug().to_string())
}

fn calls() -> [Call; 5] {
    [
        searching(&["wireguard"], &[], 4_000),
        reading(&["notes/vpn.md", "far/a.md"], 1_000),
        reading(&["notes/ghost.md"], 1_000),
        Call::Collections,
        syncing(&[], Wait::Words),
    ]
}

#[test]
fn no_answer_to_a_token_names_a_place_of_the_serving_machine_however_its_home_is_broken() -> Tested {
    let ways: [(&str, Breaking, Breaking); 7] = [
        ("whole", |_| Ok(()), |_| Ok(())),
        ("a store of another format", of_another_format, |_| Ok(())),
        ("a withered manifest", withered, |_| Ok(())),
        ("garbled settings", |_| Ok(()), garbled),
        ("lost settings", |_| Ok(()), lost),
        ("lost settings beside an unknown file", |_| Ok(()), lost_beside_an_unknown_file),
        ("lost settings beside earlier ones", |_| Ok(()), lost_beside_an_earlier_one),
    ];
    let mut leaks = Vec::new();
    for (way, before, after) in ways {
        let rig = Rig::new()?;
        let Told { reach, engine } = served(&rig, before, after)?;
        for call in calls() {
            let told = format!("{:?}", call_with(&engine, &call, &reach, &Asker::default()));
            if named(&rig, &told) {
                leaks.push(format!("{way}, {}: {told}", call.name()));
            }
        }
        until(|| engine.close() == Ok(LeftUndone::Nothing));
    }
    assert_eq!(leaks, Vec::<String>::new());
    Ok(())
}

#[test]
fn a_token_is_told_what_was_wrong_with_its_call_and_of_the_rest_only_that_it_did_not_work() -> Tested {
    let rig = Rig::new()?;
    let Told { reach, engine } = served(&rig, of_another_format, |_| Ok(()))?;
    let Reply::Documents(read) =
        call_with(&engine, &reading(&["notes/vpn.md", "far/a.md"], 1_000), &reach, &Asker::default())?
    else {
        return Err("no read".into());
    };
    assert_eq!(read.failed.iter().map(|missed| missed.reason.as_str()).collect::<Vec<_>>(), [UNTOLD, UNTOLD]);
    let asked = |call: &Call| call_with(&engine, call, &reach, &Asker::default()).err().map(|fault| fault.to_string());
    assert_eq!(asked(&reading(&[], 100)).as_deref(), Some("give between 1 and 20 pointers, not 0"));
    let unknown = asked(&searching(&["amber"], &["mail"], 4_000));
    assert_eq!(unknown.as_deref(), Some("there is no collection `mail`: the collections are far, notes"));
    let own = call_with(&engine, &reading(&["notes/vpn.md"], 1_000), &Granted::Everything, &Asker::default())?;
    assert!(!named(&rig, &format!("{own:?}")), "an answer names no store: {own:?}");
    let listed = call_with(&engine, &Call::Collections, &Granted::Everything, &Asker::default())?;
    assert!(named(&rig, &format!("{listed:?}")), "the listing does: {listed:?}");
    Ok(())
}

#[test]
fn why_a_file_could_not_be_read_at_its_sync_is_told_here_and_not_to_a_token() -> Tested {
    let rig = Rig::new()?;
    let notes = rig.folder("notes", &[("vpn.md", VPN), ("quay.pdf", "no document")])?;
    rig.add("notes", &notes)?;
    let engine = rig.engine()?;
    sync(&engine, &[], Wait::Words)?;
    let reach = granted(&rig, "reader", &["notes"], Rights { sync: false })?;
    let asked = reading(&["notes/quay.pdf"], 1_000);
    let mut told = Vec::new();
    for caller in [&reach, &Granted::Everything] {
        let Reply::Documents(read) = call_with(&engine, &asked, caller, &Asker::default())? else {
            return Err("no read".into());
        };
        told.extend(read.failed.into_iter().map(|missed| missed.reason));
    }
    let [veiled, own] = told.as_slice() else { return Err(format!("two reasons: {told:?}").into()) };
    assert_eq!(veiled, UNTOLD);
    assert!(own.starts_with("`notes/quay.pdf` could not be read at the last sync: "), "{own}");
    Ok(())
}

#[test]
fn why_a_model_refused_a_question_is_told_here_and_not_to_a_token() -> Tested {
    let rig = Rig::new()?;
    let folder = rig.folder("notes", &[("vpn.md", VPN)])?;
    rig.add("notes", &folder)?;
    rig.model()?;
    let sound = Serving::start("tok", Fake::new("m"))?;
    served_by(&rig, &sound)?;
    let engine = rig.engine()?;
    let synced = sync(&engine, &["notes"], Wait::Meaning)?;
    assert_eq!(synced.first().map(|one| (one.encoded > 0, one.fault.clone())), Some((true, None)));
    settled(&engine);
    let mute = Serving::with("tok", WorkerScript::new(Fake::with("m", Manner { mute: true, ..Manner::default() })))?;
    served_by(&rig, &mute)?;
    let asked = Call::Search(searched(&["vpn"], &["notes"], 4_000));
    engine.call(&asked)?;
    modelled(&engine, |model| matches!(model, ModelStatus::Ready { .. }));
    let reach = granted(&rig, "wide", &["notes"], Rights { sync: false })?;
    let refused = "meaning was left out, as the model refused the question";
    let told = |caller: &Granted| match call_with(&engine, &asked, caller, &Asker::default()) {
        Ok(Reply::Answer(answer)) => answer.partial,
        other => Some(format!("{other:?}")),
    };
    let whole = told(&Granted::Everything).ok_or("a note")?;
    assert!(
        whole.starts_with(&format!("{refused} (")) && whole.contains("something else than one vector for each row"),
        "{whole}"
    );
    assert_eq!(told(&reach).as_deref(), Some(refused));
    Ok(())
}
