use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use sift_core::time::Deadline;
use sift_fetch::abreast::FILES_AT_ONCE;
use sift_fetch::fetch::STAGING;
use sift_fetch::libraries::{RouteLibraries, sweep};
use sift_fetch::named::{Bringing, ShelvedLoad, shelved};
use sift_fetch::progress::Silent;
use sift_fetch::transport::{Arrival, Download, Transport, Unreached};
use sift_fetch::unfetched::Unfetched;
use sift_model::libraries::ModelRoute;
use sift_model::package::Trust;
use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_store::lock::Lock;

use crate::checking::Veiled;
use crate::fetching::Barred;
use crate::supply::{ENGINE, Supplied, Wheelhouse, listed_under, supplied};
use crate::support::{CHECKING, PATIENCE, Tried};

struct Line {
    house: Arc<Wheelhouse>,
}

impl Transport for Line {
    fn ask(&self, asked: &Download<'_>) -> Result<Arrival, Unreached> {
        self.house.ask(asked)
    }
}

const RTX_OLD: &str = "rtx-1111111111111111111111111111111111111111111111111111111111111111";
const RTX_NEW: &str = "rtx-0000000000000000000000000000000000000000000000000000000000000000";
const TENSORRT_OLD: &str = "tensorrt-1111111111111111111111111111111111111111111111111111111111111111";
const TENSORRT_NEW: &str = "tensorrt-0000000000000000000000000000000000000000000000000000000000000000";

