use std::sync::Arc;
use std::thread;

use sift_serve::call::{Call, Wait};
use sift_serve::engine::Engine;
use sift_store::failure::Failure;

use crate::common::{Site, Tested, engine_over, listed, opened, places, read, search, status, sync};

fn two() -> Result<(Site, Arc<Engine>), Box<dyn std::error::Error>> {
    let site = Site::new()?;
    let (alpha, beta) = site.notes()?;
    let engine = engine_over(&site.home("home"), &[("alpha", &alpha), ("beta", &beta)])?;
    Ok((site, engine))
}

#[test]
fn a_sync_that_waits_for_words_leaves_both_collections_searchable_and_cites_by_collection() -> Tested {
    let (_site, engine) = two()?;
    let synced = sync(&engine, &[], Wait::Words)?;
    assert_eq!(synced.iter().map(|one| one.name.as_str()).collect::<Vec<_>>(), ["alpha", "beta"]);
    let added: Vec<u64> = synced.iter().map(|one| one.added).collect();
    assert_eq!(added, [2, 1]);
    let found = search(&engine, &["wireguard"], &[], 4_000)?;
    let places = places(&found);
    assert!(places.iter().any(|at| at.starts_with("alpha/vpn.md:")), "{places:?}");
    assert!(places.iter().any(|at| at.starts_with("beta/keys/rotate.txt:")), "{places:?}");
    let only = search(&engine, &["wireguard"], &["beta"], 4_000)?;
    assert!(places_all(&only, "beta/"));
    assert_eq!(found.partial, None);
    Ok(())
}

fn places_all(answer: &sift_search::answer::Answer, prefix: &str) -> bool {
    !answer.hits.is_empty() && places(answer).iter().all(|at| at.starts_with(prefix))
}

#[test]
fn a_sync_without_a_model_ends_done_and_a_second_sync_finds_nothing_new() -> Tested {
    let (_site, engine) = two()?;
    for synced in sync(&engine, &[], Wait::Meaning)? {
        assert_eq!((synced.state.as_str(), synced.fault, synced.encoded), ("done", None, 0));
    }
    for synced in sync(&engine, &[], Wait::Meaning)? {
        assert_eq!((synced.added, synced.changed, synced.removed), (0, 0, 0), "{}", synced.name);
        assert!(synced.unchanged > 0);
    }
    Ok(())
}

#[test]
fn a_sync_that_waits_for_nothing_returns_a_running_job_that_finishes_on_its_own() -> Tested {
    let (_site, engine) = two()?;
    let started = sync(&engine, &["alpha"], Wait::Nothing)?;
    assert_eq!(started.len(), 1);
    assert!(["syncing words", "encoding", "done"].contains(&started.first().map_or("", |one| one.state.as_str())));
    sift_testkit::clock::until(|| listed(&engine).is_ok_and(|all| all.iter().all(|one| one.syncing.is_none())));
    let all = listed(&engine)?;
    assert_eq!(all.iter().map(|one| one.documents).collect::<Vec<_>>(), [2, 0]);
    Ok(())
}

#[test]
fn syncs_of_one_collection_at_the_same_time_each_end_done_and_index_each_document_once() -> Tested {
    let (_site, engine) = two()?;
    let results: Vec<_> = thread::scope(|scope| {
        let handles: Vec<_> = (0..4).map(|_| scope.spawn(|| sync(&engine, &["alpha"], Wait::Words))).collect();
        handles
            .into_iter()
            .map(|handle| handle.join().map_err(|_| "a sync panicked".to_owned()).and_then(|done| done))
            .collect()
    });
    for result in results {
        let synced = result?;
        let one = synced.first().ok_or("one sync")?;
        assert_eq!(one.added + one.unchanged, 2, "a joined or a repeated job sees both documents once: {one:?}");
        assert_eq!(one.fault, None);
    }
    let all = listed(&engine)?;
    assert_eq!(all.first().map(|one| one.documents), Some(2));
    Ok(())
}

