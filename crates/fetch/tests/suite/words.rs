use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use sift_core::time::{Clock, Deadline};
use sift_fetch::fetch::{Load, WordsLoad};
use sift_fetch::progress::Silent;
use sift_fetch::transport::Served;
use sift_fetch::unfetched::{Marred, Unfetched};
use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_testkit::clock::Still;
use sift_testkit::memory::{Memory, fail_a_read};

use crate::support::{CHECKING, Meddled, Stocked, Tried, address_of, fetched, listed_in, replied, stocked};

const WORDS: [&str; 2] = ["package.json", "tokenizer.json"];

fn brought(stock: &Stocked, server: &Meddled<'_>) -> Result<PathBuf, Unfetched> {
    fetched(&stock.fetching_over(server, &stock.files), &WordsLoad::new(stock.depot.entry()), &mut Silent)
}

fn asks(stock: &Stocked) -> Vec<String> {
    let mut pins: Vec<_> = stock.depot.entry().words().collect();
    pins.sort_by_key(|pin| std::cmp::Reverse(pin.length));
    pins.into_iter().map(|pin| format!("{}@0", address_of(stock, pin))).collect()
}

#[test]
fn the_recipe_and_the_tokenizer_are_fetched_alone_and_fetching_again_asks_nothing() -> Tried<()> {
    let stock = stocked()?;
    let first = Meddled::over(&stock.depot, |_| None);
    assert_eq!(brought(&stock, &first), Ok(stock.place()));
    assert_eq!((first.heard(), listed_in(&stock, &stock.place())?), (asks(&stock), WORDS.map(str::to_owned).to_vec()));
    let again = Meddled::over(&stock.depot, |_| None);
    assert_eq!((brought(&stock, &again), again.heard()), (Ok(stock.place()), Vec::new()));
    Ok(())
}

#[test]
fn a_whole_package_that_is_here_holds_them_and_one_fetched_after_them_is_whole() -> Tried<()> {
    let stock = stocked()?;
    brought(&stock, &Meddled::over(&stock.depot, |_| None))?;
    assert_eq!(stock.fetch(&Meddled::over(&stock.depot, |_| None)), Ok(stock.place()));
    assert_eq!(listed_in(&stock, &stock.place())?, stock.top());
    let again = Meddled::over(&stock.depot, |_| None);
    assert_eq!((brought(&stock, &again), again.heard()), (Ok(stock.place()), Vec::new()));
    assert_eq!(listed_in(&stock, &stock.place())?, stock.top());
    Ok(())
}

#[test]
fn what_a_cut_fetch_of_the_whole_package_left_stays_apart_from_them() -> Tried<()> {
    let stock = stocked()?;
    let left = stock.stage().join("half.part0");
    fs::create_dir_all(stock.stage())?;
    fs::write(&left, "half a graph")?;
    brought(&stock, &Meddled::over(&stock.depot, |_| None))?;
    assert_eq!(listed_in(&stock, &stock.place())?, WORDS);
    assert_eq!(fs::read_to_string(&left)?, "half a graph");
    Ok(())
}

#[test]
fn a_tokenizer_that_was_altered_here_is_brought_anew_and_one_altered_on_the_way_is_refused() -> Tried<()> {
    let stock = stocked()?;
    brought(&stock, &Meddled::over(&stock.depot, |_| None))?;
    let tokenizer = stock.place().join("tokenizer.json");
    let sound = fs::read(&tokenizer)?;
    let mut altered = sound.clone();
    *altered.last_mut().ok_or("a tokenizer")? ^= 1;
    fs::write(&tokenizer, &altered)?;
    brought(&stock, &Meddled::over(&stock.depot, |_| None))?;
    assert_eq!(fs::read(&tokenizer)?, sound);
    fs::write(&tokenizer, "short")?;
    let address = asks(&stock).into_iter().find(|asked| asked.contains("tokenizer")).ok_or("its address")?;
    let server = Meddled::over(&stock.depot, move |asked| {
        address.starts_with(asked.address).then(|| Ok(replied(Served::Whole, altered.clone())))
    });
    let refused = Err(Unfetched::Marred { file: "tokenizer.json".to_owned(), how: Marred::Mismatched });
    assert_eq!((brought(&stock, &server), fs::read_to_string(&tokenizer)?), (refused, "short".to_owned()));
    Ok(())
}

#[test]
fn a_recipe_that_is_damaged_counts_as_not_there_and_one_that_may_not_be_read_as_a_fault() -> Tried<()> {
    let stock = stocked()?;
    let clock: Arc<dyn Clock> = Arc::<Still>::clone(&stock.clock);
    let deadline = Deadline::within(clock.as_ref(), CHECKING);
    let memory = Memory::from(clock);
    for pin in stock.depot.entry().words() {
        memory.write(&stock.place().join(pin.name), &stock.depot.bytes(pin.name)?)?;
    }
    let judged = || WordsLoad::new(stock.depot.entry()).whole(&memory, &stock.place(), deadline);
    assert_eq!(judged(), Ok(true));
    let recipe = stock.place().join("package.json");
    fail_a_read(&memory.faults, "package.json", Failure::Damaged(recipe.clone()));
    assert_eq!(judged(), Ok(false));
    fail_a_read(&memory.faults, "package.json", Failure::Denied(recipe.clone()));
    assert_eq!(judged(), Err(Unfetched::Stored(Failure::Denied(recipe))));
    Ok(())
}
