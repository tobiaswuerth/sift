use std::io::{self, Read};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use sift_core::num::wide;
use sift_fetch::fetch::Fetching;
use sift_fetch::progress::Silent;
use sift_fetch::transport::{Arrival, Hurdle, Served, Unreached};
use sift_fetch::unfetched::{Marred, Unfetched};
use sift_model::offered::FilePin;
use sift_store::files::Files;
use sift_testkit::clock::Still;

use crate::support::{
    Meddled, PATIENCE, Stocked, Tried, address_of, asks_from, broken_after, fetched, largest_first, listed_in,
    opens_at, replied, stocked,
};

const ENDED_EARLY: &str = "the server ended its answer early";

struct Held {
    stock: Stocked,
    target: FilePin,
    bytes: u64,
}

fn half_held() -> Tried<Held> {
    let stock = stocked()?;
    let target = stock.largest()?;
    let address = address_of(&stock, &target);
    let bytes = target.length / 2;
    let front = stock.depot.bytes(target.name)?.into_iter().take(usize::try_from(bytes)?).collect::<Vec<_>>();
    let cut = Meddled::over(&stock.depot, move |asked| {
        (asked.address == address).then(|| Ok(broken_after(front.clone(), io::ErrorKind::TimedOut, "slow")))
    });
    let stalled = Unfetched::Marred { file: target.name.to_owned(), how: Marred::Stalled { patience: PATIENCE } };
    assert_eq!(stock.fetch(&cut), Err(stalled));
    Ok(Held { stock, target, bytes })
}

#[test]
fn a_server_that_stalls_is_given_up_and_the_next_call_goes_on() -> Tried<()> {
    let Held { stock, target, bytes } = half_held()?;
    let next = Meddled::over(&stock.depot, |_| None);
    assert_eq!(stock.fetch(&next), Ok(stock.place()));
    assert_eq!(next.heard(), asks_from(&stock, &target, bytes));
    assert!(opens_at(&stock, &stock.files, &stock.place()));
    Ok(())
}

#[test]
fn a_server_that_ignores_the_range_makes_the_file_start_over() -> Tried<()> {
    let Held { stock, target, bytes } = half_held()?;
    let address = address_of(&stock, &target);
    let whole = stock.depot.bytes(target.name)?;
    let server = Meddled::over(&stock.depot, move |asked| {
        (asked.address == address).then(|| Ok(replied(Served::Whole, whole.clone())))
    });
    assert_eq!(stock.fetch(&server), Ok(stock.place()));
    assert_eq!(server.heard(), asks_from(&stock, &target, bytes));
    assert_eq!(listed_in(&stock, &stock.place())?, stock.top());
    assert!(opens_at(&stock, &stock.files, &stock.place()));
    Ok(())
}

#[test]
fn an_answer_for_another_range_is_refused_and_the_bytes_held_stay() -> Tried<()> {
    let Held { stock, target, bytes } = half_held()?;
    let address = address_of(&stock, &target);
    let server = Meddled::over(&stock.depot, move |asked| {
        let from = asked.from.saturating_add(1);
        (asked.address == address).then(|| Ok(replied(Served::Part { from }, Vec::new())))
    });
    let refused = Unfetched::Refused { file: target.name.to_owned(), status: 206 };
    assert_eq!(stock.fetch(&server), Err(refused));
    assert_eq!(stock.files.length(&stock.stage().join(format!("{}.part0", target.name)))?, bytes);
    Ok(())
}

#[test]
fn a_server_that_sends_too_much_is_cut_off_and_nothing_of_the_file_is_kept() -> Tried<()> {
    let stock = stocked()?;
    let target = stock.largest()?;
    let address = address_of(&stock, &target);
    let mut bytes = stock.depot.bytes(target.name)?;
    bytes.push(0);
    let server = Meddled::over(&stock.depot, move |asked| {
        (asked.address == address).then(|| Ok(replied(Served::Whole, bytes.clone())))
    });
    let overlong = Unfetched::Marred { file: target.name.to_owned(), how: Marred::Overlong { length: target.length } };
    assert_eq!(stock.fetch(&server), Err(overlong));
    assert_eq!(stock.leftovers(&target)?, Vec::<String>::new());
    assert_eq!(listed_in(&stock, &stock.packages)?, [".staging"]);
    Ok(())
}

#[test]
fn an_answer_that_ends_early_keeps_the_bytes_and_names_the_end() -> Tried<()> {
    let stock = stocked()?;
    let target = stock.largest()?;
    let address = address_of(&stock, &target);
    let server = Meddled::over(&stock.depot, move |asked| {
        (asked.address == address).then(|| Ok(replied(Served::Whole, vec![7; 3])))
    });
    let early = Marred::Cut { held: 3, length: target.length, cause: "the server ended its answer early".to_owned() };
    let cut = Unfetched::Marred { file: target.name.to_owned(), how: early };
    assert_eq!(stock.fetch(&server), Err(cut));
    Ok(())
}

