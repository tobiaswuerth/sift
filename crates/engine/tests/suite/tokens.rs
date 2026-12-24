use std::error::Error;

use serde_json::Value;
use sift_engine::access::{Grant, Granted, Rights};
use sift_engine::call::Wait;
use sift_engine::changes::{self, change};
use sift_engine::config::{Origin, Remote, Secret};
use sift_engine::fault::Fault;
use sift_engine::home::{CONFIG, TOKENS};
use sift_engine::tokens;

use crate::rig::{Rig, Tested, status, syncing};

const UNSCOPED: &str = "a token must name at least one collection";

const MENDING: &str = "fix the file, or remove it and give the tokens out again with `sift token add`";

pub(crate) fn grant(collections: &[&str], rights: Rights) -> Result<Grant, Fault> {
    Grant::new(collections.iter().map(|name| (*name).to_owned()).collect(), rights)
}

pub(crate) fn granted(rig: &Rig, name: &str, collections: &[&str], rights: Rights) -> Result<Granted, Box<dyn Error>> {
    let minted = tokens::add(&rig.home, name, grant(collections, rights)?)?;
    Ok(tokens::verified(&rig.home, minted.secret.as_str())?.ok_or("the token just given out is unknown")?)
}

pub(crate) fn scoped(collections: &[&str], rights: Rights) -> Granted {
    Granted::Scoped { collections: collections.iter().map(|name| (*name).to_owned()).collect(), sync: rights.sync }
}

fn stored(rig: &Rig) -> Result<String, Box<dyn Error>> {
    Ok(String::from_utf8(rig.home.get(TOKENS)?.ok_or("the tokens file")?)?)
}

fn homed(names: &[&str]) -> Result<Rig, Box<dyn Error>> {
    let rig = Rig::new()?;
    for name in names {
        let folder = rig.folder(name, &[("a.md", "amber cedar")])?;
        rig.add(name, &folder)?;
    }
    Ok(rig)
}

#[test]
fn a_token_is_kept_as_a_salted_hash_and_matches_only_its_secret() -> Tested {
    let rig = homed(&["alpha"])?;
    let mut texts = ["the-secret-token-text", "pepper-one", "the-secret-token-text", "pepper-two"].into_iter();
    let mut fresh = || texts.next().map(str::to_owned).ok_or_else(|| Fault::Failed("no text is left".to_owned()));
    let first = tokens::add_from(&rig.home, "reader", grant(&["alpha"], Rights { sync: true })?, &mut fresh)?;
    assert_eq!(first.secret.as_str(), "the-secret-token-text");
    assert_eq!(format!("{first:?}").matches("the-secret-token-text").count(), 0);
    let shown = stored(&rig)?;
    assert!(!shown.contains("the-secret-token-text"), "{shown}");
    assert!(shown.contains("pepper-one"), "{shown}");
    assert_eq!(tokens::listed(&rig.home)?.get("reader"), Some(&first.credential));
    assert_eq!(tokens::verified(&rig.home, "the-secret-token-text")?, Some(scoped(&["alpha"], Rights { sync: true })));
    assert_eq!(tokens::verified(&rig.home, "wrong")?, None);
    assert_eq!(tokens::verified(&rig.home, "")?, None);
    tokens::add_from(&rig.home, "other", grant(&["alpha"], Rights { sync: true })?, &mut fresh)?;
    let kept: Value = serde_json::from_str(&stored(&rig)?)?;
    let hash = |name: &str| kept.pointer(&format!("/tokens/{name}/hash")).and_then(Value::as_str).map(str::to_owned);
    assert_eq!(hash("reader").map(|hash| hash.len()), Some(64));
    assert_ne!(hash("reader"), hash("other"));
    Ok(())
}

