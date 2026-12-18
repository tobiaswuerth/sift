use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use sift_encode::Encoder;
use sift_index::collection::Collection;
use sift_sched::pool::Pool;
use sift_serve::call::Wait;
use sift_serve::home::{CONFIG, Home, Remote, Source};
use sift_sync::meaning::encoded;
use sift_testkit::encoder::Fake;

use crate::common::{Site, Tested, engine_over, folders, listed, opened, places, search, status, sync};

fn names(home: &Home) -> Result<Vec<String>, String> {
    let engine = opened(home).map_err(|failure| failure.to_string())?;
    let found = listed(&engine)?;
    Ok(found.into_iter().map(|one| one.name).collect())
}

#[test]
fn a_collection_added_while_the_engine_runs_is_searchable_without_a_restart() -> Tested {
    let site = Site::new()?;
    let (alpha, beta) = site.notes()?;
    let home = site.home("home");
    let engine = engine_over(&home, &[("alpha", &alpha)])?;
    sync(&engine, &[], Wait::Words)?;
    assert!(places(&search(&engine, &["wireguard"], &[], 4_000)?).iter().all(|at| at.starts_with("alpha/")));
    home.write(&folders(&[("alpha", &alpha), ("beta", &beta)]))?;
    assert_eq!(listed(&engine)?.len(), 2);
    sync(&engine, &["beta"], Wait::Words)?;
    let found = places(&search(&engine, &["wireguard"], &[], 4_000)?);
    assert!(
        found.iter().any(|at| at.starts_with("beta/")) && found.iter().any(|at| at.starts_with("alpha/")),
        "{found:?}"
    );
    Ok(())
}

#[test]
fn a_collection_removed_while_the_engine_runs_is_gone_and_its_store_goes_at_the_next_open() -> Tested {
    let site = Site::new()?;
    let (alpha, beta) = site.notes()?;
    let home = site.home("home");
    let engine = engine_over(&home, &[("alpha", &alpha), ("beta", &beta)])?;
    sync(&engine, &[], Wait::Words)?;
    home.write(&folders(&[("beta", &beta)]))?;
    assert_eq!(listed(&engine)?.iter().map(|one| one.name.as_str()).collect::<Vec<_>>(), ["beta"]);
    let found = places(&search(&engine, &["wireguard"], &[], 4_000)?);
    assert!(!found.is_empty() && found.iter().all(|at| at.starts_with("beta/")), "{found:?}");
    assert!(search(&engine, &["wireguard"], &["alpha"], 4_000).is_err());
    assert_eq!(home.stores()?, ["alpha", "beta"], "the store of a removed collection stays while the engine runs");
    drop(engine);
    assert_eq!(names(&home)?, ["beta"]);
    assert_eq!(home.stores()?, ["beta"]);
    Ok(())
}

#[test]
fn opening_erases_the_stores_of_collections_the_config_no_longer_holds_or_holds_as_remote() -> Tested {
    let site = Site::new()?;
    let (alpha, _) = site.notes()?;
    let home = site.home("home");
    let mut config = folders(&[("alpha", &alpha)]);
    let remote = Remote { address: "127.0.0.1:9".to_owned(), token: "t".to_owned(), collection: "far".to_owned() };
    config.collections.insert("far".to_owned(), Source::Remote(remote));
    home.write(&config)?;
    for stray in ["gone", "far", "alpha"] {
        fs::create_dir_all(home.store(stray))?;
        fs::write(home.store(stray).join("file"), b"x")?;
    }
    drop(opened(&home)?);
    assert_eq!(home.stores()?, ["alpha"]);
    Ok(())
}

#[test]
fn a_config_that_turns_bad_while_the_engine_runs_fails_calls_until_it_is_mended() -> Tested {
    let site = Site::new()?;
    let (alpha, _) = site.notes()?;
    let home = site.home("home");
    let engine = engine_over(&home, &[("alpha", &alpha)])?;
    home.put(CONFIG, b"{\"collections\": {\"alpha\": {\"folder\": \"\"}}}")?;
    let refused = listed(&engine).err().unwrap_or_default();
    assert!(refused.contains("`folder` must not be empty"), "{refused}");
    home.write(&folders(&[("alpha", &alpha)]))?;
    assert_eq!(listed(&engine)?.len(), 1);
    Ok(())
}

