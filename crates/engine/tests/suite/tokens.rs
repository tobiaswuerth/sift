use sift_engine::access::{Credential, Granted, Rights};
use sift_engine::call::{Call, Wait};
use sift_engine::engine::call_with;
use sift_engine::fault::Fault;
use sift_engine::reply::Reply;
use sift_engine::tokens;

use crate::rig::{Rig, Tested, listed, places, read, searching, settled, sync};

fn sealed(collections: &[&str], rights: Rights, salt: &str, secret: &str) -> Credential {
    let collections = collections.iter().map(|name| (*name).to_owned()).collect();
    Credential::sealed(collections, rights, salt.to_owned(), secret)
}

#[test]
fn a_token_is_kept_as_a_salted_hash_and_matches_only_its_secret() -> Tested {
    let rig = Rig::new()?;
    let alpha = rig.folder("alpha", &[("a.md", "amber cedar")])?;
    rig.add("alpha", &alpha)?;
    let token = sealed(&["alpha"], Rights { sync: true }, "pepper-one", "the-secret-token-text");
    tokens::add(&rig.home, "reader", token.clone())?;
    let bytes = rig.home.get(tokens::TOKENS_FILE)?.ok_or("the tokens file")?;
    let shown = String::from_utf8(bytes)?;
    assert!(!shown.contains("the-secret-token-text"), "{shown}");
    assert!(shown.contains("pepper-one") && shown.contains(&token.hash), "{shown}");
    assert_eq!(tokens::listed(&rig.home)?.get("reader"), Some(&token));
    assert_eq!(tokens::verified(&rig.home, "the-secret-token-text")?, Some(token.reach()));
    assert_eq!(tokens::verified(&rig.home, "wrong")?, None);
    let another = sealed(&["alpha"], Rights { sync: true }, "pepper-two", "the-secret-token-text");
    assert_ne!(another.hash, token.hash);
    Ok(())
}

#[test]
fn a_token_added_with_a_bad_name_or_collection_is_refused_and_a_second_is_refused() -> Tested {
    let rig = Rig::new()?;
    let alpha = rig.folder("alpha", &[("a.md", "amber cedar")])?;
    rig.add("alpha", &alpha)?;
    let bad = tokens::add(&rig.home, "Reader", sealed(&["alpha"], Rights::default(), "s", "t"));
    assert!(bad.as_ref().is_err_and(|fault| fault.to_string().contains("cannot name a token")));
    let unknown = tokens::add(&rig.home, "reader", sealed(&["beta"], Rights::default(), "s", "t"));
    assert_eq!(unknown, Err(Fault::Refused("there is no collection `beta`: the collections are alpha".to_owned())));
    let empty = tokens::add(&rig.home, "reader", sealed(&[], Rights::default(), "s", "t"));
    assert!(empty.as_ref().is_err_and(|fault| fault.to_string().contains("at least one collection")));
    tokens::add(&rig.home, "reader", sealed(&["alpha"], Rights::default(), "s", "t"))?;
    let twice = tokens::add(&rig.home, "reader", sealed(&["alpha"], Rights { sync: true }, "u", "v"));
    assert!(twice.as_ref().is_err_and(|fault| fault.to_string().contains("exists already")));
    Ok(())
}

#[test]
fn withdrawing_a_token_removes_it_and_an_unknown_one_is_refused() -> Tested {
    let rig = Rig::new()?;
    let alpha = rig.folder("alpha", &[("a.md", "amber cedar")])?;
    rig.add("alpha", &alpha)?;
    tokens::add(&rig.home, "reader", sealed(&["alpha"], Rights::default(), "s", "the-secret"))?;
    tokens::withdraw(&rig.home, "reader")?;
    assert_eq!(tokens::verified(&rig.home, "the-secret")?, None);
    assert!(tokens::listed(&rig.home)?.is_empty());
    let shown = String::from_utf8(rig.home.get(tokens::TOKENS_FILE)?.ok_or("the tokens file")?)?;
    assert!(!shown.contains("the-secret"), "{shown}");
    let missing = tokens::withdraw(&rig.home, "reader");
    assert_eq!(missing, Err(Fault::Refused("there is no token `reader`".to_owned())));
    Ok(())
}

