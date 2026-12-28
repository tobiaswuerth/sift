use std::fs;
use std::time::Duration;

use std::sync::Arc;

use sift_engine::call::{Call, Wait};
use sift_engine::config::Secret;
use sift_engine::door::{Door, announce};
use sift_engine::engine::Engine;
use sift_engine::fault::Fault;
use sift_engine::reply::{ModelStatus, SyncPhase, Synced};
use sift_sync::report::{Dropped, Skipped};
use sift_testkit::kit::{MFA, VPN};

use crate::rig::{
    Gate, Rig, Tested, Unplugged, answered, converter_program, gated_options, listed, options, places, read, searching,
    settled, status, sync, syncing,
};

fn notes(rig: &Rig) -> Result<std::path::PathBuf, Box<dyn std::error::Error>> {
    let folder = rig.folder("notes", &[("vpn.md", VPN), ("mfa.txt", MFA)])?;
    rig.add("notes", &folder)?;
    Ok(folder)
}

#[test]
fn a_sync_reads_the_folder_and_reports_what_it_found() -> Tested {
    let rig = Rig::new()?;
    notes(&rig)?;
    let engine = rig.engine()?;
    let synced = sync(&engine, &[], Wait::Words)?;
    let wanted =
        Synced { name: "notes".to_owned(), phase: SyncPhase::Done, added: 2, passages: 3, ..Synced::default() };
    assert_eq!(synced, [wanted]);
    Ok(())
}

#[test]
fn a_search_finds_the_synced_words_and_a_read_returns_the_lines_of_the_hit() -> Tested {
    let rig = Rig::new()?;
    notes(&rig)?;
    let engine = rig.engine()?;
    sync(&engine, &[], Wait::Words)?;
    let found = answered(&engine, &searching(&["wireguard tunnel"], &["notes"], 4_000))?;
    assert_eq!(places(&found), ["notes/vpn.md:1-7"]);
    assert_eq!(found.partial, None);
    let documents = read(&engine, &["notes/vpn.md:5-7", "notes/mfa.txt:1-1"], 4_000)?;
    let texts: Vec<&str> = documents.read.iter().map(|lines| lines.text.as_str()).collect();
    assert_eq!(
        texts,
        ["## Windows\n\nInstall the wireguard tunnel service.", "Codes come from the authenticator app."]
    );
    assert!(documents.failed.is_empty() && documents.left_out.is_empty());
    Ok(())
}

#[test]
fn one_answer_that_does_not_fit_is_cut_down_to_addresses() -> Tested {
    let rig = Rig::new()?;
    notes(&rig)?;
    let engine = rig.engine()?;
    sync(&engine, &[], Wait::Words)?;
    let found = answered(&engine, &searching(&["wireguard"], &["notes"], 17))?;
    assert_eq!(found.hits.len(), 0);
    assert_eq!(found.left_out, ["notes/vpn.md:1-7"]);
    assert_eq!(found.more, 0);
    Ok(())
}

#[test]
fn a_second_sync_finds_nothing_new_and_a_changed_and_a_removed_file_are_counted() -> Tested {
    let rig = Rig::new()?;
    let folder = notes(&rig)?;
    let engine = rig.engine()?;
    sync(&engine, &[], Wait::Words)?;
    let again = sync(&engine, &["notes"], Wait::Words)?;
    let wanted = Synced { name: "notes".to_owned(), phase: SyncPhase::Done, unchanged: 2, ..Synced::default() };
    assert_eq!(again, [wanted]);
    fs::write(folder.join("mfa.txt"), "Codes now come from a hardware key, not an app.")?;
    fs::remove_file(folder.join("vpn.md"))?;
    let changed = sync(&engine, &[], Wait::Words)?;
    let after = Synced {
        name: "notes".to_owned(),
        phase: SyncPhase::Done,
        changed: 1,
        removed: 1,
        passages: 1,
        ..Synced::default()
    };
    assert_eq!(changed, [after]);
    settled(&engine);
    let detail = status(&engine)?;
    let [collection] = detail.collections.as_slice() else { return Err("one collection".into()) };
    assert_eq!((collection.described.documents, collection.described.passages), (1, 1));
    assert_eq!((collection.segments, collection.dead, collection.encoder.clone()), (1, 0, None));
    assert_eq!(collection.described.syncing, None);
    assert_eq!(collection.last.as_ref().map(|last| (last.changed, last.removed)), Some((1, 1)));
    let stages: Vec<&str> = collection.stages.iter().map(|stage| stage.name).collect();
    assert_eq!(stages, ["list", "diff", "read", "convert", "index", "merge"]);
    Ok(())
}

