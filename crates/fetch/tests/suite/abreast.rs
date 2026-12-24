use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use sift_core::held::locked;
use sift_core::time::Deadline;
use sift_fetch::abreast::{FILES_AT_ONCE, LoadOrder, TO_A_HOST, abreast};
use sift_fetch::fetch::{Load, LoadFile};
use sift_fetch::progress::{LoadTally, Silent};
use sift_fetch::staged::Staging;
use sift_fetch::unfetched::{Marred, Unfetched};
use sift_store::files::Files;
use sift_testkit::latch::Latch;

use crate::fetching::Barred;
use crate::support::{Stocked, Tried, stocked};

const PATIENCE: Duration = Duration::from_secs(5);
const ROOM: u64 = 100;

#[derive(Default)]
struct Harbour {
    seen: Mutex<Seen>,
    crowded: Latch,
}

#[derive(Default)]
struct Seen {
    names: Vec<&'static str>,
    now: BTreeMap<&'static str, usize>,
    most: BTreeMap<&'static str, usize>,
    most_in_all: usize,
}

impl Harbour {
    fn berth(&self, host: &'static str, name: &'static str) {
        let mut seen = locked(&self.seen);
        seen.names.push(name);
        let berthed = seen.now.entry(host).or_default();
        *berthed = berthed.saturating_add(1);
        let (here, all) = (*berthed, seen.now.values().sum::<usize>());
        let most = seen.most.entry(host).or_default();
        *most = here.max(*most);
        seen.most_in_all = all.max(seen.most_in_all);
        if all >= FILES_AT_ONCE {
            self.crowded.release();
        }
    }

    fn leave(&self, host: &'static str) {
        locked(&self.seen).now.entry(host).and_modify(|berthed| *berthed = berthed.saturating_sub(1));
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Fate {
    #[default]
    Lands,
    Meets,
    Sinks,
    Breaks,
    Strays,
}

#[derive(Clone, Copy)]
struct Crate {
    name: &'static str,
    address: &'static str,
    length: u64,
    fate: Fate,
}

struct Shipped<'a> {
    crated: Crate,
    harbour: &'a Harbour,
}

struct Ship<'a> {
    label: &'static str,
    crates: Vec<Crate>,
    harbour: &'a Harbour,
}

impl LoadFile for Shipped<'_> {
    fn address(&self) -> &str {
        self.crated.address
    }

    fn arriving(&self) -> u64 {
        self.crated.length
    }

    fn name(&self) -> &str {
        self.crated.name
    }

    fn stage(&self, _staging: &Staging<'_>, place: &Path, _tally: &LoadTally<'_>) -> Result<(), Unfetched> {
        let Crate { name, address, fate, .. } = self.crated;
        self.harbour.berth(address, name);
        let alone = fate == Fate::Meets && self.harbour.crowded.closed_after(PATIENCE);
        self.harbour.leave(address);
        match fate {
            Fate::Sinks => return Err(sunk(name)),
            Fate::Breaks => std::panic::resume_unwind(Box::new("the hold gave way")),
            Fate::Lands | Fate::Meets | Fate::Strays => {}
        }
        let berth = if fate == Fate::Strays { place.with_file_name("elsewhere") } else { place.to_owned() };
        let written = fs::create_dir_all(place.with_file_name("")).and_then(|()| fs::write(berth, name));
        if alone || written.is_err() { Err(sunk("a crate that met no others")) } else { Ok(()) }
    }
}

impl Load for Ship<'_> {
    fn label(&self) -> &str {
        self.label
    }

    fn folder(&self) -> &str {
        self.label
    }

    fn whole(&self, _files: &dyn Files, place: &Path, _deadline: Deadline) -> Result<bool, Unfetched> {
        Ok(self.crates.iter().all(|crated| place.join(crated.name).is_file()))
    }

    fn room(&self, _files: &dyn Files, _stage: &Path) -> Result<u64, Unfetched> {
        Ok(ROOM)
    }

    fn shares(&self) -> Vec<Box<dyn LoadFile + '_>> {
        let shipped = |crated: &Crate| Shipped { crated: *crated, harbour: self.harbour };
        self.crates.iter().map(|crated| -> Box<dyn LoadFile + '_> { Box::new(shipped(crated)) }).collect()
    }
}

fn sunk(name: &str) -> Unfetched {
    Unfetched::Marred { file: name.to_owned(), how: Marred::Mismatched }
}

fn crated(name: &'static str, address: &'static str, length: u64) -> Crate {
    Crate { name, address, length, fate: Fate::default() }
}

