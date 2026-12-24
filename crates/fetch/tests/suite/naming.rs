use std::cell::Cell;
use std::io::{self, Write};
use std::path::PathBuf;

use sift_fetch::abreast::FILES_AT_ONCE;
use sift_fetch::named::{Bringing, CHECK_PATIENCE, STALL_PATIENCE, Wish, announce, brought};
use sift_fetch::progress::Silent;
use sift_fetch::transport::Transport;
use sift_fetch::unfetched::Unfetched;
use sift_model::formula::Purpose;
use sift_model::unfit::Unfit;
use sift_store::failure::Failure;
use sift_testkit::depot::Depot;

use crate::support::{NAME, Stocked, Tried, stocked};

struct Brought {
    outcome: Result<PathBuf, Unfetched>,
    dialled: usize,
}

fn bring(stock: &Stocked, name: &str, listed: Purpose, wanted: Option<Purpose>) -> Brought {
    let mut entry = stock.entry();
    entry.kind = listed;
    let dialled = Cell::new(0_usize);
    let dial = || -> Result<Box<dyn Transport>, Unfetched> {
        dialled.set(dialled.get().saturating_add(1));
        let depot = Depot::stocked(&stock.source, NAME, Purpose::Embedding);
        let depot = depot.map_err(|error| Unfetched::Rootless(error.to_string()))?;
        Ok(Box::new(depot))
    };
    let bringing = Bringing {
        files: &stock.files,
        clock: stock.clock.as_ref(),
        dial: &dial,
        patience: STALL_PATIENCE,
        checking: CHECK_PATIENCE,
        at_once: FILES_AT_ONCE,
    };
    let entries = [entry];
    let outcome =
        brought(&bringing, &Wish { entries: &entries, name, kind: wanted, shelf: &stock.packages }, &mut Silent);
    Brought { outcome, dialled: dialled.get() }
}

#[test]
fn a_name_without_a_kind_finds_a_ranking_package() -> Tried<()> {
    let stock = stocked()?;
    let got = bring(&stock, NAME, Purpose::Ranking, None);
    assert_eq!((got.outcome, got.dialled), (Ok(stock.place()), 1));
    Ok(())
}

#[test]
fn a_name_of_the_wrong_kind_is_refused_before_anything_is_dialled() -> Tried<()> {
    let stock = stocked()?;
    let got = bring(&stock, NAME, Purpose::Embedding, Some(Purpose::Ranking));
    let wrong = Unfit::WrongKind { name: NAME.to_owned(), wanted: "ranking", found: "embedding" };
    assert_eq!((got.outcome, got.dialled), (Err(Unfetched::Unfit(wrong)), 0));
    Ok(())
}

#[test]
fn an_unknown_name_is_refused_with_the_names_that_are_provided() -> Tried<()> {
    let stock = stocked()?;
    let got = bring(&stock, "huge", Purpose::Embedding, None);
    let unlisted = Unfit::Unlisted {
        name: "huge".to_owned(),
        kind: "embedding",
        known: "the embedding package is `tiny`".to_owned(),
    };
    assert_eq!(
        got.outcome.as_ref().map_err(ToString::to_string),
        Err("sift provides no embedding package named `huge`: the embedding package is `tiny`".to_owned())
    );
    assert_eq!((got.outcome, got.dialled), (Err(Unfetched::Unfit(unlisted)), 0));
    Ok(())
}

struct Shut;

impl Write for Shut {
    fn write(&mut self, _bytes: &[u8]) -> io::Result<usize> {
        Err(io::Error::other("the pipe is shut"))
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn announced(stock: &Stocked, out: &mut dyn Write) -> Result<(), Unfetched> {
    let entries = [stock.entry()];
    let source = stock.source.clone();
    let dial = move || -> Result<Box<dyn Transport>, Unfetched> {
        let depot = Depot::stocked(&source, NAME, Purpose::Embedding);
        let depot = depot.map_err(|error| Unfetched::Rootless(error.to_string()))?;
        Ok(Box::new(depot))
    };
    let bringing = Bringing {
        files: &stock.files,
        clock: stock.clock.as_ref(),
        dial: &dial,
        patience: STALL_PATIENCE,
        checking: CHECK_PATIENCE,
        at_once: FILES_AT_ONCE,
    };
    announce(&bringing, &Wish { entries: &entries, name: NAME, kind: None, shelf: &stock.packages }, &mut Silent, out)
}

#[test]
fn the_placed_folder_is_announced_on_one_line() -> Tried<()> {
    let stock = stocked()?;
    let mut said = Vec::new();
    assert_eq!(announced(&stock, &mut said), Ok(()));
    assert_eq!(String::from_utf8(said)?, format!("{}\n", stock.place().display()));
    Ok(())
}

#[test]
fn a_writer_that_fails_is_reported_with_the_folder() -> Tried<()> {
    let stock = stocked()?;
    let unsaid = Failure::Refused { path: stock.place(), reason: "the pipe is shut".to_owned() };
    assert_eq!(announced(&stock, &mut Shut), Err(Unfetched::Stored(unsaid)));
    Ok(())
}

#[test]
fn a_dial_that_fails_is_passed_on() -> Tried<()> {
    let stock = stocked()?;
    let entries = [stock.entry()];
    let dial = || -> Result<Box<dyn Transport>, Unfetched> { Err(Unfetched::Rootless("no roots".to_owned())) };
    let bringing = Bringing {
        files: &stock.files,
        clock: stock.clock.as_ref(),
        dial: &dial,
        patience: STALL_PATIENCE,
        checking: CHECK_PATIENCE,
        at_once: FILES_AT_ONCE,
    };
    let wish = Wish { entries: &entries, name: NAME, kind: None, shelf: &stock.packages };
    assert_eq!(brought(&bringing, &wish, &mut Silent), Err(Unfetched::Rootless("no roots".to_owned())));
    Ok(())
}