#[test]
fn a_read_returns_the_lines_of_a_hit_and_names_what_failed_and_what_did_not_fit() -> Tested {
    let (_site, engine) = two()?;
    sync(&engine, &[], Wait::Words)?;
    let hit = search(&engine, &["wireguard"], &["alpha"], 4_000)?.hits.into_iter().next().ok_or("a hit")?;
    let documents = read(&engine, &[&hit.at, "alpha/missing.md", "beta/keys/rotate.txt"], 100_000)?;
    assert_eq!(documents.read.len(), 2, "{documents:?}");
    assert_eq!(documents.read.first().map(|lines| lines.at.as_str()), Some(hit.at.as_str()));
    assert!(documents.read.first().is_some_and(|lines| lines.text.contains("wireguard")));
    assert_eq!(documents.failed.len(), 1);
    assert_eq!(documents.failed.first().map(|missed| missed.pointer.as_str()), Some("alpha/missing.md"));
    assert!(documents.failed.first().is_some_and(|missed| missed.reason.contains("no document")), "{documents:?}");
    assert_eq!(documents.left_out.len(), 0);
    Ok(())
}

#[test]
fn a_read_whose_budget_is_spent_lists_the_remaining_pointers_as_omitted() -> Tested {
    let (_site, engine) = two()?;
    sync(&engine, &[], Wait::Words)?;
    let documents = read(&engine, &["alpha/vpn.md", "alpha/mfa.txt", "beta/keys/rotate.txt"], 1)?;
    assert_eq!(documents.read.len(), 1, "{documents:?}");
    assert_eq!(documents.left_out, ["alpha/mfa.txt", "beta/keys/rotate.txt"]);
    let none = read(&engine, &["alpha/vpn.md"], 0)?;
    assert_eq!((none.read.len(), none.left_out.len()), (0, 1));
    Ok(())
}

#[test]
fn a_read_of_no_pointer_or_of_more_than_twenty_is_refused_naming_the_bounds() -> Tested {
    let (_site, engine) = two()?;
    let refused = read(&engine, &[], 100).err().unwrap_or_default();
    assert!(refused.contains("between 1 and 20 pointers, not 0"), "{refused}");
    let many: Vec<String> = (0..21).map(|number| format!("alpha/f{number}.md")).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    let refused = read(&engine, &many, 100).err().unwrap_or_default();
    assert!(refused.contains("between 1 and 20 pointers, not 21"), "{refused}");
    let twenty = read(&engine, many.get(..20).unwrap_or_default(), 100)?;
    assert_eq!(twenty.failed.len(), 20);
    Ok(())
}

#[test]
fn collections_lists_what_each_one_holds_by_name_with_its_source() -> Tested {
    let (site, engine) = two()?;
    let before = listed(&engine)?;
    assert_eq!(
        before.iter().map(|one| (one.name.as_str(), one.documents, one.passages)).collect::<Vec<_>>(),
        [("alpha", 0, 0), ("beta", 0, 0)]
    );
    sync(&engine, &[], Wait::Words)?;
    let after = listed(&engine)?;
    assert_eq!(after.iter().map(|one| one.documents).collect::<Vec<_>>(), [2, 1]);
    assert!(after.iter().all(|one| one.passages > 0 && one.encoded == 0 && one.syncing.is_none()), "{after:?}");
    let alpha = site.dir.path().join("data").join("alpha");
    assert_eq!(after.first().map(|one| one.source.clone()), Some(alpha.to_string_lossy().into_owned()));
    Ok(())
}

