use std::io;
use std::path::{Path, PathBuf};

use sift_core::time::Deadline;
use sift_fetch::progress::Silent;
use sift_fetch::transport::Served;
use sift_fetch::unfetched::{Marred, Unfetched};
use sift_model::offered::ModelKind;
use sift_model::tokens::Tokens;
use sift_store::failure::Failure;
use sift_store::files::{Draft, Files, Space};
use sift_store::lock::Lock;
use sift_testkit::depot::Depot;

use crate::support::{
    Meddled, NAME, Tried, address_of, asks_from, broken_after, fetched, largest_first, listed_in, opens_at, replied,
    stocked, whole_asks,
};

pub(crate) struct Barred<'a> {
    pub(crate) inner: &'a dyn Files,
    pub(crate) shut: PathBuf,
    pub(crate) free: u64,
}

impl Space for Barred<'_> {
    fn free(&self, _folder: &Path) -> Result<u64, Failure> {
        Ok(self.free)
    }
}

impl Files for Barred<'_> {
    fn length(&self, path: &Path) -> Result<u64, Failure> {
        if path == self.shut {
            return Err(Failure::Denied(path.to_owned()));
        }
        self.inner.length(path)
    }

    fn create(&self, path: &Path) -> Result<Box<dyn Draft>, Failure> {
        self.inner.create(path)
    }

    fn read(&self, path: &Path, from: u64, length: u64, deadline: Deadline) -> Result<Vec<u8>, Failure> {
        self.inner.read(path, from, length, deadline)
    }

    fn rename(&self, from: &Path, to: &Path) -> Result<(), Failure> {
        self.inner.rename(from, to)
    }

    fn link(&self, from: &Path, to: &Path) -> Result<(), Failure> {
        self.inner.link(from, to)
    }

    fn remove(&self, path: &Path) -> Result<(), Failure> {
        self.inner.remove(path)
    }

    fn list(&self, folder: &Path) -> Result<Vec<String>, Failure> {
        self.inner.list(folder)
    }

    fn settle(&self, folder: &Path) -> Result<(), Failure> {
        self.inner.settle(folder)
    }

    fn erase(&self, folder: &Path) -> Result<(), Failure> {
        if folder == self.shut { Err(Failure::Denied(folder.to_owned())) } else { self.inner.erase(folder) }
    }
}

#[test]
fn a_package_is_fetched_whole_and_fetching_again_asks_nothing() -> Tried<()> {
    let stock = stocked()?;
    let first = Meddled::over(&stock.depot, |_| None);
    assert_eq!(stock.fetch(&first), Ok(stock.place()));
    assert_eq!(first.heard(), whole_asks(&stock));
    assert_eq!(listed_in(&stock, &stock.place())?, stock.top());
    assert!(opens_at(&stock, &stock.files, &stock.place()));
    assert_eq!(listed_in(&stock, &stock.staging)?, [format!("{}.lock", stock.entry().hash)]);
    let again = Meddled::over(&stock.depot, |_| None);
    assert_eq!(stock.fetch(&again), Ok(stock.place()));
    assert_eq!(again.heard(), Vec::<String>::new());
    Ok(())
}

#[test]
fn a_file_with_one_changed_byte_is_refused_and_nothing_is_placed() -> Tried<()> {
    let stock = stocked()?;
    let target = stock.largest()?;
    let address = address_of(&stock, &target);
    let mut bytes = stock.depot.bytes(target.name)?;
    if let Some(byte) = bytes.last_mut() {
        *byte ^= 1;
    }
    let server = Meddled::over(&stock.depot, move |asked| {
        (asked.address == address).then(|| Ok(replied(Served::Whole, bytes.clone())))
    });
    let refused = stock.fetch(&server);
    assert_eq!(refused, Err(Unfetched::Marred { file: target.name.to_owned(), how: Marred::Mismatched }));
    assert_eq!(
        refused.map_err(|error| error.to_string()),
        Err(format!(
            "`{}` did not arrive as it was published, and nothing was put in place: try again, or copy the folder from \
             the sift home of a machine that has it to the same place here",
            target.name
        ))
    );
    assert_eq!(listed_in(&stock, &stock.packages)?, [".staging"]);
    assert_eq!(stock.leftovers(&target)?, Vec::<String>::new());
    Ok(())
}

#[test]
fn a_connection_cut_inside_a_file_goes_on_from_that_byte_and_the_package_is_whole() -> Tried<()> {
    let stock = stocked()?;
    let target = stock.largest()?;
    let address = address_of(&stock, &target);
    let held = target.length / 2;
    let front = stock.depot.bytes(target.name)?.into_iter().take(usize::try_from(held)?).collect::<Vec<_>>();
    let cut = Meddled::over(&stock.depot, move |asked| {
        (asked.address == address).then(|| Ok(broken_after(front.clone(), io::ErrorKind::ConnectionReset, "reset")))
    });
    let refused = Unfetched::Marred {
        file: target.name.to_owned(),
        how: Marred::Cut { held, length: target.length, cause: "reset".to_owned() },
    };
    assert_eq!(stock.fetch(&cut), Err(refused));
    assert_eq!(stock.files.length(&stock.stage().join(format!("{}.part0", target.name)))?, held);
    let next = Meddled::over(&stock.depot, |_| None);
    assert_eq!(stock.fetch(&next), Ok(stock.place()));
    assert_eq!(next.heard(), asks_from(&stock, &target, held));
    assert_eq!(listed_in(&stock, &stock.place())?, stock.top());
    assert!(opens_at(&stock, &stock.files, &stock.place()));
    Ok(())
}

