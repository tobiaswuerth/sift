use std::io;

use sift_core::num::wide;
use sift_fetch::progress::Silent;
use sift_fetch::staged::MOST_PARTS;
use sift_fetch::unfetched::{Marred, Unfetched};
use sift_model::offered::FilePin;
use sift_store::files::Files;

use crate::crashing::empty;
use crate::support::{Meddled, Stocked, Tried, address_of, broken_after, fetched, listed_in, opens_at, stocked};

pub(crate) struct Seeded {
    pub(crate) stock: Stocked,
    pub(crate) target: FilePin,
    bytes: Vec<u8>,
}

pub(crate) fn seeded() -> Tried<Seeded> {
    let stock = stocked()?;
    let target = stock.largest()?;
    let bytes = stock.depot.bytes(target.name)?;
    Ok(Seeded { stock, target, bytes })
}

impl Seeded {
    pub(crate) fn write_part(&self, number: usize, bytes: &[u8]) -> Tried<()> {
        let place = self.stock.stage().join(format!("{}.part{number}", self.target.name));
        std::fs::create_dir_all(place.parent().ok_or("a part without a folder")?)?;
        Ok(std::fs::write(place, bytes)?)
    }

    pub(crate) fn target_asks(&self) -> Tried<Vec<String>> {
        self.target_asks_over(&self.stock.files)
    }

    fn target_asks_over(&self, files: &dyn Files) -> Tried<Vec<String>> {
        let server = Meddled::over(&self.stock.depot, |_| None);
        let fetching = self.stock.fetching_over(&server, files);
        assert_eq!(fetched(&fetching, &self.stock.entry(), &mut Silent), Ok(self.stock.place()));
        assert_eq!(files.list(&self.stock.place())?, self.stock.top());
        assert!(opens_at(&self.stock, files, &self.stock.place()));
        let address = address_of(&self.stock, &self.target);
        Ok(server.heard().into_iter().filter(|asked| asked.starts_with(&format!("{address}@"))).collect())
    }

    pub(crate) fn asked_from(&self, from: usize) -> String {
        format!("{}@{from}", address_of(&self.stock, &self.target))
    }

    pub(crate) fn write_bytewise(&self, count: usize) -> Tried<()> {
        self.bytes.iter().take(count).enumerate().try_for_each(|(number, byte)| self.write_part(number, &[*byte]))
    }
}

#[test]
fn a_staged_file_of_the_right_length_with_other_bytes_is_fetched_again_alone() -> Tried<()> {
    let seeded = seeded()?;
    let place = seeded.stock.stage().join(seeded.target.name);
    let mut other = seeded.bytes.clone();
    other.iter_mut().take(1).for_each(|byte| *byte ^= 0x40);
    seeded.stock.files.write(&place, &other)?;
    assert_eq!(seeded.target_asks()?, [seeded.asked_from(0)]);
    Ok(())
}

#[test]
fn a_part_left_beyond_a_gap_is_removed_and_never_joined() -> Tried<()> {
    let seeded = seeded()?;
    seeded.write_part(1, b"stale")?;
    assert_eq!(seeded.target_asks()?, [seeded.asked_from(0)]);
    let placed = seeded.stock.place().join(seeded.target.name);
    let beside = listed_in(&seeded.stock, placed.parent().ok_or("a file without a folder")?)?;
    let leaf = placed.file_name().map_or_default(|name| name.to_string_lossy().into_owned());
    assert_eq!(beside.into_iter().filter(|name| name.starts_with(&leaf)).collect::<Vec<_>>(), [leaf]);
    Ok(())
}

#[test]
fn a_part_left_beyond_a_gap_is_never_joined_to_the_bytes_of_a_later_call() -> Tried<()> {
    let seeded = seeded()?;
    seeded.write_part(1, b"stale")?;
    let half = seeded.bytes.len() / 2;
    let front = seeded.bytes.get(..half).ok_or("half a file")?.to_vec();
    let address = address_of(&seeded.stock, &seeded.target);
    let cutting = Meddled::over(&seeded.stock.depot, move |asked| {
        (asked.address == address).then(|| Ok(broken_after(front.clone(), io::ErrorKind::ConnectionReset, "reset")))
    });
    let cut = Marred::Cut { held: wide(half), length: seeded.target.length, cause: "reset".to_owned() };
    let refused = Unfetched::Marred { file: seeded.target.name.to_owned(), how: cut };
    assert_eq!(seeded.stock.fetch(&cutting), Err(refused));
    assert_eq!(seeded.target_asks()?, [seeded.asked_from(half)]);
    Ok(())
}

#[test]
fn one_part_fewer_than_allowed_goes_on_from_the_bytes_held() -> Tried<()> {
    let seeded = seeded()?;
    let held = empty(&seeded.stock);
    for (number, byte) in seeded.bytes.iter().take(MOST_PARTS - 1).enumerate() {
        let name = format!("{}.part{number}", seeded.target.name);
        held.memory.write(&seeded.stock.stage().join(name), &[*byte])?;
    }
    assert_eq!(seeded.target_asks_over(&held)?, [seeded.asked_from(MOST_PARTS - 1)]);
    Ok(())
}

#[test]
fn parts_longer_than_the_file_are_thrown_away() -> Tried<()> {
    let seeded = seeded()?;
    let mut longer = seeded.bytes.clone();
    longer.push(0);
    seeded.write_part(0, &longer)?;
    assert_eq!(seeded.target_asks()?, [seeded.asked_from(0)]);
    Ok(())
}

#[test]
fn parts_that_hold_the_whole_file_are_assembled_without_asking() -> Tried<()> {
    let seeded = seeded()?;
    let (front, back) = seeded.bytes.split_at(seeded.bytes.len() / 3);
    seeded.write_part(0, front)?;
    seeded.write_part(1, back)?;
    assert_eq!(seeded.target_asks()?, Vec::<String>::new());
    Ok(())
}

#[test]
fn a_whole_staged_file_is_not_asked_for_again() -> Tried<()> {
    let seeded = seeded()?;
    let place = seeded.stock.stage().join(seeded.target.name);
    seeded.stock.files.write(&place, &seeded.bytes)?;
    assert_eq!(seeded.target_asks()?, Vec::<String>::new());
    Ok(())
}

#[test]
fn a_staged_file_of_another_length_is_fetched_anew() -> Tried<()> {
    let seeded = seeded()?;
    let place = seeded.stock.stage().join(seeded.target.name);
    seeded.stock.files.write(&place, b"short")?;
    assert_eq!(seeded.target_asks()?, [seeded.asked_from(0)]);
    Ok(())
}

#[test]
fn parts_left_beside_a_whole_staged_file_do_not_reach_the_package() -> Tried<()> {
    let seeded = seeded()?;
    let place = seeded.stock.stage().join(seeded.target.name);
    seeded.stock.files.write(&place, &seeded.bytes)?;
    seeded.write_part(1, b"left")?;
    seeded.write_part(3, b"over")?;
    assert_eq!(seeded.target_asks()?, Vec::<String>::new());
    let placed = seeded.stock.place().join(seeded.target.name);
    let beside = listed_in(&seeded.stock, placed.parent().ok_or("a file without a folder")?)?;
    let leaf = placed.file_name().map_or_default(|name| name.to_string_lossy().into_owned());
    assert_eq!(beside.into_iter().filter(|name| name.starts_with(&leaf)).collect::<Vec<_>>(), [leaf]);
    Ok(())
}