#[test]
fn a_token_added_with_a_bad_name_or_collection_is_refused_and_a_second_is_refused() -> Tested {
    let rig = homed(&["alpha"])?;
    let bad = tokens::add(&rig.home, "Reader", grant(&["alpha"], Rights::default())?);
    assert!(bad.as_ref().is_err_and(|fault| fault.to_string().contains("cannot name a token")));
    let unknown = tokens::add(&rig.home, "reader", grant(&["beta"], Rights::default())?);
    assert_eq!(unknown, Err(Fault::Misasked("there is no collection `beta`: the collections are alpha".to_owned())));
    assert_eq!(grant(&[], Rights::default()), Err(Fault::Refused(UNSCOPED.to_owned())));
    let misnamed = grant(&["alpha", "Not A Name"], Rights::default());
    assert!(misnamed.as_ref().is_err_and(|fault| fault.to_string().contains("cannot name a collection")));
    assert_eq!(rig.home.get(TOKENS)?, None);
    tokens::add(&rig.home, "reader", grant(&["alpha"], Rights::default())?)?;
    let twice = tokens::add(&rig.home, "reader", grant(&["alpha"], Rights { sync: true })?);
    assert!(twice.as_ref().is_err_and(|fault| fault.to_string().contains("exists already")));
    assert_eq!(tokens::listed(&rig.home)?.keys().collect::<Vec<_>>(), ["reader"]);
    Ok(())
}

#[test]
fn collections_given_twice_are_kept_once_and_in_order() -> Tested {
    let rig = homed(&["alpha", "beta"])?;
    let minted = tokens::add(&rig.home, "reader", grant(&["beta", "alpha", "beta"], Rights::default())?)?;
    assert_eq!(minted.credential.grant().collections().iter().collect::<Vec<_>>(), ["alpha", "beta"]);
    assert_eq!(minted.credential.grant().rights().words(), ["search", "read"]);
    assert_eq!(Rights { sync: true }.words(), ["search", "read", "sync"]);
    let kept: Value = serde_json::from_str(&stored(&rig)?)?;
    assert_eq!(kept.pointer("/tokens/reader/collections"), Some(&serde_json::json!(["alpha", "beta"])));
    assert_eq!(kept.pointer("/tokens/reader/rights"), Some(&serde_json::json!(["search", "read"])));
    assert_eq!(
        tokens::verified(&rig.home, minted.secret.as_str())?,
        Some(scoped(&["alpha", "beta"], Rights::default()))
    );
    Ok(())
}

#[test]
fn a_token_cannot_be_made_without_randomness_and_nothing_is_written() -> Tested {
    let rig = homed(&["alpha"])?;
    let dry = || Fault::Failed("no random token could be made: dry".to_owned());
    let refused = tokens::add_from(&rig.home, "reader", grant(&["alpha"], Rights::default())?, &mut || Err(dry()));
    assert_eq!(refused, Err(dry()));
    assert_eq!(rig.home.get(TOKENS)?, None);
    let mut once = [Ok("only-the-secret".to_owned()), Err(dry())].into_iter();
    let halfway = tokens::add_from(&rig.home, "reader", grant(&["alpha"], Rights::default())?, &mut || {
        once.next().unwrap_or_else(|| Err(dry()))
    });
    assert_eq!(halfway, Err(dry()));
    assert_eq!(rig.home.get(TOKENS)?, None);
    for empty in [["", "salt"], ["text", ""]] {
        let mut texts = empty.into_iter();
        let mut fresh = || texts.next().map(str::to_owned).ok_or_else(dry);
        let unmade = tokens::add_from(&rig.home, "reader", grant(&["alpha"], Rights::default())?, &mut fresh);
        let wanted = "no token was made: its text or its salt came out empty";
        assert_eq!(unmade, Err(Fault::Failed(wanted.to_owned())), "{empty:?}");
        assert_eq!(rig.home.get(TOKENS)?, None);
    }
    Ok(())
}