fn first_pin(stock: &Stocked) -> Tried<FilePin> {
    Ok(largest_first(stock).first().copied().ok_or("a package without files")?)
}

fn assert_astray(to: &'static str) -> Tried<()> {
    let stock = stocked()?;
    let first = first_pin(&stock)?;
    let server = Meddled::over(&stock.depot, move |_| Some(Ok(replied(Served::Moved(to.to_owned()), Vec::new()))));
    assert_eq!(stock.fetch(&server), Err(Unfetched::Astray { file: first.name.to_owned(), to: to.to_owned() }));
    assert_eq!(server.heard(), [format!("{}@0", address_of(&stock, &first))]);
    Ok(())
}

#[test]
fn a_redirect_to_an_unsecured_address_is_refused() -> Tried<()> {
    assert_astray("http://mirror.example.org/file")
}

#[test]
fn a_redirect_to_another_host_without_a_scheme_is_refused() -> Tried<()> {
    assert_astray("//mirror.example.org/file")
}

#[test]
fn a_redirect_to_a_secure_address_and_one_to_a_path_are_followed() -> Tried<()> {
    let stock = stocked()?;
    let first = first_pin(&stock)?;
    let bytes = stock.depot.bytes(first.name)?;
    let start = address_of(&stock, &first);
    let asked_first = start.clone();
    let server = Meddled::over(&stock.depot, move |asked| {
        let moved = |to: &str| Some(Ok(replied(Served::Moved(to.to_owned()), Vec::new())));
        match asked.address {
            address if address == asked_first => moved("https://mirror.example.org/one"),
            "https://mirror.example.org/one" => moved("/two"),
            "https://mirror.example.org/two" => Some(Ok(replied(Served::Whole, bytes.clone()))),
            _ => None,
        }
    });
    assert_eq!(stock.fetch(&server), Ok(stock.place()));
    let expected = [
        format!("{start}@0"),
        "https://mirror.example.org/one@0".to_owned(),
        "https://mirror.example.org/two@0".to_owned(),
    ];
    assert_eq!(server.heard().into_iter().take(3).collect::<Vec<_>>(), expected);
    Ok(())
}

fn hops(moves: usize) -> Tried<Vec<String>> {
    let stock = stocked()?;
    let first = first_pin(&stock)?;
    let bytes = stock.depot.bytes(first.name)?;
    let start = address_of(&stock, &first);
    let target = format!("https://huggingface.co/hop{moves}");
    let server = Meddled::over(&stock.depot, move |asked| {
        let hop = asked.address.strip_prefix("https://huggingface.co/hop").and_then(|hop| hop.parse::<usize>().ok());
        let next = if asked.address == start { Some(1) } else { hop.map(|hop| hop.saturating_add(1)) };
        if asked.address == target {
            return Some(Ok(replied(Served::Whole, bytes.clone())));
        }
        next.map(|next| Ok(replied(Served::Moved(format!("/hop{next}")), Vec::new())))
    });
    let outcome = stock.fetch(&server);
    let expected = if moves > 5 {
        Err(Unfetched::Astray { file: first.name.to_owned(), to: "https://huggingface.co/hop6".to_owned() })
    } else {
        Ok(stock.place())
    };
    assert_eq!(outcome, expected);
    Ok(server.heard().into_iter().filter(|asked| asked.contains("/hop")).collect())
}

#[test]
fn five_moves_are_followed() -> Tried<()> {
    let expected: Vec<String> = (1..=5).map(|hop| format!("https://huggingface.co/hop{hop}@0")).collect();
    assert_eq!(hops(5)?, expected);
    Ok(())
}

#[test]
fn more_than_five_moves_are_refused() -> Tried<()> {
    let expected: Vec<String> = (1..=5).map(|hop| format!("https://huggingface.co/hop{hop}@0")).collect();
    assert_eq!(hops(6)?, expected);
    Ok(())
}

#[test]
fn a_status_other_than_success_is_refused_with_the_status() -> Tried<()> {
    let stock = stocked()?;
    let first = first_pin(&stock)?;
    let server = Meddled::over(&stock.depot, |_| Some(Ok(replied(Served::Refused(503), Vec::new()))));
    let refused = Unfetched::Refused { file: first.name.to_owned(), status: 503 };
    assert_eq!(stock.fetch(&server), Err(refused));
    Ok(())
}

