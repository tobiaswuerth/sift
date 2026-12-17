use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::Clock;
use sift_serve::call::Wait;
use sift_serve::engine::Engine;
use sift_serve::home::Home;
use sift_store::disk::Disk;
use sift_testkit::clock::Still;

use crate::common::{Site, Tested, engine_over, folders, listed, options, places, read, search, status, sync};

type Opened = Result<(Arc<Engine>, Arc<Still>), Box<dyn std::error::Error>>;

fn timed(site: &Site) -> (Home, Arc<Still>) {
    let still = Arc::new(Still::default());
    let clock: Arc<dyn Clock> = Arc::<Still>::clone(&still);
    let home = Home::new(&site.dir.path().join("home"), Arc::new(Disk::new(Arc::clone(&clock))), clock);
    (home, still)
}

fn reopened(site: &Site) -> Opened {
    let (home, still) = timed(site);
    Ok((Arc::new(Engine::open(home, options())?), still))
}

/// Two synced collections, the engine that synced them closed again, and the lexicon file of `alpha`.
fn synced_and_closed() -> Result<(Site, PathBuf), Box<dyn std::error::Error>> {
    let site = Site::new()?;
    let (alpha, beta) = site.notes()?;
    let home = site.home("home");
    let engine = engine_over(&home, &[("alpha", &alpha), ("beta", &beta)])?;
    sync(&engine, &[], Wait::Words)?;
    drop(engine);
    let lexicon = fs::read_dir(home.store("alpha").join("seg"))?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .find(|path| path.extension().is_some_and(|extension| extension == "lex"))
        .ok_or("a lexicon file")?;
    Ok((site, lexicon))
}

fn flipped(file: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let mut bytes = fs::read(file)?;
    let middle = bytes.len() / 2;
    if let Some(byte) = bytes.get_mut(middle) {
        *byte ^= 0x40;
    }
    Ok(fs::write(file, bytes)?)
}

fn left_out(engine: &Engine) -> Result<bool, String> {
    let answer = search(engine, &["wireguard"], &["alpha"], 4_000)?;
    Ok(answer.partial.unwrap_or_default().starts_with("alpha was left out: "))
}

#[test]
fn a_collection_whose_store_is_damaged_is_left_out_while_the_other_answers() -> Tested {
    let (site, lexicon) = synced_and_closed()?;
    flipped(&lexicon)?;
    let (engine, _) = reopened(&site)?;
    let found = search(&engine, &["wireguard"], &[], 4_000)?;
    let note = found.partial.clone().unwrap_or_default();
    assert!(note.starts_with("alpha was left out: "), "{note}");
    assert!(places(&found).iter().all(|at| at.starts_with("beta/")) && !found.hits.is_empty(), "{found:?}");
    let only = search(&engine, &["wireguard"], &["alpha"], 4_000)?;
    assert_eq!(only.hits.len(), 0);
    assert!(left_out(&engine)?);
    let documents = read(&engine, &["alpha/vpn.md", "beta/keys/rotate.txt"], 100_000)?;
    assert_eq!(documents.read.len(), 1);
    assert_eq!(documents.failed.len(), 1);
    assert_eq!(documents.failed.first().map(|(pointer, _)| pointer.as_str()), Some("alpha/vpn.md"));
    Ok(())
}