#[test]
fn withdrawing_a_token_removes_it_and_an_unknown_one_is_refused() -> Tested {
    let rig = homed(&["alpha"])?;
    let minted = tokens::add(&rig.home, "reader", grant(&["alpha"], Rights::default())?)?;
    tokens::withdraw(&rig.home, "reader")?;
    assert_eq!(tokens::verified(&rig.home, minted.secret.as_str())?, None);
    assert!(tokens::listed(&rig.home)?.is_empty());
    assert_eq!(stored(&rig)?, "{\n  \"tokens\": {}\n}\n");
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
        r#"{"tokens": {"a": {"collections": ["Not A Name"], "rights": ["search"], "salt": "s", "hash": "h"}}}"#,
        r#"{"tokens": {"a": {"collections": ["x"], "rights": ["search"], "salt": "", "hash": "h"}}}"#,
        r#"{"tokens": {"a": {"collections": ["x"], "rights": ["search"], "salt": "s", "hash": ""}}}"#,
        r#"{"tokens": {"Not A Name": {"collections": ["x"], "rights": ["search"], "salt": "s", "hash": "h"}}}"#,
    ] {
        rig.home.put(TOKENS, written.as_bytes())?;
        let fault = tokens::listed(&rig.home).err().ok_or("a fault")?;
        let reason = fault.to_string();
        assert!(reason.contains("tokens.json"), "{written}: {reason}");
    }
    let unscoped = r#"{"tokens": {"a": {"collections": [], "rights": ["search"], "salt": "s", "hash": "h"}}}"#;
    rig.home.put(TOKENS, unscoped.as_bytes())?;
    let place = rig.home.folder.join(TOKENS);
    let wanted = format!("{}: the token `a`: {UNSCOPED}: {MENDING}", place.display());
    assert_eq!(tokens::listed(&rig.home), Err(Fault::Refused(wanted)));
    rig.home.put(TOKENS, b"not json")?;
    let fault = tokens::verified(&rig.home, "secret").err().ok_or("a fault")?;
    assert!(fault.to_string().contains("is not a tokens file"), "{fault}");
    Ok(())
}

fn refusal(rig: &Rig, written: &str) -> Result<String, Box<dyn Error>> {
    rig.home.put(TOKENS, written.as_bytes())?;
    let fault = tokens::listed(&rig.home).err().ok_or("a fault")?;
    let place = format!("{}: ", rig.home.folder.join(TOKENS).display());
    let told = fault.to_string();
    let bare = told.strip_prefix(&place).and_then(|told| told.strip_suffix(&format!(": {MENDING}")));
    Ok(bare.ok_or("the file at fault and the way out")?.to_owned())
}