#[test]
fn a_collection_whose_store_holds_nothing_yet_says_so_in_partial_until_synced() -> Tested {
    let rig = Rig::new()?;
    let empty = rig.folder("empty", &[("vpn.md", VPN)])?;
    let folder = rig.folder("notes", &[("mfa.txt", MFA)])?;
    rig.add("empty", &empty)?;
    rig.add("notes", &folder)?;
    let engine = rig.engine()?;
    sync(&engine, &["notes"], Wait::Words)?;
    let found = answered(&engine, &searching(&["authenticator"], &[], 4_000))?;
    assert_eq!(found.hits.len(), 1);
    assert_eq!(found.partial.as_deref(), Some("empty holds nothing yet: sync fills it"));
    let alone = answered(&engine, &searching(&["wireguard"], &["empty"], 4_000))?;
    assert_eq!((alone.hits.len(), alone.partial.as_deref()), (0, Some("empty holds nothing yet: sync fills it")));
    sync(&engine, &["empty"], Wait::Words)?;
    assert_eq!(answered(&engine, &searching(&["wireguard"], &["empty"], 4_000))?.partial, None);
    Ok(())
}

#[test]
fn a_status_names_the_home_the_models_and_the_door_once_one_is_announced() -> Tested {
    let rig = Rig::new()?;
    notes(&rig)?;
    let engine = rig.engine()?;
    let before = status(&engine)?;
    assert_eq!(before.home, rig.home.folder.to_string_lossy());
    assert_eq!((before.model, before.ranker, before.door), (ModelStatus::Unset, ModelStatus::Unset, None));
    assert!(before.remote.is_empty() && before.broken.is_empty());
    assert!(before.config.is_none() && before.held.is_empty());
    announce(&rig.home, &Door { address: "127.0.0.1:7000".to_owned(), token: Secret::new("t"), mark: None })?;
    assert_eq!(status(&engine)?.door.as_deref(), Some("127.0.0.1:7000"));
    Ok(())
}

#[test]
fn a_background_sync_after_a_finished_one_shows_the_new_round_not_the_old_answer() -> Tested {
    let rig = Rig::new()?;
    notes(&rig)?;
    let gate = Gate::closed();
    let engine = Engine::open(rig.home.clone(), gated_options(&rig, Arc::clone(&gate), 2), Arc::new(Unplugged))?;
    sync(&engine, &[], Wait::Words)?;
    settled(&engine);
    let started = sync(&engine, &[], Wait::Nothing)?;
    assert_eq!(started.first().map(|one| (one.phase, one.added)), Some((SyncPhase::Words, 0)));
    gate.open();
    settled(&engine);
    Ok(())
}

#[test]
fn a_background_sync_asked_for_while_another_runs_is_answered_at_once_and_follows_it() -> Tested {
    let rig = Rig::new()?;
    notes(&rig)?;
    let gate = Gate::closed();
    let engine = Engine::open(rig.home.clone(), gated_options(&rig, Arc::clone(&gate), 1), Arc::new(Unplugged))?;
    let phases = |told: &[Synced]| told.iter().map(|one| (one.phase, one.added)).collect::<Vec<_>>();
    for _ in 0..2 {
        assert_eq!(phases(&sync(&engine, &[], Wait::Nothing)?), [(SyncPhase::Words, 0)]);
    }
    gate.open();
    settled(&engine);
    let last = status(&engine)?.collections.into_iter().next().and_then(|one| one.last).ok_or("a last sync")?;
    assert_eq!((last.added, last.unchanged), (0, 2), "the second followed the first");
    Ok(())
}

