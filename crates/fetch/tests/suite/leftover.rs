use std::path::PathBuf;

use sift_fetch::abreast::FILES_AT_ONCE;
use sift_fetch::named::{Bringing, CHECK_PATIENCE, STALL_PATIENCE, ShelvedLoad, Wish, brought, shelved};
use sift_fetch::progress::Silent;
use sift_fetch::staged::MOST_PARTS;
use sift_fetch::transport::{Served, Transport};
use sift_fetch::unfetched::{Marred, Unfetched};
use sift_model::offered::ModelKind;
use sift_store::files::Files;

use crate::staging::{Seeded, seeded};
use crate::support::{Meddled, NAME, Tried, address_of, replied, stocked};

const CALLS_UNTIL_FREED: usize = 3;
const BY_HAND: &str = "copy the folder from the sift home of a machine that has it";

#[test]
fn a_file_held_in_as_many_parts_as_allowed_goes_on_from_the_bytes_held() -> Tried<()> {
    assert_eq!(MOST_PARTS, 256);
    let seeded = seeded()?;
    seeded.write_bytewise(MOST_PARTS)?;
    assert_eq!(seeded.target_asks()?, [seeded.asked_from(MOST_PARTS)]);
    Ok(())
}

fn assert_freed_after(refusal: fn(u64) -> Served) -> Tried<()> {
    let seeded = seeded()?;
    seeded.write_bytewise(1)?;
    let address = address_of(&seeded.stock, &seeded.target);
    let server = Meddled::over(&seeded.stock.depot, move |asked| {
        (asked.address == address && asked.from > 0).then(|| Ok(replied(refusal(asked.from), Vec::new())))
    });
    let last = (0..CALLS_UNTIL_FREED).map(|_| seeded.stock.fetch(&server)).last();
    assert_eq!(last, Some(Ok(seeded.stock.place())));
    Ok(())
}

#[test]
fn a_server_that_answers_every_range_from_another_byte_does_not_block_the_file_for_good() -> Tried<()> {
    assert_freed_after(|from| Served::Part { from: from.saturating_add(1) })
}

#[test]
fn a_server_that_refuses_every_range_as_unsatisfiable_does_not_block_the_file_for_good() -> Tried<()> {
    assert_freed_after(|_| Served::Refused(416))
}

#[test]
fn an_answer_without_a_size_that_begins_with_other_bytes_does_not_spoil_the_bytes_held() -> Tried<()> {
    let seeded = seeded()?;
    seeded.write_bytewise(1)?;
    let address = address_of(&seeded.stock, &seeded.target);
    let page = Meddled::over(&seeded.stock.depot, move |asked| {
        (asked.address == address).then(|| Ok(replied(Served::Whole, b"<html>try later</html>".to_vec())))
    });
    let refused = seeded.stock.fetch(&page);
    let cause = "the server ended its answer early".to_owned();
    let early = Marred::Cut { held: 1, length: seeded.target.length, cause };
    assert_eq!(refused, Err(Unfetched::Marred { file: seeded.target.name.to_owned(), how: early }));
    assert_eq!(seeded.target_asks()?, [seeded.asked_from(1)]);
    Ok(())
}

#[test]
fn a_package_that_is_there_is_returned_on_a_machine_without_trusted_roots() -> Tried<()> {
    let stock = stocked()?;
    assert_eq!(stock.fetch(&stock.depot), Ok(stock.place()));
    let dial = || -> Result<Box<dyn Transport>, Unfetched> { Err(Unfetched::Rootless("no roots".to_owned())) };
    let bringing = Bringing {
        files: &stock.files,
        clock: stock.clock.as_ref(),
        dial: &dial,
        patience: STALL_PATIENCE,
        checking: CHECK_PATIENCE,
        at_once: FILES_AT_ONCE,
    };
    let entries = [stock.entry()];
    let wish = Wish { entries: &entries, name: NAME, kind: ModelKind::Embedding, shelf: &stock.packages };
    assert_eq!(brought(&bringing, &wish, &mut Silent), Ok(stock.place()));
    let shelving = ShelvedLoad { shelf: &stock.packages, load: &stock.entry() };
    let unasked = Unfetched::Rootless("no roots".to_owned());
    assert_eq!(shelved(&bringing, &[shelving, shelving], &mut Silent), [Err(unasked.clone()), Err(unasked)]);
    Ok(())
}

#[test]
fn a_machine_without_trusted_roots_is_told_the_way_by_hand() {
    let said = Unfetched::Rootless("no roots here".to_owned()).to_string();
    assert_eq!((said.matches("no roots here").count(), said.matches(BY_HAND).count()), (1, 1), "{said}");
}

struct Resumed {
    seeded: Seeded,
    first: Result<PathBuf, Unfetched>,
    kept: bool,
}

fn resumed(held: &[u8], answer: impl Fn(&[u8]) -> Vec<u8>) -> Tried<Resumed> {
    let seeded = seeded()?;
    seeded.write_part(0, held)?;
    let bytes = answer(&seeded.stock.depot.bytes(seeded.target.name)?);
    let address = address_of(&seeded.stock, &seeded.target);
    let server = Meddled::over(&seeded.stock.depot, move |asked| {
        (asked.address == address).then(|| Ok(replied(Served::Whole, bytes.clone())))
    });
    let first = seeded.stock.fetch(&server);
    let kept = seeded.stock.leftovers(&seeded.target)?.len() == 1;
    Ok(Resumed { seeded, first, kept })
}

fn mismatched(seeded: &Seeded) -> Result<PathBuf, Unfetched> {
    Err(Unfetched::Marred { file: seeded.target.name.to_owned(), how: Marred::Mismatched })
}

#[test]
fn wrong_bytes_held_are_thrown_away_once_a_whole_answer_proves_them_wrong() -> Tried<()> {
    let Resumed { seeded, first, kept } = resumed(b"wrong", <[u8]>::to_vec)?;
    assert_eq!((first, kept), (mismatched(&seeded), false));
    assert_eq!(seeded.target_asks()?, [seeded.asked_from(0)]);
    Ok(())
}

#[test]
fn a_whole_answer_of_other_bytes_proves_nothing_and_the_bytes_held_stay() -> Tried<()> {
    let Resumed { seeded, first, kept } = resumed(b"held", |bytes| vec![0x55; bytes.len()])?;
    assert_eq!((first, kept), (mismatched(&seeded), true));
    Ok(())
}

#[test]
fn a_joined_file_left_by_a_killed_call_is_gone_on_from_and_the_parts_beside_it_are_not_joined_again() -> Tried<()> {
    let seeded = seeded()?;
    let bytes = seeded.stock.depot.bytes(seeded.target.name)?;
    let joined = seeded.stock.stage().join(format!("{}.joined", seeded.target.name));
    seeded.stock.files.write(&joined, bytes.get(..9).ok_or("nine bytes")?)?;
    seeded.write_bytewise(4)?;
    assert_eq!(seeded.target_asks()?, [seeded.asked_from(9)]);
    Ok(())
}
