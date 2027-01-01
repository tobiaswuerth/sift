use std::cell::Cell;
use std::path::{Path, PathBuf};

use sift_fetch::abreast::FILES_AT_ONCE;
use sift_fetch::named::{Bringing, CHECK_PATIENCE, STALL_PATIENCE, Wish, brought};
use sift_fetch::progress::Silent;
use sift_fetch::transport::Transport;
use sift_fetch::unfetched::Unfetched;
use sift_model::offered::ModelKind;
use sift_model::unfit::Unfit;
use sift_store::files::Files;
use sift_testkit::depot::Depot;
use sift_testkit::reading_models::{describer_stub, layout_stub, lines_stub, reader_stub};

use crate::support::{NAME, Stocked, Tried, stocked};

struct Brought {
    outcome: Result<PathBuf, Unfetched>,
    dialled: usize,
}

fn bring(stock: &Stocked, name: &str, listed: ModelKind, wanted: ModelKind) -> Brought {
    let mut entry = stock.entry();
    entry.kind = listed;
    let dialled = Cell::new(0_usize);
    let dial = || -> Result<Box<dyn Transport>, Unfetched> {
        dialled.set(dialled.get().saturating_add(1));
        let depot = Depot::stocked(&stock.source, NAME, ModelKind::Embedding);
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
fn a_name_of_the_wanted_kind_is_fetched_and_its_folder_told() -> Tried<()> {
    let stock = stocked()?;
    let got = bring(&stock, NAME, ModelKind::Ranking, ModelKind::Ranking);
    assert_eq!((got.outcome, got.dialled), (Ok(stock.place()), 1));
    Ok(())
}

#[test]
fn a_name_of_the_wrong_kind_is_refused_before_anything_is_dialled() -> Tried<()> {
    let stock = stocked()?;
    let got = bring(&stock, NAME, ModelKind::Embedding, ModelKind::Ranking);
    let wrong = Unfit::WrongKind { name: NAME.to_owned(), wanted: "ranking", found: "embedding" };
    assert_eq!((got.outcome, got.dialled), (Err(Unfetched::Unfit(wrong)), 0));
    Ok(())
}

#[test]
fn an_unknown_name_is_refused_with_the_names_that_are_provided() -> Tried<()> {
    let stock = stocked()?;
    let got = bring(&stock, "huge", ModelKind::Embedding, ModelKind::Embedding);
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
    let wish = Wish { entries: &entries, name: NAME, kind: ModelKind::Embedding, shelf: &stock.packages };
    assert_eq!(brought(&bringing, &wish, &mut Silent), Err(Unfetched::Rootless("no roots".to_owned())));
    Ok(())
}

type Stub = fn(&dyn Files, &Path, &str) -> Tried<PathBuf>;

fn assert_fetched_by_name_and_refused_when_changed(kind: ModelKind, stub: Stub) -> Tried<()> {
    let mut stock = stocked()?;
    stock.source = stub(&stock.files, &stock.home.path().join("read"), "one")?;
    stock.depot = Depot::stocked(&stock.source, NAME, kind)?;
    let got = bring(&stock, NAME, kind, kind);
    assert_eq!((got.outcome, got.dialled), (Ok(stock.place()), 1), "{kind:?}");
    let again = bring(&stock, NAME, kind, kind);
    assert_eq!((again.outcome, again.dialled), (Ok(stock.place()), 0), "{kind:?}");
    std::fs::remove_dir_all(stock.place())?;
    let told = stock.entry().files.first().ok_or("a file")?.name;
    let bytes = std::fs::read(stock.source.join(told))?;
    std::fs::write(stock.source.join(told), [bytes.as_slice(), b" "].concat())?;
    let changed = bring(&stock, NAME, kind, kind);
    assert!(matches!(changed.outcome, Err(Unfetched::Marred { .. })), "{kind:?}: {:?}", changed.outcome);
    assert!(!stock.place().try_exists()?, "{kind:?}");
    Ok(())
}

#[test]
fn the_reader_of_a_reading_model_is_fetched_by_its_name_and_not_placed_when_changed_on_the_way() -> Tried<()> {
    assert_fetched_by_name_and_refused_when_changed(ModelKind::Reading, reader_stub)
}

#[test]
fn the_layout_of_a_reading_model_is_fetched_by_its_name_and_not_placed_when_changed_on_the_way() -> Tried<()> {
    assert_fetched_by_name_and_refused_when_changed(ModelKind::Layout, layout_stub)
}

#[test]
fn the_lines_of_a_reading_model_are_fetched_by_their_name_and_not_placed_when_changed_on_the_way() -> Tried<()> {
    assert_fetched_by_name_and_refused_when_changed(ModelKind::Lines, lines_stub)
}

#[test]
fn the_describer_of_a_reading_model_is_fetched_by_its_name_and_not_placed_when_changed_on_the_way() -> Tried<()> {
    assert_fetched_by_name_and_refused_when_changed(ModelKind::Describing, describer_stub)
}