#[test]
fn a_tokens_file_that_is_not_understood_is_refused_naming_the_file() -> Tested {
    let rig = Rig::new()?;
    for written in [
        "",
        "not json",
        "{}",
        r#"{"tokens": {"a": {"collections": ["x"], "rights": ["nope"], "salt": "s", "hash": "h"}}}"#,
        r#"{"tokens": {"a": {"collections": [], "rights": ["search"], "salt": "s", "hash": "h"}}}"#,
        r#"{"tokens": {"a": {"collections": ["x"], "rights": ["search"], "salt": "", "hash": "h"}}}"#,
        r#"{"tokens": {"a": {"collections": ["x"], "rights": ["search"], "salt": "s", "hash": ""}}}"#,
    ] {
        rig.home.put(tokens::TOKENS_FILE, written.as_bytes())?;
        let fault = tokens::listed(&rig.home).err().ok_or("a fault")?;
        let reason = fault.to_string();
        assert!(reason.contains("tokens.json"), "{written}: {reason}");
    }
    rig.home.put(tokens::TOKENS_FILE, b"not json")?;
    let fault = tokens::verified(&rig.home, "secret").err().ok_or("a fault")?;
    assert!(fault.to_string().contains("is not a tokens file"), "{fault}");
    Ok(())
}

#[test]
fn a_token_for_an_empty_home_names_no_known_collection() -> Tested {
    let rig = Rig::new()?;
    let made = sealed(&["alpha"], Rights::default(), "s", "secret");
    let refused = tokens::add(&rig.home, "reader", made);
    assert_eq!(
        refused,
        Err(Fault::Refused("there is no collection yet: add one with `sift add NAME FOLDER`".to_owned()))
    );
    Ok(())
}

#[test]
fn a_scoped_reach_searches_reads_lists_and_syncs_only_its_collections() -> Tested {
    let rig = Rig::new()?;
    let alpha = rig.folder("alpha", &[("a.md", "wireguard tunnel amber")])?;
    let beta = rig.folder("beta", &[("b.md", "wireguard keys rotate")])?;
    rig.add("alpha", &alpha)?;
    rig.add("beta", &beta)?;
    let engine = rig.engine()?;
    sync(&engine, &[], Wait::Words)?;
    let reach = sealed(&["alpha"], Rights::default(), "s", "reader").reach();
    let only = call_with(&engine, &searching(&["wireguard"], &[], 4_000), &reach)?;
    let Reply::Answer(answer) = only else { return Err("no answer".into()) };
    assert_eq!(places(&answer), ["alpha/a.md:1-1"]);
    let refused = call_with(&engine, &searching(&["wireguard"], &["beta"], 4_000), &reach);
    assert_eq!(refused, Err(Fault::Refused("there is no collection `beta`: the collections are alpha".to_owned())));
    let Reply::Collections(found) = call_with(&engine, &Call::Collections, &reach)? else {
        return Err("no collections".into());
    };
    assert_eq!(found.iter().map(|one| one.name.as_str()).collect::<Vec<_>>(), ["alpha"]);
    let documents = read(&engine, &["alpha/a.md"], 100)?;
    assert_eq!(documents.read.len(), 1);
    let scoped = sift_engine::call::Call::Sync(sift_engine::call::Syncing {
        collections: vec!["beta".to_owned()],
        wait: Wait::Words,
        patience: crate::rig::PATIENCE,
    });
    let syncing = sealed(&["alpha"], Rights { sync: true }, "s", "syncer").reach();
    assert_eq!(
        call_with(&engine, &scoped, &syncing),
        Err(Fault::Refused("there is no collection `beta`: the collections are alpha".to_owned()))
    );
    let status = call_with(&engine, &Call::Status, &reach);
    assert_eq!(
        status,
        Err(Fault::Refused("this token reaches search, read, collections and sync only, not status".to_owned()))
    );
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
    let reach = sealed(&["beta"], Rights { sync: true }, "s", "syncer").reach();
    assert_eq!(reach, Granted::Scoped { collections: vec!["beta".to_owned()], sync: true });
    let Reply::Synced(synced) = call_with(
        &engine,
        &Call::Sync(sift_engine::call::Syncing {
            collections: Vec::new(),
            wait: Wait::Words,
            patience: crate::rig::PATIENCE,
        }),
        &reach,
    )?
    else {
        return Err("no sync".into());
    };
    assert_eq!(synced.iter().map(|one| one.name.as_str()).collect::<Vec<_>>(), ["beta"]);
    let no_right = sealed(&["beta"], Rights::default(), "s", "searcher").reach();
    let refused = call_with(
        &engine,
        &Call::Sync(sift_engine::call::Syncing {
            collections: Vec::new(),
            wait: Wait::Words,
            patience: crate::rig::PATIENCE,
        }),
        &no_right,
    );
    assert_eq!(
        refused,
        Err(Fault::Refused("this token may search and read its collections but may not sync".to_owned()))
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
    let reach = sealed(&["alpha"], Rights::default(), "s", "reader").reach();
    let Reply::Documents(documents) = call_with(
        &engine,
        &sift_engine::call::Call::Read(sift_engine::call::Reading {
            pointers: vec!["beta/b.md".to_owned()],
            size: 100,
            shape: sift_engine::call::View::Lines,
            fields: Vec::new(),
        }),
        &reach,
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
