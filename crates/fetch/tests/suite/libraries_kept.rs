use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Duration;

use sift_core::time::{Clock, Deadline, Moment};
use sift_fetch::fetch::STAGING;
use sift_fetch::libraries::{RouteLibraries, sweep};
use sift_fetch::named::{Bringing, licence, shelved};
use sift_fetch::progress::Silent;
use sift_fetch::transport::{Arrival, Download, Transport, Unreached};
use sift_fetch::unfetched::{Marred, Unfetched};
use sift_model::libraries::{ModelRoute, folder};
use sift_model::package::Trust;
use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_store::lock::Lock;

use crate::checking::Veiled;
use crate::supply::{ENGINE, LICENCE, Manner, Supplied, Wheelhouse, listed_under, supplied};
use crate::support::{CHECKING, PATIENCE, Tried};

const TEXT: &str = "You may use the engine.";

struct Line {
    house: Arc<Wheelhouse>,
}

impl Transport for Line {
    fn ask(&self, asked: &Download<'_>) -> Result<Arrival, Unreached> {
        self.house.ask(asked)
    }
}

struct Probing<'a> {
    inner: &'a dyn Clock,
    placed: PathBuf,
    lock: PathBuf,
    held: AtomicU32,
    free: AtomicU32,
}

impl Clock for Probing<'_> {
    fn now(&self) -> Moment {
        if self.placed.exists() {
            let count = if Lock::file(&self.lock).is_ok() { &self.free } else { &self.held };
            count.fetch_add(1, Ordering::SeqCst);
        }
        self.inner.now()
    }

    fn rest(&self, span: Duration) {
        self.inner.rest(span);
    }
}

