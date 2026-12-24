use std::io::{self, ErrorKind, Read};
use std::sync::Arc;
use std::time::Duration;

use sift_fetch::named::{CHECK_PATIENCE, STALL_PATIENCE};
use sift_fetch::transport::{Arrival, Download, Served, Transport, Unreached};
use sift_fetch::unfetched::{Marred, Unfetched};
use sift_model::libraries::Library;
use sift_testkit::clock::Still;
use sift_testkit::seeded::Seeded;

use crate::supply::{ENGINE, Manner, supplied, supplied_with};
use crate::support::{Meddled, PATIENCE, Stocked, Tried, broken_after, listed_in, stocked};

struct Ending<'a> {
    stock: &'a Stocked,
    kind: ErrorKind,
}

impl Transport for Ending<'_> {
    fn ask(&self, asked: &Download<'_>) -> Result<Arrival, Unreached> {
        let mut arrival = self.stock.depot.ask(asked)?;
        let mut bytes = Vec::new();
        arrival.body.read_to_end(&mut bytes).unwrap_or_default();
        Ok(broken_after(bytes, self.kind, "the line went dead"))
    }
}

#[test]
fn a_file_whose_bytes_are_all_here_is_taken_however_its_answer_ends() -> Tried<()> {
    for kind in [ErrorKind::TimedOut, ErrorKind::ConnectionReset] {
        let stock = stocked()?;
        assert_eq!(stock.fetch(&Ending { stock: &stock, kind }), Ok(stock.place()), "{kind:?}");
    }
    Ok(())
}

struct Halting {
    bytes: Vec<u8>,
    clock: Arc<Still>,
}

impl Read for Halting {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let last = self.bytes.len() == 1;
        if last {
            self.clock.advance(PATIENCE);
        }
        let count = self.bytes.len().saturating_sub(usize::from(!last)).min(buf.len());
        for (slot, byte) in buf.iter_mut().zip(self.bytes.drain(..count)) {
            *slot = byte;
        }
        Ok(count)
    }
}

struct Halted<'a> {
    stock: &'a Stocked,
}

impl Transport for Halted<'_> {
    fn ask(&self, asked: &Download<'_>) -> Result<Arrival, Unreached> {
        let mut arrival = self.stock.depot.ask(&Download { from: 0, ..*asked })?;
        let mut bytes = Vec::new();
        arrival.body.read_to_end(&mut bytes).unwrap_or_default();
        let body = Box::new(Halting { bytes, clock: Arc::clone(&self.stock.clock) });
        Ok(Arrival { answered: Served::Whole, body })
    }
}

#[test]
fn a_file_whose_last_byte_was_long_in_coming_is_taken() -> Tried<()> {
    let stock = stocked()?;
    assert_eq!(stock.fetch(&Halted { stock: &stock }), Ok(stock.place()));
    Ok(())
}

#[test]
fn a_whole_answer_whose_last_byte_was_long_in_coming_still_proves_the_held_bytes_wrong() -> Tried<()> {
    let stock = stocked()?;
    let largest = stock.largest()?;
    let part = stock.stage().join(format!("{}.part0", largest.name));
    std::fs::create_dir_all(part.parent().ok_or("a folder")?)?;
    std::fs::write(&part, [7; 1000])?;
    let mismatched = Unfetched::Marred { file: largest.name.to_owned(), how: Marred::Mismatched };
    assert_eq!(stock.fetch(&Halted { stock: &stock }), Err(mismatched));
    assert!(!part.try_exists()?);
    assert_eq!(stock.fetch(&stock.depot), Ok(stock.place()));
    Ok(())
}

#[test]
fn a_neighbour_that_is_no_part_of_a_file_is_left_where_it_lies() -> Tried<()> {
    let stock = stocked()?;
    let place = stock.stage().join(stock.largest()?.name);
    let (folder, leaf) = (place.parent().ok_or("a folder")?, place.file_name().ok_or("a name")?.to_string_lossy());
    std::fs::create_dir_all(folder)?;
    for left in [".part", ".partly", ".part0x", ".part9"] {
        std::fs::write(folder.join(format!("{leaf}{left}")), b"left")?;
    }
    let dead = Meddled::over(&stock.depot, |_asked| Some(Ok(broken_after(Vec::new(), ErrorKind::BrokenPipe, "dead"))));
    let refused = stock.fetch(&dead);
    assert!(matches!(refused, Err(Unfetched::Marred { how: Marred::Cut { .. }, .. })), "{refused:?}");
    let kept: Vec<String> = listed_in(&stock, folder)?.into_iter().filter(|name| name.contains(".part")).collect();
    assert_eq!(kept, [".part", ".part0x", ".partly"].map(|left| format!("{leaf}{left}")));
    Ok(())
}

#[test]
fn a_file_longer_than_one_piece_that_is_read_goes_on_from_its_parts_and_unpacks_whole() -> Tried<()> {
    const PIECE: usize = 8 << 20;
    let engine = Seeded::new(599).bytes(PIECE + PIECE / 8);
    let supplied = supplied_with(&engine, |_library: &mut Library| {})?;
    supplied.house.turn(Manner::CutAfter(PIECE + 1000));
    assert!(matches!(supplied.fetch(), Err(Unfetched::Marred { how: Marred::Cut { .. }, .. })));
    supplied.house.turn(Manner::Honest);
    assert!(std::fs::read(supplied.fetch()?.join(ENGINE))? == engine);
    Ok(())
}

#[test]
fn an_answer_that_breaks_off_proves_nothing_against_the_bytes_of_a_library_that_are_held() -> Tried<()> {
    let supplied = supplied()?;
    supplied.house.turn(Manner::CutAfter(1_000));
    assert!(matches!(supplied.fetch(), Err(Unfetched::Marred { how: Marred::Cut { .. }, .. })));
    let held = supplied.staged()?;
    supplied.house.turn(Manner::OtherFromTheStart(2_000));
    assert!(matches!(supplied.fetch(), Err(Unfetched::Marred { how: Marred::Cut { .. }, .. })));
    assert_eq!(supplied.staged()?, held);
    supplied.house.turn(Manner::Honest);
    supplied.house.asked();
    supplied.fetch()?;
    assert_eq!(supplied.house.asked().first(), Some(&supplied.span(ENGINE, 1_000)?));
    Ok(())
}

#[test]
fn a_server_is_given_half_a_minute_to_send_something_and_a_package_ten_to_be_checked() {
    assert_eq!(STALL_PATIENCE, Duration::from_secs(30));
    assert_eq!(CHECK_PATIENCE, Duration::from_mins(10));
}