#[test]
fn a_folder_at_the_place_that_does_not_open_is_replaced_by_the_fetched_package() -> Tried<()> {
    let stock = stocked()?;
    stock.files.write(&stock.place().join("junk"), b"junk")?;
    assert_eq!(stock.fetch(&stock.depot), Ok(stock.place()));
    assert_eq!(listed_in(&stock, &stock.place())?, stock.top());
    Ok(())
}

#[test]
fn files_that_match_their_pins_but_make_another_package_are_refused_as_a_whole() -> Tried<()> {
    let stock = stocked()?;
    let mut entry = stock.entry();
    entry.hash = "0000000000000000000000000000000000000000000000000000000000000000";
    let fetching = stock.fetching_over(&stock.depot, &stock.files);
    assert_eq!(
        fetched(&fetching, &entry, &mut Silent),
        Err(Unfetched::Marred { file: "tiny".to_owned(), how: Marred::Mismatched })
    );
    assert_eq!(listed_in(&stock, &stock.packages)?, [".staging"]);
    Ok(())
}

#[test]
fn too_little_free_space_is_told_before_the_first_byte() -> Tried<()> {
    let stock = stocked()?;
    let first = stock.entry().files.first().copied().ok_or("a package without files")?;
    let byte: Vec<u8> = stock.depot.bytes(first.name)?.into_iter().take(1).collect();
    stock.files.write(&stock.stage().join(format!("{}.part0", first.name)), &byte)?;
    let server = Meddled::over(&stock.depot, |_| None);
    let needed = stock.entry().files.iter().map(|pin| pin.length).sum::<u64>() - 1 + first.length;
    let little = Barred { inner: &stock.files, shut: PathBuf::new(), free: needed - 1 };
    assert_eq!(
        fetched(&stock.fetching_over(&server, &little), &stock.entry(), &mut Silent),
        Err(Unfetched::Cramped { folder: stock.staging.clone(), needed, free: needed - 1 })
    );
    assert_eq!(server.heard(), Vec::<String>::new());
    let enough = Barred { inner: &stock.files, shut: PathBuf::new(), free: needed };
    assert_eq!(fetched(&stock.fetching_over(&server, &enough), &stock.entry(), &mut Silent), Ok(stock.place()));
    Ok(())
}

#[test]
fn a_second_fetch_of_the_same_package_is_busy_until_the_first_lets_go() -> Tried<()> {
    let stock = stocked()?;
    let lock = stock.staging.join(format!("{}.lock", stock.entry().hash));
    let server = Meddled::over(&stock.depot, |_| None);
    let held = Lock::file(&lock)?;
    assert_eq!(stock.fetch(&server), Err(Unfetched::Busy { label: "tiny".to_owned() }));
    assert_eq!(server.heard(), Vec::<String>::new());
    drop(held);
    assert_eq!(stock.fetch(&server), Ok(stock.place()));
    Ok(())
}

#[test]
fn a_lock_that_cannot_be_made_is_reported_as_the_store_names_it() -> Tried<()> {
    let stock = stocked()?;
    stock.files.write(&stock.staging, b"a file where a folder belongs")?;
    let lock = stock.staging.join(format!("{}.lock", stock.entry().hash));
    let failure = Lock::file(&lock).err().ok_or("the lock was made")?;
    assert_eq!(stock.fetch(&stock.depot), Err(Unfetched::Stored(failure)));
    Ok(())
}

#[test]
fn a_staged_file_that_cannot_be_looked_at_stops_the_fetch_with_its_fault() -> Tried<()> {
    let stock = stocked()?;
    let first = largest_first(&stock).first().copied().ok_or("a package without files")?;
    let barred = stock.stage().join(first.name);
    let files = Barred { inner: &stock.files, shut: barred.clone(), free: u64::MAX };
    let server = Meddled::over(&stock.depot, |_| None);
    assert_eq!(
        fetched(&stock.fetching_over(&server, &files), &stock.entry(), &mut Silent),
        Err(Unfetched::Stored(Failure::Denied(barred)))
    );
    assert_eq!(server.heard(), Vec::<String>::new());
    Ok(())
}

#[test]
fn a_published_package_that_this_sift_cannot_open_is_told_with_its_reason_and_not_fetched_again() -> Tried<()> {
    let mut stock = stocked()?;
    std::fs::write(stock.source.join("tokenizer.json"), "{}")?;
    stock.depot = Depot::stocked(&stock.source, NAME, ModelKind::Embedding)?;
    let unfit = Tokens::load(b"{}", 512).err().ok_or("a tokenizer that is none")?;
    let told = format!(
        "`tiny` arrived as it was published, but this version of sift cannot open it: update sift, which goes on from \
         what came (the reason: {unfit})"
    );
    assert_eq!(stock.fetch(&stock.depot).map_err(|unfetched| unfetched.to_string()), Err(told.clone()));
    let asked = stock.depot.asked().len();
    assert_eq!(asked, stock.entry().files.len());
    assert_eq!(stock.fetch(&stock.depot).map_err(|unfetched| unfetched.to_string()), Err(told));
    assert_eq!((stock.depot.asked().len(), stock.place().try_exists()?), (asked, false));
    Ok(())
}