#[test]
fn status_reports_the_home_the_model_and_each_collections_manifest() -> Tested {
    let (site, engine) = two()?;
    sync(&engine, &[], Wait::Words)?;
    let state = status(&engine)?;
    assert_eq!(state.home, site.home("home").folder.to_string_lossy());
    assert_eq!(state.model, "none");
    assert_eq!(state.door, None);
    assert_eq!(state.remote.len(), 0);
    assert_eq!(state.collections.len(), 2);
    for detail in &state.collections {
        assert!(detail.manifest > 0 && detail.segments > 0, "{detail:?}");
        assert_eq!((detail.dead, detail.encoder.clone()), (0, None));
        assert!(!detail.stages.is_empty(), "{detail:?}");
    }
    Ok(())
}

#[test]
fn an_unknown_collection_in_a_search_or_a_sync_is_refused_listing_the_known_ones() -> Tested {
    let (_site, engine) = two()?;
    let wanted = "there is no collection `zeta`: the collections are alpha, beta";
    assert_eq!(search(&engine, &["wireguard"], &["alpha", "zeta"], 100).err().as_deref(), Some(wanted));
    assert_eq!(sync(&engine, &["zeta"], Wait::Nothing).err().as_deref(), Some(wanted));
    Ok(())
}

#[test]
fn naming_a_collection_in_a_home_that_has_none_says_to_add_one() -> Tested {
    let site = Site::new()?;
    let engine = opened(&site.home("empty"))?;
    let refused = search(&engine, &["x"], &["zeta"], 100).err().unwrap_or_default();
    assert!(refused.contains("there is no collection yet") && refused.contains("sift add"), "{refused}");
    assert!(sync(&engine, &["zeta"], Wait::Nothing).err().is_some_and(|reason| reason.contains("no collection yet")));
    assert_eq!(listed(&engine)?.len(), 0);
    assert_eq!(status(&engine)?.collections.len(), 0);
    Ok(())
}

#[test]
fn a_second_engine_on_the_same_home_is_refused_as_owned() -> Tested {
    let (site, _engine) = two()?;
    let second = opened(&site.home("home")).err();
    assert!(matches!(second, Some(Failure::Owned(_))), "{second:?}");
    Ok(())
}

#[test]
fn a_search_that_names_a_bad_query_or_size_is_refused_not_answered_empty() -> Tested {
    let (_site, engine) = two()?;
    sync(&engine, &[], Wait::Words)?;
    let none = engine.call(&Call::Search(sift_serve::call::Searched {
        queries: Vec::new(),
        filter: None,
        collections: Vec::new(),
        size: 100,
        deadline: None,
    }));
    assert!(none.is_err(), "no query at all must be refused: {none:?}");
    let many: Vec<&str> = vec!["wireguard"; 21];
    assert!(search(&engine, &many, &[], 100).is_err(), "21 phrasings must be refused");
    Ok(())
}

#[test]
fn a_stop_call_ends_only_a_served_engine() -> Tested {
    let site = Site::new()?;
    let (alpha, _) = site.notes()?;
    let engine = engine_over(&site.home("home"), &[("alpha", &alpha)])?;
    let refused = engine.call(&Call::Stop).err().unwrap_or_default();
    assert!(refused.contains("there is no `sift serve` to stop"), "{refused}");
    assert!(!engine.halt.asked(std::time::Duration::ZERO));
    engine.halt.serve();
    assert!(matches!(engine.call(&Call::Stop), Ok(sift_serve::reply::Reply::Stopping)));
    assert!(engine.halt.asked(std::time::Duration::ZERO));
    Ok(())
}

#[test]
fn an_entry_of_the_stores_folder_that_is_no_store_name_is_left_alone() -> Tested {
    let site = Site::new()?;
    let (alpha, _) = site.notes()?;
    let home = site.home("home");
    home.write(&crate::common::folders(&[("alpha", &alpha)]))?;
    let stray = home.folder.join("stores").join("Old Data");
    std::fs::create_dir_all(&stray)?;
    let engine = crate::common::opened(&home)?;
    sync(&engine, &[], Wait::Words)?;
    assert!(stray.is_dir());
    assert_eq!(listed(&engine)?.len(), 1);
    Ok(())
}
