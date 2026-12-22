use std::io;
use std::io::Read;
use std::sync::Arc;
use std::time::Duration;

use sift_fetch::fetch::fetched;
use sift_fetch::progress::{Arrived, Onlooker, ProgressLines, Screen, Silent, TOLD_EVERY};
use sift_fetch::transport::{Arrival, Download, Served, Transport, Unreached};
use sift_fetch::unfetched::{Marred, Unfetched};
use sift_model::formula::Purpose;
use sift_testkit::clock::Still;
use sift_testkit::depot::Depot;

use crate::support::{NAME, Tried, stocked};

const PIECE: usize = 50_000;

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
}

impl Transport for Trickle {
    fn ask(&self, _asked: &Download<'_>) -> Result<Arrival, Unreached> {
        let step = Duration::from_millis(400);
        let body = Paced { left: 300_000, clock: Arc::clone(&self.clock), step };
        Ok(Arrival { answered: Served::Whole, body: Box::new(body) })
    }
}

#[derive(Default)]
struct Noted {
    steps: Vec<String>,
}

impl Onlooker for Noted {
    fn tell(&mut self, step: &Arrived<'_>) {
        let Arrived { file, held, length, rate, whole } = *step;
        self.steps.push(format!("{file} {held}/{length} at {rate}, whole {whole}"));
    }
}

#[test]
fn the_onlooker_hears_at_most_once_a_second_and_once_when_a_file_is_whole() -> Tried<()> {
    assert_eq!(TOLD_EVERY, Duration::from_secs(1));
    let stock = stocked()?;
    let folder = stock.home.path().join("1111111111111111111111111111111111111111111111111111111111111111");
    std::fs::create_dir_all(&folder)?;
    std::fs::write(folder.join("weights"), vec![7_u8; 300_000])?;
    let depot = Depot::stocked(&folder, NAME, Purpose::Embedding)?;
    let trickle = Trickle { clock: Arc::clone(&stock.clock) };
    let fetching = stock.fetching_over(&trickle, &stock.files);
    let mut noted = Noted::default();
    let outcome = fetched(&fetching, depot.entry(), &mut noted);
    assert_eq!(outcome, Err(Unfetched::Marred { file: "the package".to_owned(), how: Marred::Mismatched }));
    assert_eq!(
        noted.steps,
        [
            "weights 150000/300000 at 125000, whole false",
            "weights 300000/300000 at 125000, whole false",
            "weights 300000/300000 at 125000, whole true",
        ]
    );
    Ok(())
}

fn lines(screen: Screen) -> Tried<String> {
    let mut written = Vec::new();
    let mut shown = ProgressLines::new(&mut written, screen);
    let half = Arrived { file: "weights", held: 1_572_864, length: 3_145_728, rate: 262_144, whole: false };
    shown.tell(&half);
    shown.tell(&Arrived { held: 3_145_728, rate: 10_485_760, whole: true, ..half });
    Ok(String::from_utf8(written)?)
}

#[test]
fn a_terminal_keeps_one_line_and_ends_it_when_the_file_is_whole() -> Tried<()> {
    assert_eq!(lines(Screen::Terminal)?, "\rweights: 1.5 of 3.0 MiB, 0.2 MiB/s\rweights: 3.0 of 3.0 MiB, 10.0 MiB/s\n");
    Ok(())
}

#[test]
fn a_pipe_gets_a_line_for_each_step() -> Tried<()> {
    assert_eq!(lines(Screen::Pipe)?, "weights: 1.5 of 3.0 MiB, 0.2 MiB/s\nweights: 3.0 of 3.0 MiB, 10.0 MiB/s\n");
    Ok(())
}

#[test]
fn a_silent_onlooker_changes_nothing_about_the_fetch() -> Tried<()> {
    let stock = stocked()?;
    let fetching = stock.fetching_over(&stock.depot, &stock.files);
    assert_eq!(fetched(&fetching, &stock.entry(), &mut Silent), Ok(stock.place()));
    Ok(())
}