fn shipped(stock: &Stocked, files: &dyn Files, ships: &[&Ship<'_>], at_once: usize) -> Vec<Result<PathBuf, Unfetched>> {
    let fetching = stock.fetching_over(&stock.depot, files);
    let orders: Vec<LoadOrder<'_>> = ships.iter().map(|ship| LoadOrder { fetching, load: *ship }).collect();
    abreast(&orders, at_once, &mut Silent)
}

#[test]
fn eight_files_arrive_side_by_side_and_never_more_than_four_from_one_host() -> Tried<()> {
    assert_eq!([FILES_AT_ONCE, TO_A_HOST], [8, 4]);
    let (stock, harbour) = (stocked()?, Harbour::default());
    let meeting = |name, address| Crate { fate: Fate::Meets, ..crated(name, address, 1) };
    let far = ["a", "b", "c", "d", "e", "f"].map(|name| meeting(name, "https://far.example.org/x"));
    let near = ["g", "h", "i", "j", "k"].map(|name| meeting(name, "https://near.example.org/y"));
    let last = [meeting("l", "https://far.example.org/x")];
    let ship = |label, crates: &[Crate]| Ship { label, crates: crates.to_vec(), harbour: &harbour };
    let ships = [ship("first", &far), ship("second", &near), ship("third", &last)];
    let placed = shipped(&stock, &stock.files, &ships.each_ref(), FILES_AT_ONCE);
    let place = |label| Ok(stock.packages.join(label));
    assert_eq!(placed, [place("first"), place("second"), place("third")]);
    let seen = locked(&harbour.seen);
    let most = [("https://far.example.org/x", 4), ("https://near.example.org/y", 4)];
    assert_eq!((seen.most_in_all, &seen.most), (8, &BTreeMap::from(most)));
    drop(seen);
    Ok(())
}

#[test]
fn the_largest_file_of_all_loads_is_fetched_first() -> Tried<()> {
    let (stock, harbour) = (stocked()?, Harbour::default());
    let host = "https://example.org/z";
    let one = Ship { label: "one", crates: vec![crated("small", host, 1), crated("vast", host, 9)], harbour: &harbour };
    let two = Ship { label: "two", crates: vec![crated("tiny", host, 0), crated("large", host, 5)], harbour: &harbour };
    assert!(shipped(&stock, &stock.files, &[&one, &two], 1).iter().all(Result::is_ok));
    assert_eq!(locked(&harbour.seen).names, ["vast", "large", "small", "tiny"]);
    Ok(())
}

#[test]
fn a_file_that_fails_ends_its_own_load_and_the_others_go_on() -> Tried<()> {
    let (stock, harbour) = (stocked()?, Harbour::default());
    let host = "https://example.org/z";
    let sinking = Crate { fate: Fate::Sinks, ..crated("leaking", host, 7) };
    let ill = Ship { label: "ill", crates: vec![sinking, crated("spared", host, 3)], harbour: &harbour };
    let well = Ship { label: "well", crates: vec![crated("sound", host, 5)], harbour: &harbour };
    let ended = shipped(&stock, &stock.files, &[&ill, &well], 1);
    assert_eq!(ended, [Err(sunk("leaking")), Ok(stock.packages.join("well"))]);
    assert_eq!(locked(&harbour.seen).names, ["leaking", "sound"]);
    Ok(())
}

#[test]
fn a_load_that_is_not_whole_once_every_file_came_is_not_placed_and_leaves_no_stage() -> Tried<()> {
    let (stock, harbour) = (stocked()?, Harbour::default());
    let host = "https://example.org/z";
    let straying = Crate { fate: Fate::Strays, ..crated("astray", host, 7) };
    let ship = Ship { label: "short", crates: vec![straying, crated("sound", host, 5)], harbour: &harbour };
    assert_eq!(shipped(&stock, &stock.files, &[&ship], 1), [Err(sunk("short"))]);
    let left = [stock.packages.join("short"), stock.staging.join("short")].map(|folder| folder.is_dir());
    assert_eq!((locked(&harbour.seen).names.len(), left), (2, [false, false]));
    Ok(())
}

#[test]
fn loads_that_fit_one_by_one_but_not_together_are_told_apart_before_a_byte_arrives() -> Tried<()> {
    let (stock, harbour) = (stocked()?, Harbour::default());
    let ship = |label, name| Ship { label, crates: vec![crated(name, "https://example.org/z", 1)], harbour: &harbour };
    let ships = [ship("fits", "a"), ship("spills", "b"), ship("spills too", "c")];
    let free = ROOM.saturating_mul(2).saturating_sub(1);
    let little = Barred { inner: &stock.files, shut: PathBuf::new(), free };
    let cramped = Unfetched::Cramped { folder: stock.staging.clone(), needed: ROOM.saturating_mul(2), free };
    let ended = shipped(&stock, &little, &ships.each_ref(), 1);
    assert_eq!(ended, [Ok(stock.packages.join("fits")), Err(cramped.clone()), Err(cramped)]);
    assert_eq!(locked(&harbour.seen).names, ["a"]);
    Ok(())
}

#[test]
fn a_fetch_that_breaks_off_inside_is_told_with_its_cause() -> Tried<()> {
    let (stock, harbour) = (stocked()?, Harbour::default());
    let breaking = Crate { fate: Fate::Breaks, ..crated("rotten", "https://example.org/z", 1) };
    let ship = Ship { label: "wreck", crates: vec![breaking], harbour: &harbour };
    let ended = shipped(&stock, &stock.files, &[&ship], 1);
    let cause = "the work broke off: the hold gave way".to_owned();
    assert_eq!(ended, [Err(Unfetched::Marred { file: "wreck".to_owned(), how: Marred::Broken { cause } })]);
    Ok(())
}

#[test]
fn a_load_that_is_there_already_is_not_fetched_while_another_arrives() -> Tried<()> {
    let (stock, harbour) = (stocked()?, Harbour::default());
    let ship = |label, name| Ship { label, crates: vec![crated(name, "https://example.org/z", 1)], harbour: &harbour };
    let (here, coming) = (ship("here", "a"), ship("coming", "b"));
    fs::create_dir_all(stock.packages.join("here"))?;
    fs::write(stock.packages.join("here").join("a"), "a")?;
    let ended = shipped(&stock, &stock.files, &[&here, &coming], FILES_AT_ONCE);
    assert_eq!(ended, [Ok(stock.packages.join("here")), Ok(stock.packages.join("coming"))]);
    assert_eq!(locked(&harbour.seen).names, ["b"]);
    Ok(())
}
