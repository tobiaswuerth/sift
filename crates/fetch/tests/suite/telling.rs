use std::io;
use std::io::Read;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sift_core::num::far;
use sift_fetch::abreast::{LoadOrder, abreast};
use sift_fetch::progress::{Arrived, Onlooker, Silent, TOLD_EVERY};
use sift_fetch::transport::{Arrival, Download, Served, Transport, Unreached};
use sift_fetch::unfetched::{Marred, Unfetched};
use sift_model::offered::ModelKind;
use sift_testkit::clock::Still;
use sift_testkit::depot::Depot;

use crate::support::{NAME, Stocked, Tried, fetched, stocked};

const PIECE: usize = 50_000;
const BRISK: Duration = Duration::from_millis(400);

struct Paced {
    left: usize,
    clock: Arc<Still>,
    step: Duration,
}

impl Read for Paced {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let count = self.left.min(PIECE).min(buf.len());
        if count > 0 {
            self.clock.advance(self.step);
        }
        buf.iter_mut().take(count).for_each(|byte| *byte = 7);
        self.left = self.left.saturating_sub(count);
        Ok(count)
    }
}

struct Trickle {
    clock: Arc<Still>,
    step: Duration,
}

impl Transport for Trickle {
    fn ask(&self, asked: &Download<'_>) -> Result<Arrival, Unreached> {
        let left = far(asked.length.saturating_sub(asked.from));
        let body = Paced { left, clock: Arc::clone(&self.clock), step: self.step };
        let answered = if asked.from == 0 { Served::Whole } else { Served::Part { from: asked.from } };
        Ok(Arrival { answered, body: Box::new(body) })
    }
}

#[derive(Default)]
struct Noted {
    steps: Vec<String>,
}

impl Onlooker for Noted {
    fn tell(&mut self, step: &Arrived<'_>) {
        let Arrived { load, held, length, rate, headway } = *step;
        self.steps.push(format!("{load} {held}/{length} at {rate} {headway:?}"));
    }
}

fn sevens(stock: &Stocked) -> Tried<Depot> {
    sevens_named(stock, "1", NAME)
}

fn sevens_named(stock: &Stocked, digit: &str, name: &str) -> Tried<Depot> {
    let folder = stock.home.path().join(digit.repeat(64));
    std::fs::create_dir_all(&folder)?;
    std::fs::write(folder.join("recipe"), vec![7_u8; 100_000])?;
    std::fs::write(folder.join("weights"), vec![7_u8; 300_000])?;
    Ok(Depot::stocked(&folder, name, ModelKind::Embedding)?)
}

fn heard(stock: &Stocked, depot: &Depot, step: Duration) -> Vec<String> {
    let trickle = Trickle { clock: Arc::clone(&stock.clock), step };
    let mut noted = Noted::default();
    let outcome = fetched(&stock.fetching_over(&trickle, &stock.files), depot.entry(), &mut noted);
    assert_eq!(outcome, Err(Unfetched::Marred { file: "tiny".to_owned(), how: Marred::Mismatched }));
    noted.steps
}

#[test]
fn the_onlooker_hears_when_a_load_begins_at_most_once_a_second_and_when_it_ends() -> Tried<()> {
    assert_eq!(TOLD_EVERY, Duration::from_secs(1));
    let stock = stocked()?;
    let depot = sevens(&stock)?;
    assert_eq!(
        heard(&stock, &depot, BRISK),
        [
            "tiny 0/400000 at 0 Arriving",
            "tiny 150000/400000 at 125000 Arriving",
            "tiny 300000/400000 at 125000 Arriving",
            "tiny 400000/400000 at 125000 Stopped",
        ]
    );
    Ok(())
}

#[test]
fn a_piece_that_took_a_second_is_told_at_once() -> Tried<()> {
    let stock = stocked()?;
    let told = heard(&stock, &sevens(&stock)?, TOLD_EVERY);
    assert_eq!(told.get(1).map(String::as_str), Some("tiny 50000/400000 at 50000 Arriving"));
    assert_eq!(told.len(), 10, "{told:?}");
    Ok(())
}

#[test]
fn what_an_earlier_fetch_left_counts_as_held_but_not_for_the_speed() -> Tried<()> {
    let stock = stocked()?;
    let depot = sevens(&stock)?;
    let stage = stock.staging.join(depot.entry().hash);
    std::fs::create_dir_all(&stage)?;
    std::fs::write(stage.join("recipe"), vec![7_u8; 100_000])?;
    std::fs::write(stage.join("weights.part0"), vec![7_u8; 100_000])?;
    assert_eq!(
        heard(&stock, &depot, BRISK),
        [
            "tiny 0/400000 at 0 Arriving",
            "tiny 250000/400000 at 125000 Arriving",
            "tiny 400000/400000 at 125000 Stopped",
        ]
    );
    Ok(())
}

#[test]
fn a_silent_onlooker_changes_nothing_about_the_fetch() -> Tried<()> {
    let stock = stocked()?;
    let fetching = stock.fetching_over(&stock.depot, &stock.files);
    assert_eq!(fetched(&fetching, &stock.entry(), &mut Silent), Ok(stock.place()));
    Ok(())
}

#[test]
fn a_load_that_waited_for_its_turn_is_told_with_the_speed_since_its_first_file_began() -> Tried<()> {
    let stock = stocked()?;
    let (first, second) = (sevens_named(&stock, "1", "first")?, sevens_named(&stock, "2", "second")?);
    let trickle = Trickle { clock: Arc::clone(&stock.clock), step: BRISK };
    let fetching = stock.fetching_over(&trickle, &stock.files);
    let orders = [first.entry(), second.entry()].map(|load| LoadOrder { fetching, load });
    let mut noted = Noted::default();
    abreast(&orders, 1, &mut noted);
    let ends: Vec<&String> = noted.steps.iter().filter(|step| step.ends_with("Stopped")).collect();
    assert_eq!(ends, ["first 400000/400000 at 71428 Stopped", "second 400000/400000 at 100000 Stopped"]);
    Ok(())
}

struct Witness<'a> {
    place: &'a Path,
    seen: Vec<String>,
}

impl Onlooker for Witness<'_> {
    fn tell(&mut self, step: &Arrived<'_>) {
        self.seen.push(format!("{:?}, placed: {}", step.headway, self.place.is_dir()));
    }
}

#[test]
fn a_load_is_told_as_whole_once_it_lies_in_its_place() -> Tried<()> {
    let stock = stocked()?;
    let place = stock.place();
    let mut witness = Witness { place: &place, seen: Vec::new() };
    let fetching = stock.fetching_over(&stock.depot, &stock.files);
    assert_eq!(fetched(&fetching, &stock.entry(), &mut witness), Ok(stock.place()));
    assert_eq!(witness.seen, ["Arriving, placed: false", "Whole, placed: true"]);
    Ok(())
}