#[test]
fn a_broken_collection_is_listed_with_its_fault_reported_in_status_and_fails_its_sync() -> Tested {
    let (site, lexicon) = synced_and_closed()?;
    flipped(&lexicon)?;
    let (engine, _) = reopened(&site)?;
    let all = listed(&engine)?;
    assert_eq!(all.iter().map(|one| one.name.as_str()).collect::<Vec<_>>(), ["alpha", "beta"]);
    let alpha = all.first().ok_or("alpha")?;
    assert!(alpha.fault.as_deref().is_some_and(|fault| fault.contains(".lex")), "{alpha:?}");
    assert_eq!((alpha.documents, alpha.passages), (0, 0));
    assert_eq!(all.get(1).map(|beta| (beta.fault.clone(), beta.documents)), Some((None, 1)));
    let state = status(&engine)?;
    assert_eq!(state.collections.iter().map(|detail| detail.described.name.as_str()).collect::<Vec<_>>(), ["beta"]);
    assert_eq!(state.broken.iter().map(|one| one.name.as_str()).collect::<Vec<_>>(), ["alpha"]);
    assert_eq!(state.broken.first().and_then(|one| one.fault.clone()), alpha.fault);
    let synced = sync(&engine, &[], Wait::Words)?;
    let by_name = |name: &str| synced.iter().find(|one| one.name == name);
    let failed = by_name("alpha").ok_or("alpha synced")?;
    assert_eq!((failed.state.as_str(), failed.fault.clone()), ("failed", alpha.fault.clone()));
    assert_eq!(by_name("beta").map(|one| one.state.as_str()), Some("done"));
    Ok(())
}

#[test]
fn a_broken_collection_is_opened_again_after_thirty_seconds() -> Tested {
    let (site, lexicon) = synced_and_closed()?;
    let healthy = fs::read(&lexicon)?;
    flipped(&lexicon)?;
    let (engine, still) = reopened(&site)?;
    assert!(left_out(&engine)?);
    fs::write(&lexicon, healthy)?;
    still.advance(Duration::from_secs(29));
    assert!(left_out(&engine)?, "not before thirty seconds");
    still.advance(Duration::from_secs(1));
    let mended = search(&engine, &["wireguard"], &["alpha"], 4_000)?;
    assert_eq!(mended.partial, None);
    assert!(places(&mended).iter().any(|at| at.starts_with("alpha/vpn.md:")), "{mended:?}");
    assert_eq!(listed(&engine)?.iter().filter(|one| one.fault.is_some()).count(), 0);
    Ok(())
}

#[test]
fn a_broken_collection_is_opened_again_as_soon_as_the_config_changes() -> Tested {
    let (site, lexicon) = synced_and_closed()?;
    let healthy = fs::read(&lexicon)?;
    flipped(&lexicon)?;
    let (engine, _) = reopened(&site)?;
    assert!(left_out(&engine)?);
    fs::write(&lexicon, healthy)?;
    assert!(left_out(&engine)?, "the config is unchanged");
    let (alpha, beta) = (site.dir.path().join("data").join("alpha"), site.dir.path().join("data").join("beta"));
    let extra = site.folder("gamma", &[("g.md", "gamma notes")])?;
    engine.home().write(&folders(&[("alpha", &alpha), ("beta", &beta), ("gamma", &extra)]))?;
    let mended = search(&engine, &["wireguard"], &["alpha"], 4_000)?;
    assert_eq!(mended.partial, None);
    assert_ne!(mended.hits.len(), 0);
    Ok(())
}

#[test]
fn a_search_of_a_home_without_any_collection_is_refused_saying_to_add_one() -> Tested {
    let site = Site::new()?;
    let (home, _) = timed(&site);
    let engine = Engine::open(home, options())?;
    let refused = search(&engine, &["wireguard"], &[], 100).err().unwrap_or_default();
    assert!(refused.contains("there is no collection yet") && refused.contains("sift add"), "{refused}");
    Ok(())
}

#[test]
fn a_home_whose_only_collection_is_broken_answers_with_the_note_and_no_hits() -> Tested {
    let (site, lexicon) = synced_and_closed()?;
    flipped(&lexicon)?;
    let alpha = site.dir.path().join("data").join("alpha");
    let engine = engine_over(&site.home("home"), &[("alpha", &alpha)])?;
    let answer = search(&engine, &["wireguard"], &[], 100)?;
    assert_eq!(answer.hits.len(), 0);
    assert!(answer.partial.unwrap_or_default().starts_with("alpha was left out: "));
    Ok(())
}
