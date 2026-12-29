use std::time::Duration;

use sift_core::held::Asker;
use sift_engine::access::{Granted, Rights};
use sift_engine::call::{Call, Wait};
use sift_engine::engine::call_with;
use sift_engine::fault::Fault;
use sift_engine::reply::Reply;

use crate::rig::{Rig, Tested, listed, places, reading, searching, settled, sync};
use crate::tokens::{granted, scoped};

#[test]
fn a_scoped_reach_searches_reads_lists_and_syncs_only_its_collections() -> Tested {
    let rig = Rig::new()?;
    let alpha = rig.folder("alpha", &[("a.md", "wireguard tunnel amber")])?;
    let beta = rig.folder("beta", &[("b.md", "wireguard keys rotate")])?;
    rig.add("alpha", &alpha)?;
    rig.add("beta", &beta)?;
    let engine = rig.engine()?;
    sync(&engine, &[], Wait::Words)?;
    let reach = granted(&rig, "reader", &["alpha"], Rights::default())?;
    let only = call_with(&engine, &searching(&["wireguard"], &[], 4_000), &reach, &Asker::default())?;
    let Reply::Answer(answer) = only else { return Err("no answer".into()) };
    assert_eq!(places(&answer), ["alpha/a.md:1-1"]);
    let refused = call_with(&engine, &searching(&["wireguard"], &["beta"], 4_000), &reach, &Asker::default());
    assert_eq!(refused, Err(Fault::Misasked("there is no collection `beta`: the collections are alpha".to_owned())));
    let Reply::Collections(found) = call_with(&engine, &Call::Collections, &reach, &Asker::default())? else {
        return Err("no collections".into());
    };
    assert_eq!(found.iter().map(|one| one.name.as_str()).collect::<Vec<_>>(), ["alpha"]);
    let Reply::Documents(documents) =
        call_with(&engine, &reading(&["alpha/a.md", "beta/b.md"], 100), &reach, &Asker::default())?
    else {
        return Err("no read".into());
    };
    assert_eq!(documents.read.iter().map(|document| document.at.as_str()).collect::<Vec<_>>(), ["alpha/a.md:1-1"]);
    assert_eq!(documents.failed.len(), 1);
    let scoped = sift_engine::call::Call::Sync(sift_engine::call::Syncing {
        collections: vec!["beta".to_owned()],
        wait: Wait::Words,
        patience: crate::rig::PATIENCE,
    });
    let syncing = granted(&rig, "syncer", &["alpha"], Rights { sync: true })?;
    assert_eq!(
        call_with(&engine, &scoped, &syncing, &Asker::default()),
        Err(Fault::Misasked("there is no collection `beta`: the collections are alpha".to_owned()))
    );
    for call in [Call::Load(Duration::ZERO), Call::Status, Call::Stop] {
        let said = format!("this token reaches search, read, collections and sync only, not {}", call.name());
        for scope in [&reach, &syncing] {
            assert_eq!(call_with(&engine, &call, scope, &Asker::default()), Err(Fault::Misasked(said.clone())));
        }
    }
    assert!(!engine.halt().asked(Duration::ZERO));
    assert_eq!(
        call_with(&engine, &Call::Stop, &Granted::Everything, &Asker::default()),
        Ok(Reply::Stopping { note: None })
    );
    assert!(engine.halt().asked(Duration::ZERO));
    Ok(())
}