#[test]
fn a_background_sync_shows_its_phase_until_it_is_done() -> Tested {
    let rig = Rig::new()?;
    notes(&rig)?;
    let engine = rig.engine()?;
    let started = sync(&engine, &[], Wait::Nothing)?;
    assert_eq!(started.len(), 1);
    settled(&engine);
    let all = listed(&engine)?;
    assert_eq!(all.iter().map(|each| (each.documents, each.passages)).collect::<Vec<_>>(), [(2, 3)]);
    Ok(())
}

#[test]
fn a_sync_of_a_collection_that_is_not_configured_names_the_ones_that_are() -> Tested {
    let rig = Rig::new()?;
    notes(&rig)?;
    let engine = rig.engine()?;
    let fault = engine.call(&syncing_of("mail")).err().ok_or("a fault")?;
    assert_eq!(fault, Fault::Misasked("there is no collection `mail`: the collections are notes".to_owned()));
    Ok(())
}

#[test]
fn without_any_collection_a_search_a_sync_and_a_read_say_how_to_add_one() -> Tested {
    let rig = Rig::new()?;
    let engine = rig.engine()?;
    let wanted = Fault::Misasked("there is no collection yet: add one with `sift add NAME FOLDER`".to_owned());
    assert_eq!(engine.call(&searching(&["x"], &[], 100)).err(), Some(wanted.clone()));
    assert_eq!(engine.call(&syncing_of("mail")).err(), Some(wanted));
    assert_eq!(listed(&engine)?, []);
    assert_eq!(sync(&engine, &[], Wait::Words)?, []);
    Ok(())
}

fn syncing_of(name: &str) -> Call {
    syncing(&[name], Wait::Words)
}

#[test]
fn a_converted_file_is_found_and_read_with_the_real_converter_and_rests_when_idle() -> Tested {
    let rig = Rig::new()?;
    let folder = rig.folder("logs", &[("app.log", "granite ferry\nsecond line\n")])?;
    rig.add("logs", &folder)?;
    let mut chosen = options(&rig);
    chosen.converter = converter_program()?;
    let engine = Engine::open(rig.home.clone(), chosen, Arc::new(Unplugged))?;
    let synced = sync(&engine, &[], Wait::Words)?;
    assert_eq!(synced.first().map(|one| one.added), Some(1));
    let found = answered(&engine, &searching(&["granite"], &["logs"], 4_000))?;
    assert_eq!(places(&found), ["logs/app.log:1-2"]);
    let documents = read(&engine, &["logs/app.log:1-2"], 4_000)?;
    let texts: Vec<&str> = documents.read.iter().map(|lines| lines.text.as_str()).collect();
    assert_eq!(texts, ["granite ferry\nsecond line"]);
    rig.clock.advance(Duration::from_mins(5));
    engine.rest();
    fs::write(folder.join("app.log"), "basalt ferry\nsecond line\n")?;
    let changed = sync(&engine, &[], Wait::Words)?;
    assert_eq!(changed.first().map(|one| one.changed), Some(1));
    let basalt = answered(&engine, &searching(&["basalt"], &["logs"], 4_000))?;
    assert_eq!(places(&basalt), ["logs/app.log:1-2"]);
    Ok(())
}

#[test]
fn what_a_sync_dropped_or_took_long_over_reaches_whoever_asked_for_it() -> Tested {
    let rig = Rig::new()?;
    let long = "a long summary ".repeat(20);
    let note = format!("---\nkind: note\nsummary: {long}\n---\ngranite");
    let folder =
        rig.folder("notes", &[("a.md", &note), ("b.xyz", "no format sift reads"), ("c.jsonl", "not json\n")])?;
    rig.add("notes", &folder)?;
    let engine = rig.engine()?;
    let told = sync(&engine, &[], Wait::Words)?.into_iter().next().ok_or("one report")?;
    let paths = |list: &[Skipped]| list.iter().map(|one| one.path.clone()).collect::<Vec<_>>();
    assert_eq!((told.added, told.passages, told.dropped), (1, 1, 1));
    assert_eq!(told.dropped_fields, [Dropped { path: "a.md".to_owned(), field: "summary".to_owned() }]);
    assert_eq!((told.skipped, paths(&told.skipped_files)), (1, vec!["b.xyz".to_owned()]));
    assert_eq!((told.failures, paths(&told.failed)), (1, vec!["c.jsonl".to_owned()]));
    Ok(())
}