#[test]
fn an_unreachable_host_is_told_in_one_sentence_that_names_the_way_by_hand() -> Tried<()> {
    let stock = stocked()?;
    let server = Meddled::over(&stock.depot, |_| {
        Some(Err(Unreached {
            hurdle: Hurdle::Network,
            host: "models.example.org".to_owned(),
            cause: "no route".to_owned(),
        }))
    });
    let outcome = stock.fetch(&server);
    let unreached = Unfetched::Unreached { host: "models.example.org".to_owned(), cause: "no route".to_owned() };
    assert_eq!(outcome, Err(unreached));
    assert_eq!(
        outcome.map_err(|error| error.to_string()),
        Err("models.example.org could not be reached (no route): connect this machine to the network, or copy the \
             folder from the sift home of a machine that has it to the same place here"
            .to_owned())
    );
    Ok(())
}

#[test]
fn a_whole_answer_to_a_resume_keeps_the_bytes_held_and_passes_over_them() -> Tried<()> {
    let stock = stocked()?;
    let target = stock.largest()?;
    let address = address_of(&stock, &target);
    let bytes = stock.depot.bytes(target.name)?;
    let half = bytes.len() / 2;
    let part = stock.stage().join(format!("{}.part0", target.name));
    stock.files.write(&part, bytes.get(..half).ok_or("half a file")?)?;
    let page = Meddled::over(&stock.depot, {
        let address = address.clone();
        move |asked| (asked.address == address).then(|| Ok(replied(Served::Whole, b"an error page".to_vec())))
    });
    let early = Marred::Cut { held: wide(half), length: target.length, cause: ENDED_EARLY.to_owned() };
    assert_eq!(stock.fetch(&page), Err(Unfetched::Marred { file: target.name.to_owned(), how: early }));
    assert_eq!((stock.files.length(&part)?, stock.leftovers(&target)?.len()), (wide(half), 1));
    let whole = Meddled::over(&stock.depot, move |asked| {
        (asked.address == address).then(|| Ok(replied(Served::Whole, bytes.clone())))
    });
    assert_eq!(stock.fetch(&whole), Ok(stock.place()));
    assert!(opens_at(&stock, &stock.files, &stock.place()));
    assert_eq!(whole.heard().first(), Some(&format!("{}@{half}", address_of(&stock, &target))));
    Ok(())
}

const LEAST_IN_PATIENCE: u64 = 30 * (2 << 10);
const BRIEF: Duration = Duration::from_secs(2);
const LEAST_IN_BRIEF: usize = 2 * (2 << 10);

struct Dripping {
    clock: Arc<Still>,
    every: Duration,
    drop: usize,
    left: Vec<u8>,
}

impl Read for Dripping {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.clock.advance(self.every);
        let count = self.drop.min(self.left.len()).min(buf.len());
        let rest = self.left.split_off(count);
        buf.iter_mut().zip(&self.left).for_each(|(slot, byte)| *slot = *byte);
        self.left = rest;
        Ok(count)
    }
}

fn dripped(stock: &Stocked, patience: Duration, every: Duration, drop: usize) -> Tried<Result<PathBuf, Unfetched>> {
    let target = stock.largest()?;
    let address = address_of(stock, &target);
    let bytes = stock.depot.bytes(target.name)?;
    let clock = Arc::clone(&stock.clock);
    let server = Meddled::over(&stock.depot, move |asked| {
        let body = Dripping { clock: Arc::clone(&clock), every, drop, left: bytes.clone() };
        (asked.address == address).then(|| Ok(Arrival { answered: Served::Whole, body: Box::new(body) }))
    });
    let fetching = Fetching { patience, ..stock.fetching_over(&server, &stock.files) };
    Ok(fetched(&fetching, &stock.entry(), &mut Silent))
}

#[test]
fn a_server_that_drips_a_byte_now_and_then_is_cut_off_and_its_bytes_are_kept() -> Tried<()> {
    let stock = stocked()?;
    let target = stock.largest()?;
    let slow = Marred::Slow { patience: PATIENCE, least: LEAST_IN_PATIENCE };
    let refused = Unfetched::Marred { file: target.name.to_owned(), how: slow };
    let said = format!(
        "the server sent less than 61440 bytes of `{}` in 30 s: run the command again to go on from where it stopped",
        target.name
    );
    assert_eq!(dripped(&stock, PATIENCE, Duration::from_secs(29), 1)?, Err(refused.clone()));
    assert_eq!(refused.to_string(), said);
    assert_eq!(stock.files.length(&stock.stage().join(format!("{}.part0", target.name)))?, 2);
    Ok(())
}

#[test]
fn a_slow_server_that_brings_enough_in_every_span_is_waited_for() -> Tried<()> {
    let stock = stocked()?;
    let drop = LEAST_IN_BRIEF * 3 / 4;
    assert!(stock.largest()?.length > wide(drop * 4));
    assert_eq!(dripped(&stock, BRIEF, Duration::from_millis(1500), drop)?, Ok(stock.place()));
    assert!(opens_at(&stock, &stock.files, &stock.place()));
    Ok(())
}