fn through<T>(supplied: &Supplied, act: impl FnOnce(&Bringing<'_>) -> T) -> T {
    through_by(supplied, supplied.clock.as_ref(), act)
}

fn through_by<T>(supplied: &Supplied, clock: &dyn Clock, act: impl FnOnce(&Bringing<'_>) -> T) -> T {
    let dial =
        || -> Result<Box<dyn Transport>, Unfetched> { Ok(Box::new(Line { house: Arc::clone(&supplied.house) })) };
    act(&Bringing {
        files: &supplied.files,
        clock,
        shelf: &supplied.runtimes(),
        dial: &dial,
        patience: PATIENCE,
        checking: CHECKING,
    })
}

fn lies(supplied: &Supplied, trust: Trust) -> Result<bool, Unfetched> {
    lies_in(&supplied.files, supplied, trust)
}

fn lies_in(files: &dyn Files, supplied: &Supplied, trust: Trust) -> Result<bool, Unfetched> {
    let libraries = RouteLibraries::new(ModelRoute::Rtx, &supplied.needed);
    let deadline = Deadline::within(supplied.clock.as_ref(), CHECKING);
    libraries.lies(files, &supplied.runtimes(), trust, deadline)
}

#[test]
fn a_routes_libraries_lie_here_by_their_names_and_lengths_and_on_request_by_their_contents() -> Tried<()> {
    let supplied = supplied()?;
    assert_eq!([lies(&supplied, Trust::Name)?, lies(&supplied, Trust::Contents)?], [false, false]);
    let place = through(&supplied, |bringing| {
        shelved(bringing, &RouteLibraries::new(ModelRoute::Rtx, &supplied.needed), &mut Silent)
    })?;
    assert_eq!([lies(&supplied, Trust::Name)?, lies(&supplied, Trust::Contents)?], [true, true]);
    let mut altered = fs::read(place.join(ENGINE))?;
    altered.reverse();
    fs::write(place.join(ENGINE), &altered)?;
    assert_eq!([lies(&supplied, Trust::Name)?, lies(&supplied, Trust::Contents)?], [true, false]);
    fs::write(place.join(ENGINE), b"short")?;
    assert!(!lies(&supplied, Trust::Name)?);
    Ok(())
}

#[test]
fn one_licence_is_read_from_its_archive_alone_and_leaves_nothing_behind() -> Tried<()> {
    let supplied = supplied()?;
    let text = *supplied.needed.iter().find(|needed| needed.library.name == LICENCE).ok_or("a licence")?;
    let read = || through(&supplied, |bringing| licence(bringing, ModelRoute::Rtx, text, &mut Silent));
    assert_eq!((read()?, supplied.house.asked()), (TEXT.to_owned(), vec![supplied.span(LICENCE, 0)?]));
    assert_eq!(supplied.placed()?, Vec::<String>::new());
    supplied.house.turn(Manner::CutAfter(3));
    assert!(matches!(read(), Err(Unfetched::Marred { how: Marred::Cut { held: 3, .. }, .. })));
    Ok(())
}

#[test]
fn a_licence_that_another_setup_reads_is_neither_read_nor_erased_meanwhile() -> Tried<()> {
    let supplied = supplied()?;
    let text = *supplied.needed.iter().find(|needed| needed.library.name == LICENCE).ok_or("a licence")?;
    let alone = [text];
    let name = folder(ModelRoute::Rtx, &alone);
    let lock = supplied.runtimes().join(STAGING).join(format!("{name}.lock"));
    through(&supplied, |bringing| shelved(bringing, &RouteLibraries::new(ModelRoute::Rtx, &alone), &mut Silent))?;
    let lies = [format!("{name}/{LICENCE}")];
    let held = Lock::file(&lock)?;
    let read = || through(&supplied, |bringing| licence(bringing, ModelRoute::Rtx, text, &mut Silent));
    assert_eq!((read(), supplied.placed()?), (Err(Unfetched::Busy { label: "rtx".to_owned() }), lies.to_vec()));
    drop(held);
    assert_eq!((read()?, supplied.placed()?), (TEXT.to_owned(), Vec::new()));
    let probing = Probing {
        inner: supplied.clock.as_ref(),
        placed: supplied.runtimes().join(&name),
        lock,
        held: AtomicU32::new(0),
        free: AtomicU32::new(0),
    };
    let told = through_by(&supplied, &probing, |bringing| licence(bringing, ModelRoute::Rtx, text, &mut Silent))?;
    assert_eq!((told.as_str(), probing.free.into_inner()), (TEXT, 0));
    assert_ne!(probing.held.into_inner(), 0);
    Ok(())
}

#[test]
fn the_licences_of_a_route_arrive_before_its_libraries() -> Tried<()> {
    let mut supplied = supplied()?;
    supplied.needed.reverse();
    assert_eq!(supplied.needed.first().map(|needed| needed.library.name), Some(ENGINE));
    supplied.fetch()?;
    assert_eq!(supplied.house.asked(), [supplied.span(LICENCE, 0)?, supplied.span(ENGINE, 0)?]);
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
    for name in ["rtx-new", "rtx-old", "tensorrt-new"] {
        lay(&shelf, name)?;
        lay(&staging, name)?;
    }
    let held = Lock::file(&staging.join("rtx-old.lock"))?;
    let kept = ["rtx-new", "tensorrt-new"].map(str::to_owned);
    sweep(&supplied.files, &shelf, &kept)?;
    let text = |name: &str| format!("{name}/licences/a.txt");
    assert_eq!(supplied.placed()?, [text("rtx-new"), text("tensorrt-new")]);
    let fetching = [text("rtx-new"), "rtx-old.lock".to_owned(), text("rtx-old"), text("tensorrt-new")];
    assert_eq!(listed_under(&staging)?, fetching);
    drop(held);
    sweep(&supplied.files, &shelf, &kept)?;
    assert_eq!(listed_under(&staging)?, [text("rtx-new"), "rtx-old.lock".to_owned(), text("tensorrt-new")]);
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
    lay(&staging, "rtx-old")?;
    fs::create_dir(staging.join("rtx-old.lock"))?;
    let refused = sweep(&supplied.files, &supplied.runtimes(), &[]);
    assert!(matches!(refused, Err(Unfetched::Stored(_))), "{refused:?}");
    assert_eq!(listed_under(&staging)?, ["rtx-old/licences/a.txt"]);
    Ok(())
}

#[test]
fn a_sweep_of_a_home_without_libraries_finds_nothing_to_do() -> Tried<()> {
    let supplied = supplied()?;
    sweep(&supplied.files, &supplied.runtimes(), &[])?;
    assert!(!supplied.runtimes().try_exists()?);
    Ok(())
}