#[test]
fn a_config_naming_a_folder_that_does_not_exist_syncs_to_a_failed_entry_not_a_panic() -> Tested {
    let site = Site::new()?;
    let home = site.home("home");
    let missing = site.dir.path().join("nowhere");
    let engine = engine_over(&home, &[("ghost", &missing)])?;
    let synced = sync(&engine, &[], Wait::Meaning)?;
    let one = synced.first().ok_or("one sync")?;
    assert_eq!(one.added, 0);
    assert_eq!(one.state, "failed", "{one:?}");
    let fault = one.fault.as_deref().unwrap_or_default();
    assert!(fault.contains("its folder could not be listed, so nothing was changed"), "{one:?}");
    assert!(fault.contains("is missing"), "{one:?}");
    Ok(())
}

fn with_model(site: &Site, home: &Home, pairs: &[(&str, &PathBuf)]) -> Result<(), Box<dyn std::error::Error>> {
    let pairs: Vec<(&str, &std::path::Path)> = pairs.iter().map(|(name, folder)| (*name, folder.as_path())).collect();
    let mut config = folders(&pairs);
    config.model = Some(site.dir.path().join("no-such-model"));
    Ok(home.write(&config)?)
}

#[test]
fn a_model_that_cannot_start_fails_the_meaning_leg_of_a_sync_and_shows_in_status() -> Tested {
    let site = Site::new()?;
    let (alpha, _) = site.notes()?;
    let home = site.home("home");
    with_model(&site, &home, &[("alpha", &alpha)])?;
    let engine = opened(&home)?;
    assert_eq!(status(&engine)?.model, "not started");
    let synced = sync(&engine, &[], Wait::Meaning)?;
    let one = synced.first().ok_or("one sync")?;
    assert_eq!(one.state, "failed");
    assert!(one.fault.as_deref().is_some_and(|fault| fault.starts_with("meaning: the model did not start")), "{one:?}");
    assert_eq!(one.added, 2, "the words are in even though the meaning failed");
    assert!(status(&engine)?.model.starts_with("the model did not start"), "{}", status(&engine)?.model);
    let found = search(&engine, &["wireguard"], &[], 4_000)?;
    assert_ne!(found.hits.len(), 0);
    let note = found.partial.as_deref();
    assert_eq!(note, Some("meaning was left out: no passage is encoded yet: sync to encode them"));
    Ok(())
}

#[test]
fn with_vectors_in_a_store_and_a_model_that_cannot_start_a_search_notes_what_it_left_out() -> Tested {
    let site = Site::new()?;
    let (alpha, _) = site.notes()?;
    let home = site.home("home");
    let first = engine_over(&home, &[("alpha", &alpha)])?;
    sync(&first, &[], Wait::Words)?;
    drop(first);
    let pool = Pool::start(2, Arc::clone(&home.clock))?;
    let collection =
        Arc::new(Collection::open(Arc::clone(&home.files), Arc::clone(&home.clock), &home.store("alpha"))?);
    let encoder: Arc<dyn Encoder> = Arc::new(Fake::new("kit"));
    let meaning = encoded(&pool, &collection, &encoder, Duration::from_secs(60), &|_| {})?;
    assert!(meaning.encoded > 0, "{meaning:?}");
    drop(collection);
    with_model(&site, &home, &[("alpha", &alpha)])?;
    let engine = opened(&home)?;
    let found = search(&engine, &["wireguard"], &[], 4_000)?;
    assert!(!found.hits.is_empty(), "the words leg still answers");
    let note = found.partial.unwrap_or_default();
    assert!(note.starts_with("meaning was left out: the model did not start"), "{note}");
    assert_eq!(listed(&engine)?.first().map(|one| one.encoded > 0), Some(true));
    Ok(())
}

#[test]
fn a_model_in_the_config_that_is_changed_while_running_is_picked_up() -> Tested {
    let site = Site::new()?;
    let (alpha, _) = site.notes()?;
    let home = site.home("home");
    let engine = engine_over(&home, &[("alpha", &alpha)])?;
    assert_eq!(status(&engine)?.model, "none");
    with_model(&site, &home, &[("alpha", &alpha)])?;
    assert_eq!(status(&engine)?.model, "not started");
    assert_eq!(engine.config()?.model, Some(site.dir.path().join("no-such-model")));
    Ok(())
}
