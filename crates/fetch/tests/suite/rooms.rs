use std::path::PathBuf;
use std::sync::Arc;

use sift_core::time::Clock;
use sift_fetch::progress::Silent;
use sift_fetch::unfetched::Unfetched;
use sift_store::files::Files;
use sift_testkit::clock::Still;
use sift_testkit::memory::Memory;

use crate::fetching::Barred;
use crate::hostile::{Foldered, unharmed};
use crate::supply::{ENGINE, supplied};
use crate::support::{Stocked, Tried, fetched, stocked};

fn assert_needs(stock: &Stocked, files: &Foldered, needed: u64) {
    let fetch = |free: u64| {
        let little = Barred { inner: files, shut: PathBuf::new(), free };
        fetched(&stock.fetching_over(&stock.depot, &little), &stock.entry(), &mut Silent)
    };
    let short = needed.saturating_sub(1);
    assert_eq!(fetch(short), Err(Unfetched::Cramped { folder: stock.staging.clone(), needed, free: short }));
    assert_eq!(fetch(needed), Ok(stock.place()));
}

fn holding(stock: &Stocked, left: &str, bytes: &[u8]) -> Tried<Foldered> {
    let clock: Arc<dyn Clock> = Arc::<Still>::clone(&stock.clock);
    let files = unharmed(Memory::from(clock));
    files.write(&stock.stage().join(format!("{}{left}", stock.largest()?.name)), bytes)?;
    Ok(files)
}

fn whole(stock: &Stocked) -> u64 {
    stock.entry().files.iter().map(|pin| pin.length).sum()
}

#[test]
fn an_empty_part_that_a_killed_run_left_needs_room_for_joining_it_too() -> Tried<()> {
    let stock = stocked()?;
    let files = holding(&stock, ".part0", b"")?;
    assert_needs(&stock, &files, whole(&stock).saturating_add(stock.largest()?.length));
    Ok(())
}

#[test]
fn a_part_that_holds_the_whole_file_needs_no_room_at_all() -> Tried<()> {
    let stock = stocked()?;
    let largest = stock.largest()?;
    let files = holding(&stock, ".part0", &stock.depot.bytes(largest.name)?)?;
    assert_needs(&stock, &files, whole(&stock).saturating_sub(largest.length));
    Ok(())
}

#[test]
fn what_a_failed_run_left_at_a_files_place_gives_its_room_to_the_next() -> Tried<()> {
    let stock = stocked()?;
    let files = holding(&stock, "", &[7; 1000])?;
    assert_needs(&stock, &files, whole(&stock).saturating_sub(1000));
    Ok(())
}

#[test]
fn an_unpacked_library_that_a_failed_run_left_in_part_gives_its_room_to_the_next() -> Tried<()> {
    let supplied = supplied()?;
    let needed: u64 = supplied.needed.iter().map(|needed| needed.library.packed + needed.library.length).sum();
    std::fs::create_dir_all(supplied.stage())?;
    std::fs::write(supplied.stage().join(ENGINE), [7; 1000])?;
    let fetch = |free: u64| {
        supplied.fetch_through(&Barred { inner: &supplied.files, shut: PathBuf::new(), free }).map_err(
            |unfetched| matches!(unfetched, Unfetched::Cramped { needed: wanted, .. } if wanted == free.saturating_add(1)),
        )
    };
    assert_eq!(fetch(needed.saturating_sub(1001)), Err(true));
    assert_eq!(fetch(needed.saturating_sub(1000)).map(|place| place.join(ENGINE).is_file()), Ok(true));
    Ok(())
}