fn through<T>(supplied: &Supplied, act: impl FnOnce(&Bringing<'_>) -> T) -> T {
    let dial =
        || -> Result<Box<dyn Transport>, Unfetched> { Ok(Box::new(Line { house: Arc::clone(&supplied.house) })) };
    act(&Bringing {
        files: &supplied.files,
        clock: supplied.clock.as_ref(),
        dial: &dial,
        patience: PATIENCE,
        checking: CHECKING,
        at_once: FILES_AT_ONCE,
    })
}

fn lies(supplied: &Supplied, trust: Trust<'_>) -> Result<bool, Unfetched> {
    lies_in(&supplied.files, supplied, trust)
}

fn lies_in(files: &dyn Files, supplied: &Supplied, trust: Trust<'_>) -> Result<bool, Unfetched> {
    let libraries = RouteLibraries::new(ModelRoute::Rtx, &supplied.needed);
    let deadline = Deadline::within(supplied.clock.as_ref(), CHECKING);
    libraries.lies(files, &supplied.runtimes(), trust, deadline)
}

#[test]
fn a_routes_libraries_lie_here_by_their_names_and_lengths_and_on_request_by_their_contents() -> Tried<()> {
    let supplied = supplied()?;
    assert_eq!([lies(&supplied, Trust::Name)?, lies(&supplied, Trust::Contents)?], [false, false]);
    let place = through(&supplied, |bringing| {
        let libraries = RouteLibraries::new(ModelRoute::Rtx, &supplied.needed);
        shelved(bringing, &[ShelvedLoad { shelf: &supplied.runtimes(), load: &libraries }], &mut Silent)
    });
    let place = place.into_iter().next().ok_or("one outcome")??;
    assert_eq!([lies(&supplied, Trust::Name)?, lies(&supplied, Trust::Contents)?], [true, true]);
    let mut altered = fs::read(place.join(ENGINE))?;
    altered.reverse();
    fs::write(place.join(ENGINE), &altered)?;
    assert_eq!([lies(&supplied, Trust::Name)?, lies(&supplied, Trust::Contents)?], [true, false]);
    fs::write(place.join(ENGINE), b"short")?;
    assert!(!lies(&supplied, Trust::Name)?);
    Ok(())
}

fn lay(shelf: &Path, name: &str) -> Tried<()> {
    fs::create_dir_all(shelf.join(name).join("licences"))?;
    Ok(fs::write(shelf.join(name).join("licences").join("a.txt"), name)?)
}

#[test]
fn a_sweep_erases_the_folders_no_route_uses_and_leaves_one_that_another_setup_is_fetching() -> Tried<()> {
    let supplied = supplied()?;
    let shelf = supplied.runtimes();
    let staging = shelf.join(STAGING);
    for name in [RTX_NEW, RTX_OLD, TENSORRT_NEW] {
        lay(&shelf, name)?;
        lay(&staging, name)?;
    }
    let held = Lock::file(&staging.join(format!("{RTX_OLD}.lock")))?;
    let kept = [RTX_NEW, TENSORRT_NEW].map(str::to_owned);
    sweep(&supplied.files, &shelf, &kept)?;
    let text = |name: &str| format!("{name}/licences/a.txt");
    assert_eq!(supplied.placed()?, [text(RTX_NEW), text(TENSORRT_NEW)]);
    let fetching = [text(RTX_NEW), format!("{RTX_OLD}.lock"), text(RTX_OLD), text(TENSORRT_NEW)];
    assert_eq!(listed_under(&staging)?, fetching);
    drop(held);
    sweep(&supplied.files, &shelf, &kept)?;
    assert_eq!(listed_under(&staging)?, [text(RTX_NEW), format!("{RTX_OLD}.lock"), text(TENSORRT_NEW)]);
    Ok(())
}

#[test]
fn a_sweep_leaves_a_file_that_is_not_its_own_and_goes_on_past_what_it_cannot_erase() -> Tried<()> {
    let supplied = supplied()?;
    let shelf = supplied.runtimes();
    for name in [RTX_OLD, TENSORRT_OLD, TENSORRT_NEW] {
        lay(&shelf, name)?;
    }
    fs::write(shelf.join("desktop.ini"), "a note of the system")?;
    lay(&shelf, "cpu-backup")?;
    let shut = shelf.join(RTX_OLD);
    let barred = Barred { inner: &supplied.files, shut: shut.clone(), free: 0 };
    let kept = [TENSORRT_NEW.to_owned()];
    assert_eq!(sweep(&barred, &shelf, &kept), Err(Unfetched::Stored(Failure::Denied(shut))));
    let text = |name: &str| format!("{name}/licences/a.txt");
    assert_eq!(supplied.placed()?, [text("cpu-backup"), "desktop.ini".to_owned(), text(RTX_OLD), text(TENSORRT_NEW)]);
    sweep(&supplied.files, &shelf, &kept)?;
    assert_eq!(supplied.placed()?, [text("cpu-backup"), "desktop.ini".to_owned(), text(TENSORRT_NEW)]);
    Ok(())
}

#[test]
fn a_folder_that_cannot_be_looked_at_is_told_and_not_taken_for_a_missing_one() -> Tried<()> {
    let supplied = supplied()?;
    let place = supplied.fetch()?;
    let failure = Failure::Refused { path: place.clone(), reason: "no right to look".to_owned() };
    let refused = Err(Unfetched::Stored(failure.clone()));
    let veiled = Veiled { inner: &supplied.files, under: place, failure, first: AtomicBool::new(true) };
    assert_eq!(lies_in(&veiled, &supplied, Trust::Name), refused);
    assert_eq!(lies_in(&veiled, &supplied, Trust::Name), Ok(true));
    Ok(())
}

#[test]
fn a_sweep_that_cannot_lock_an_arriving_folder_says_so_and_leaves_it() -> Tried<()> {
    let supplied = supplied()?;
    let staging = supplied.runtimes().join(STAGING);
    lay(&staging, RTX_OLD)?;
    fs::create_dir(staging.join(format!("{RTX_OLD}.lock")))?;
    let refused = sweep(&supplied.files, &supplied.runtimes(), &[]);
    assert!(matches!(refused, Err(Unfetched::Stored(_))), "{refused:?}");
    assert_eq!(listed_under(&staging)?, [format!("{RTX_OLD}/licences/a.txt")]);
    Ok(())
}

#[test]
fn a_sweep_of_a_home_without_libraries_finds_nothing_to_do() -> Tried<()> {
    let supplied = supplied()?;
    sweep(&supplied.files, &supplied.runtimes(), &[])?;
    assert!(!supplied.runtimes().try_exists()?);
    Ok(())
}