#[test]
fn the_times_of_a_search_are_told_to_the_whole_reach_that_asks_and_to_no_token() -> Tested {
    let rig = Rig::new()?;
    let alpha = rig.folder("alpha", &[("a.md", "wireguard tunnel amber")])?;
    rig.add("alpha", &alpha)?;
    let engine = rig.engine()?;
    sync(&engine, &[], Wait::Words)?;
    let asked = |timed: bool| {
        Call::Search(sift_engine::call::Searched {
            queries: vec!["wireguard".to_owned()],
            filter: None,
            collections: Vec::new(),
            size: 4_000,
            compact: false,
            fields: Vec::new(),
            timed,
        })
    };
    let steps = |call: &Call, reach: &Granted| match call_with(&engine, call, reach, &Asker::default()) {
        Ok(Reply::Answer(answer)) => Ok(answer.steps.iter().map(|timed| timed.step).collect::<Vec<_>>()),
        other => Err(format!("no answer: {other:?}")),
    };
    assert_eq!(steps(&asked(true), &Granted::Everything)?, ["parse", "words", "encode", "vectors", "rank", "assemble"]);
    assert_eq!(steps(&asked(false), &Granted::Everything)?, Vec::<&str>::new());
    let reader = granted(&rig, "reader", &["alpha"], Rights::default())?;
    assert_eq!(steps(&asked(true), &reader)?, Vec::<&str>::new());
    Ok(())
}

#[test]
fn a_token_with_the_sync_right_syncs_only_the_collections_it_names() -> Tested {
    let rig = Rig::new()?;
    let alpha = rig.folder("alpha", &[("a.md", "amber cedar")])?;
    let beta = rig.folder("beta", &[("b.md", "amber cedar")])?;
    rig.add("alpha", &alpha)?;
    rig.add("beta", &beta)?;
    let engine = rig.engine()?;
    sync(&engine, &[], Wait::Words)?;
    settled(&engine);
    let reach = granted(&rig, "syncer", &["beta"], Rights { sync: true })?;
    assert_eq!(reach, scoped(&["beta"], Rights { sync: true }));
    let Reply::Synced(synced) = call_with(
        &engine,
        &Call::Sync(sift_engine::call::Syncing {
            collections: Vec::new(),
            wait: Wait::Words,
            patience: crate::rig::PATIENCE,
        }),
        &reach,
        &Asker::default(),
    )?
    else {
        return Err("no sync".into());
    };
    assert_eq!(synced.iter().map(|one| one.name.as_str()).collect::<Vec<_>>(), ["beta"]);
    let no_right = granted(&rig, "searcher", &["beta"], Rights::default())?;
    let refused = call_with(
        &engine,
        &Call::Sync(sift_engine::call::Syncing {
            collections: Vec::new(),
            wait: Wait::Words,
            patience: crate::rig::PATIENCE,
        }),
        &no_right,
        &Asker::default(),
    );
    assert_eq!(
        refused,
        Err(Fault::Misasked("this token may search and read its collections but may not sync".to_owned()))
    );
    Ok(())
}

#[test]
fn a_scoped_read_of_a_collection_it_does_not_name_is_as_if_it_did_not_exist() -> Tested {
    let rig = Rig::new()?;
    let alpha = rig.folder("alpha", &[("a.md", "amber cedar")])?;
    let beta = rig.folder("beta", &[("b.md", "blue stone")])?;
    rig.add("alpha", &alpha)?;
    rig.add("beta", &beta)?;
    let engine = rig.engine()?;
    sync(&engine, &[], Wait::Words)?;
    settled(&engine);
    let reach = granted(&rig, "reader", &["alpha"], Rights::default())?;
    let Reply::Documents(documents) = call_with(
        &engine,
        &sift_engine::call::Call::Read(sift_engine::call::Reading {
            pointers: vec!["beta/b.md".to_owned()],
            size: 100,
            shape: sift_engine::call::View::Lines,
            fields: Vec::new(),
        }),
        &reach,
        &Asker::default(),
    )?
    else {
        return Err("no read".into());
    };
    let reason = documents.failed.first().map(|missed| missed.reason.clone()).ok_or("a failure")?;
    assert_eq!(reason, "no document `beta/b.md` is held: take the pointer from a search hit");
    let all = listed(&engine)?;
    assert_eq!(all.iter().map(|one| one.name.as_str()).collect::<Vec<_>>(), ["alpha", "beta"]);
    Ok(())
}