#[test]
fn a_tokens_file_that_names_a_token_twice_or_holds_one_seal_twice_or_no_hash_is_refused() -> Tested {
    let rig = Rig::new()?;
    let hash = "ab".repeat(32);
    let entry = |collections: &str, sealed: &str| {
        format!(r#"{{"collections": [{collections}], "rights": ["search", "read"], "salt": "s", "hash": "{sealed}"}}"#)
    };
    let whole =
        format!(r#"{{"tokens": {{"a": {}, "b": {}}}}}"#, entry(r#""x""#, &hash), entry(r#""y""#, &"cd".repeat(32)));
    rig.home.put(TOKENS, whole.as_bytes())?;
    assert_eq!(tokens::listed(&rig.home)?.keys().collect::<Vec<_>>(), ["a", "b"]);
    let twice = format!(r#"{{"tokens": {{"a": {}, "a": {}}}}}"#, entry(r#""x""#, &hash), entry(r#""x", "y""#, &hash));
    let shapeless = refusal(&rig, r#"{"tokens": 5}"#)?;
    let wanted =
        "is not a tokens file: invalid type: integer `5`, expected an object that names each of its parts once";
    assert!(shapeless.starts_with(wanted), "{shapeless}");
    let named = refusal(&rig, &twice)?;
    assert!(named.starts_with("is not a tokens file: `a` is named twice at line 1 column "), "{named}");
    let shared = format!(r#"{{"tokens": {{"a": {}, "b": {}}}}}"#, entry(r#""x", "y""#, &hash), entry(r#""x""#, &hash));
    assert_eq!(refusal(&rig, &shared)?, "the tokens `a` and `b` are one token written twice: keep one of them");
    let upper =
        format!(r#"{{"tokens": {{"a": {}, "b": {}}}}}"#, entry(r#""x""#, &hash), entry(r#""y""#, &"AB".repeat(32)));
    assert_eq!(refusal(&rig, &upper)?, "the tokens `a` and `b` are one token written twice: keep one of them");
    for unhashed in ["bb", &"ab".repeat(33), &"g".repeat(64)] {
        let short = format!(r#"{{"tokens": {{"a": {}}}}}"#, entry(r#""x""#, unhashed));
        let sealed = "a token is kept with its salt and its salted hash of 64 hex digits, and one of them is missing";
        assert_eq!(refusal(&rig, &short)?, format!("the token `a`: {sealed}"), "{unhashed}");
    }
    Ok(())
}

#[test]
fn status_tells_whoever_runs_the_engine_why_the_tokens_cannot_be_read() -> Tested {
    let rig = homed(&["alpha"])?;
    let engine = rig.engine()?;
    assert_eq!(status(&engine)?.tokens, None);
    tokens::add(&rig.home, "reader", grant(&["alpha"], Rights::default())?)?;
    assert_eq!(status(&engine)?.tokens, None);
    rig.home.put(TOKENS, b"not json")?;
    let told = status(&engine)?.tokens.ok_or("the fault of the tokens file")?;
    let place = rig.home.folder.join(TOKENS);
    assert!(told.starts_with(&format!("{}: is not a tokens file: ", place.display())), "{told}");
    assert!(told.ends_with(&format!(": {MENDING}")), "{told}");
    Ok(())
}

#[test]
fn a_collection_that_is_removed_takes_its_tokens_reach_with_it() -> Tested {
    let rig = homed(&["alpha", "beta"])?;
    let both = tokens::add(&rig.home, "both", grant(&["alpha", "beta"], Rights::default())?)?;
    let only = tokens::add(&rig.home, "only", grant(&["beta"], Rights { sync: true })?)?;
    let apart = tokens::add(&rig.home, "apart", grant(&["alpha"], Rights::default())?)?;
    change(&rig.home, |config| {
        config.collections.remove("beta");
        Ok(())
    })?;
    assert_eq!(tokens::listed(&rig.home)?.keys().collect::<Vec<_>>(), ["apart", "both"]);
    assert_eq!(tokens::verified(&rig.home, both.secret.as_str())?, Some(scoped(&["alpha"], Rights::default())));
    assert_eq!(tokens::verified(&rig.home, apart.secret.as_str())?, Some(scoped(&["alpha"], Rights::default())));
    assert_eq!(tokens::verified(&rig.home, only.secret.as_str())?, None);
    let again = rig.folder("beta-again", &[("b.md", "blue stone")])?;
    rig.add("beta", &again)?;
    assert_eq!(tokens::verified(&rig.home, both.secret.as_str())?, Some(scoped(&["alpha"], Rights::default())));
    assert_eq!(tokens::verified(&rig.home, only.secret.as_str())?, None);
    Ok(())
}

#[test]
fn a_name_that_left_the_settings_by_hand_and_is_added_again_is_reached_by_no_older_token() -> Tested {
    let rig = homed(&["alpha", "beta"])?;
    let both = tokens::add(&rig.home, "both", grant(&["alpha", "beta"], Rights::default())?)?;
    let only = tokens::add(&rig.home, "only", grant(&["beta"], Rights { sync: true })?)?;
    let mut config = rig.home.read()?;
    config.collections.remove("beta");
    rig.home.write(&config)?;
    rig.add("beta", &rig.folder("private", &[("b.md", "blue stone")])?)?;
    assert_eq!(tokens::verified(&rig.home, both.secret.as_str())?, Some(scoped(&["alpha"], Rights::default())));
    assert_eq!(tokens::verified(&rig.home, only.secret.as_str())?, None);
    let anew = tokens::add(&rig.home, "anew", grant(&["beta"], Rights::default())?)?;
    rig.configure(|settings| drop(settings.collections.remove("alpha")))?;
    assert_eq!(tokens::verified(&rig.home, anew.secret.as_str())?, Some(scoped(&["beta"], Rights::default())));
    Ok(())
}

#[test]
fn removing_a_collection_of_a_home_without_tokens_writes_no_tokens_file() -> Tested {
    let rig = homed(&["alpha"])?;
    change(&rig.home, |config| {
        config.collections.remove("alpha");
        Ok(())
    })?;
    assert_eq!(rig.home.get(TOKENS)?, None);
    Ok(())
}

#[test]
fn a_change_of_the_collections_that_no_token_names_keeps_the_tokens_and_needs_their_file_readable() -> Tested {
    let rig = homed(&["alpha", "beta"])?;
    tokens::add(&rig.home, "reader", grant(&["alpha"], Rights::default())?)?;
    let before = stored(&rig)?;
    change(&rig.home, |config| {
        config.collections.remove("beta");
        Ok(())
    })?;
    assert_eq!(stored(&rig)?, before);
    rig.home.put(TOKENS, b"not json")?;
    let removed = change(&rig.home, |config| {
        config.collections.remove("alpha");
        Ok(())
    });
    let gamma = rig.folder("gamma", &[("c.md", "green field")])?;
    let added = change(&rig.home, |config| {
        config.collections.insert("gamma".to_owned(), sift_engine::config::Origin::Folder(gamma));
        Ok(())
    });
    for refused in [removed, added] {
        assert!(refused.as_ref().is_err_and(|fault| fault.to_string().contains("tokens.json")), "{refused:?}");
    }
    assert_eq!(rig.home.get(TOKENS)?, Some(b"not json".to_vec()));
    assert_eq!(rig.home.read()?.collections.keys().collect::<Vec<_>>(), ["alpha"]);
    Ok(())
}

#[test]
fn a_token_for_an_empty_home_names_no_known_collection() -> Tested {
    let rig = Rig::new()?;
    let refused = tokens::add(&rig.home, "reader", grant(&["alpha"], Rights::default())?);
    assert_eq!(
        refused,
        Err(Fault::Misasked("there is no collection yet: add one with `sift add NAME FOLDER`".to_owned()))
    );
    Ok(())
}

#[test]
fn a_collection_added_again_over_its_own_store_after_the_settings_were_lost_keeps_its_tokens() -> Tested {
    let rig = homed(&["alpha", "beta"])?;
    let engine = rig.engine()?;
    engine.call(&syncing(&["alpha", "beta"], Wait::Words))?;
    drop(engine);
    let both = tokens::add(&rig.home, "both", grant(&["alpha", "beta"], Rights::default())?)?;
    let folder = |name: &str| match rig.home.read()?.collections.get(name) {
        Some(Origin::Folder(folder)) => Ok(folder.clone()),
        _ => Err(Fault::Failed("no folder".to_owned())),
    };
    let (alpha, beta) = (folder("alpha")?, folder("beta")?);
    rig.home.remove(CONFIG)?;
    rig.add("alpha", &alpha)?;
    rig.add("beta", &beta)?;
    let reached = || tokens::verified(&rig.home, both.secret.as_str());
    assert_eq!(reached()?, Some(scoped(&["alpha", "beta"], Rights::default())));
    rig.home.remove(CONFIG)?;
    rig.add("alpha", &alpha)?;
    rig.add("beta", &alpha)?;
    assert_eq!(reached()?, Some(scoped(&["alpha"], Rights::default())), "another folder under an old name");
    Ok(())
}

#[test]
fn a_remote_collection_and_one_never_read_are_new_ones_when_they_are_added_again() -> Tested {
    let rig = homed(&["alpha"])?;
    let remote = Remote {
        address: "far.example.org:7000".to_owned(),
        token: Secret::new("a-token"),
        collection: "team".to_owned(),
        certificate: None,
    };
    let team =
        || rig.configure(|config| drop(config.collections.insert("team".to_owned(), Origin::Remote(remote.clone()))));
    team()?;
    let given = tokens::add(&rig.home, "both", grant(&["alpha", "team"], Rights::default())?)?;
    let folder = rig.dir.path().join("data").join("alpha");
    rig.home.remove(CONFIG)?;
    team()?;
    assert_eq!(tokens::verified(&rig.home, given.secret.as_str())?, Some(scoped(&["alpha"], Rights::default())));
    rig.add("alpha", &folder)?;
    assert_eq!(tokens::verified(&rig.home, given.secret.as_str())?, None);
    Ok(())
}

#[test]
fn a_tokens_file_that_cannot_be_read_stops_a_change_with_the_way_out() -> Tested {
    let rig = homed(&["alpha", "beta"])?;
    rig.home.put(TOKENS, b"not json")?;
    let given = tokens::add(&rig.home, "reader", grant(&["alpha"], Rights::default())?).map(drop);
    let removed = changes::remove(&rig.home, "beta");
    for refused in [given, tokens::withdraw(&rig.home, "reader"), removed] {
        let told = refused.err().ok_or("a refusal")?.to_string();
        assert!(told.ends_with(MENDING), "{told}");
    }
    assert_eq!(rig.home.read()?.collections.len(), 2);
    Ok(())
}
