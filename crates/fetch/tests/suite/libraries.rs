use std::path::{Path, PathBuf};

use sift_core::num::wide;
use sift_fetch::fetch::STAGING;
use sift_fetch::unfetched::{Marred, Unfetched};
use sift_model::libraries::{Library, Needed};
use sift_store::lock::Lock;

use crate::fetching::Barred;
use crate::supply::{ENGINE, LICENCE, Manner, engine, hexed, listed_under, supplied, supplied_as};
use crate::support::Tried;

const ENDED: &str = "the server ended its answer early";

fn assert_whole(place: &Path) -> Tried<()> {
    assert_eq!(listed_under(place)?, [ENGINE, LICENCE]);
    assert_eq!(std::fs::read(place.join(LICENCE))?, b"You may use the engine.");
    assert!(std::fs::read(place.join(ENGINE))? == engine(), "the engine is not what was published");
    Ok(())
}

#[test]
fn a_stored_and_a_deflated_file_arrive_as_the_table_says_and_only_their_spans_are_asked_for() -> Tried<()> {
    let supplied = supplied()?;
    let place = supplied.fetch()?;
    assert_whole(&place)?;
    assert_eq!(supplied.house.asked(), [supplied.span(ENGINE, 0)?, supplied.span(LICENCE, 0)?]);
    assert_eq!(supplied.fetch()?, place);
    assert_eq!(supplied.house.asked(), Vec::<String>::new());
    Ok(())
}

#[test]
fn a_file_that_is_longer_or_shorter_than_its_pin_or_has_another_digest_is_refused_and_nothing_is_put_in_place()
-> Tried<()> {
    let changes: [fn(&mut Library); 4] = [
        |library| library.length = library.length.saturating_sub(1),
        |library| library.length = library.length.saturating_add(1),
        |library| library.digest = hexed(b"other bytes"),
        |library| library.packed = library.packed.div_euclid(2),
    ];
    for change in changes {
        let supplied = supplied_as(change)?;
        let refused = Unfetched::Marred { file: ENGINE.to_owned(), how: Marred::Mismatched };
        assert_eq!(supplied.fetch(), Err(refused));
        assert_eq!(supplied.placed()?, Vec::<String>::new());
        assert_eq!(supplied.staged()?, Vec::<String>::new());
    }
    Ok(())
}

#[test]
fn an_interrupted_span_goes_on_from_the_byte_where_it_stopped_also_in_another_run() -> Tried<()> {
    let supplied = supplied()?;
    supplied.house.turn(Manner::CutAfter(1_000));
    let length = supplied.needed.last().ok_or("a library")?.library.packed;
    for held in [1_000, 2_000] {
        let how = Marred::Cut { held, length, cause: ENDED.to_owned() };
        assert_eq!(supplied.fetch(), Err(Unfetched::Marred { file: ENGINE.to_owned(), how }));
    }
    supplied.house.asked();
    supplied.house.turn(Manner::Honest);
    assert_whole(&supplied.fetch()?)?;
    assert_eq!(supplied.house.asked(), [supplied.span(ENGINE, 2_000)?, supplied.span(LICENCE, 0)?]);
    Ok(())
}

#[test]
fn a_server_that_sends_the_whole_archive_for_a_span_is_told_as_such_and_nothing_of_it_is_taken() -> Tried<()> {
    let supplied = supplied()?;
    supplied.house.turn(Manner::WholeArchive);
    assert_eq!(supplied.fetch(), Err(Unfetched::Marred { file: ENGINE.to_owned(), how: Marred::Unparted }));
    assert_eq!(supplied.placed()?, Vec::<String>::new());
    Ok(())
}

#[test]
fn a_folder_with_a_changed_or_a_missing_file_does_not_count_and_is_fetched_anew() -> Tried<()> {
    let supplied = supplied()?;
    let place = supplied.fetch()?;
    let mut changed = engine();
    changed.reverse();
    std::fs::write(place.join(ENGINE), changed)?;
    assert_eq!(supplied.fetch()?, place);
    assert_whole(&place)?;
    std::fs::remove_file(place.join(LICENCE))?;
    assert_eq!(supplied.fetch()?, place);
    assert_whole(&place)
}

#[test]
fn a_second_fetch_of_a_route_at_the_same_time_is_told_that_one_runs() -> Tried<()> {
    let supplied = supplied()?;
    let folder = supplied.fetch()?;
    std::fs::remove_dir_all(&folder)?;
    let name = folder.file_name().ok_or("a folder's name")?.to_string_lossy().into_owned();
    let _held = Lock::file(&supplied.runtimes().join(STAGING).join(format!("{name}.lock")))?;
    assert_eq!(supplied.fetch(), Err(Unfetched::Busy { label: "the libraries of rtx".to_owned() }));
    Ok(())
}

#[test]
fn room_is_asked_for_only_for_what_is_still_missing() -> Tried<()> {
    let supplied = supplied()?;
    let engine = supplied.needed.last().ok_or("a library")?.library;
    let held = 1_000;
    supplied.house.turn(Manner::CutAfter(held));
    assert!(matches!(supplied.fetch(), Err(Unfetched::Marred { how: Marred::Cut { .. }, .. })));
    let licence = supplied.stage().join(LICENCE);
    std::fs::create_dir_all(licence.parent().ok_or("a folder")?)?;
    std::fs::write(&licence, b"You may use the engine.")?;
    assert_eq!(supplied.staged()?, ["engine.bin.packed.part0", LICENCE]);
    let arriving = engine.packed.saturating_sub(wide(held));
    let needed = engine.length.saturating_add(arriving).saturating_add(engine.packed);
    let cramped = Barred { inner: &supplied.files, shut: PathBuf::new(), free: 0 };
    let folder = supplied.runtimes().join(STAGING);
    assert_eq!(supplied.fetch_through(&cramped), Err(Unfetched::Cramped { folder, needed, free: 0 }));
    Ok(())
}

#[test]
fn too_little_room_for_what_arrives_and_what_it_unpacks_to_is_told_before_anything_is_asked_for() -> Tried<()> {
    let supplied = supplied()?;
    let both = |needed: &Needed| needed.library.length.saturating_add(needed.library.packed);
    let needed = supplied.needed.iter().map(both).sum::<u64>();
    let barred = |free| Barred { inner: &supplied.files, shut: PathBuf::new(), free };
    let folder = supplied.runtimes().join(STAGING);
    let free = needed.saturating_sub(1);
    assert_eq!(supplied.fetch_through(&barred(free)), Err(Unfetched::Cramped { folder, needed, free }));
    assert_eq!(supplied.house.asked(), Vec::<String>::new());
    assert_whole(&supplied.fetch_through(&barred(needed))?)
}