#[test]
fn an_answer_of_another_size_or_a_packed_one_is_refused_and_the_bytes_held_stay() -> Tried<()> {
    let Held { stock, target, bytes } = half_held()?;
    let answers = [
        (
            Served::Missized { length: 7, said: 9 },
            Marred::Missized { length: 7, said: 9 },
            "9 bytes where 7 were expected",
        ),
        (Served::Encoded("gzip".to_owned()), Marred::Encoded { coding: "gzip".to_owned() }, "packed as `gzip`"),
    ];
    for (answer, how, words) in answers {
        let address = address_of(&stock, &target);
        let server = Meddled::over(&stock.depot, move |asked| {
            (asked.address == address).then(|| Ok(replied(answer.clone(), b"a page".to_vec())))
        });
        let refused = Unfetched::Marred { file: target.name.to_owned(), how };
        assert_eq!(stock.fetch(&server), Err(refused.clone()));
        assert_eq!(refused.to_string().matches(words).count(), 1, "{refused}");
        assert_eq!(stock.files.length(&stock.stage().join(format!("{}.part0", target.name)))?, bytes);
    }
    Ok(())
}

#[test]
fn a_server_that_brings_exactly_the_least_in_every_span_is_waited_for() -> Tried<()> {
    let stock = stocked()?;
    assert!(stock.largest()?.length > wide(LEAST_IN_BRIEF * 2));
    assert_eq!(dripped(&stock, BRIEF, BRIEF, LEAST_IN_BRIEF)?, Ok(stock.place()));
    Ok(())
}

#[test]
fn a_server_that_turns_slow_after_a_fast_start_is_cut_off() -> Tried<()> {
    let stock = stocked()?;
    let target = stock.largest()?;
    let address = address_of(&stock, &target);
    let bytes = stock.depot.bytes(target.name)?;
    let clock = Arc::clone(&stock.clock);
    let server = Meddled::over(&stock.depot, move |asked| {
        let (fast, rest) = bytes.split_at(LEAST_IN_BRIEF * 2);
        let paced =
            |drop: usize, left: &[u8]| Dripping { clock: Arc::clone(&clock), every: BRIEF, drop, left: left.to_vec() };
        let body = Box::new(paced(LEAST_IN_BRIEF * 2, fast).chain(paced(1, rest)));
        (asked.address == address).then_some(Ok(Arrival { answered: Served::Whole, body }))
    });
    let fetching = Fetching { patience: BRIEF, ..stock.fetching_over(&server, &stock.files) };
    let slow = Marred::Slow { patience: BRIEF, least: wide(LEAST_IN_BRIEF) };
    let refused = Unfetched::Marred { file: target.name.to_owned(), how: slow };
    assert_eq!(fetched(&fetching, &stock.entry(), &mut Silent), Err(refused));
    Ok(())
}

#[test]
fn a_file_of_which_nothing_is_held_is_asked_for_once_when_its_range_is_refused() -> Tried<()> {
    let stock = stocked()?;
    let first = first_pin(&stock)?;
    let server = Meddled::over(&stock.depot, |_| Some(Ok(replied(Served::Refused(416), Vec::new()))));
    assert_eq!(stock.fetch(&server), Err(Unfetched::Refused { file: first.name.to_owned(), status: 416 }));
    assert_eq!(server.heard(), [format!("{}@0", address_of(&stock, &first))]);
    Ok(())
}

struct StalledOnce(bool);

impl Read for StalledOnce {
    fn read(&mut self, _into: &mut [u8]) -> io::Result<usize> {
        if std::mem::replace(&mut self.0, true) { Ok(0) } else { Err(io::ErrorKind::TimedOut.into()) }
    }
}

#[test]
fn a_whole_answer_that_stalls_among_the_bytes_held_is_given_up_at_once() -> Tried<()> {
    let Held { stock, target, bytes } = half_held()?;
    let address = address_of(&stock, &target);
    let server = Meddled::over(&stock.depot, move |asked| {
        let body = Box::new(io::Cursor::new(b"first").chain(StalledOnce(false)).chain(io::Cursor::new(b"later")));
        (asked.address == address).then_some(Ok(Arrival { answered: Served::Whole, body }))
    });
    let stalled = Unfetched::Marred { file: target.name.to_owned(), how: Marred::Stalled { patience: PATIENCE } };
    assert_eq!(stock.fetch(&server), Err(stalled));
    assert_eq!(stock.files.length(&stock.stage().join(format!("{}.part0", target.name)))?, bytes);
    Ok(())
}
