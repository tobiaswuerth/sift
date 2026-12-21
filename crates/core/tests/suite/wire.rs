use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use sift_core::hash::{ContentHash, checksum};
use sift_core::held::{locked, waited};
use sift_core::num::{at, far, thin, wide};
use sift_core::rows::{Ranks, RowSet};
use sift_core::time::{Clock, Deadline, Moment};
use sift_core::wire::{Damaged, Reader, Writer};
use sift_testkit::clock::Still;
use sift_testkit::seeded::Seeded;

type Tested = Result<(), Box<dyn std::error::Error>>;

#[test]
fn what_a_writer_wrote_a_reader_reads_back() -> Tested {
    let mut seeded = Seeded::new(7);
    for _ in 0..200 {
        let numbers = [seeded.draw(), seeded.below(300), 0, u64::MAX, 127, 128];
        let count = seeded.below(5);
        let text = seeded.words(count);
        let mut writer = Writer::default();
        writer.byte(9);
        for number in numbers {
            writer.number(number);
        }
        writer.long(numbers[0]);
        writer.text(&text);
        writer.bytes(&[1, 2, 3]);
        writer.raw(&[4, 5]);
        let written = writer.written();
        let bytes = writer.finish();
        assert_eq!(written, wide(bytes.len()));
        let mut reader = Reader::new(&bytes);
        assert_eq!(reader.byte()?, 9);
        for number in numbers {
            assert_eq!(reader.number()?, number);
        }
        assert_eq!(reader.long()?, numbers[0]);
        assert_eq!(reader.text()?, text);
        assert_eq!(reader.bytes()?, [1, 2, 3]);
        let pending = reader.is_empty();
        assert_eq!(reader.raw(2)?, [4, 5]);
        assert_eq!([pending, reader.is_empty()], [false, true]);
    }
    Ok(())
}

#[test]
fn bytes_that_end_early_or_overflow_are_damaged() {
    assert_eq!(Reader::new(&[]).byte(), Err(Damaged));
    assert_eq!(Reader::new(&[0x80]).number(), Err(Damaged));
    assert_eq!(Reader::new(&[0xff; 9]).number(), Err(Damaged));
    assert_eq!(Reader::new(&[0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x02]).number(), Err(Damaged));
    assert_eq!(Reader::new(&[0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x81]).number(), Err(Damaged));
    assert_eq!(Reader::new(&[0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x01]).number(), Ok(u64::MAX));
    assert_eq!(Reader::new(&[0xff, 0xff, 0xff, 0xff, 0x0f]).small(), Ok(u32::MAX));
    assert_eq!(Reader::new(&[0xff, 0xff, 0xff, 0xff, 0x1f]).small(), Err(Damaged));
    assert_eq!(Reader::new(&[1, 2, 3]).long(), Err(Damaged));
    assert_eq!(Reader::new(&[1, 2, 3]).raw(4), Err(Damaged));
    assert_eq!(Reader::new(&[5, 1]).bytes(), Err(Damaged));
    assert_eq!(Reader::new(&[2, 0xff, 0xfe]).text(), Err(Damaged));
    assert_eq!(Damaged.to_string(), "the bytes end early or hold a value out of range");
}

#[test]
fn a_row_set_holds_the_rows_put_in_and_survives_its_encoding() -> Tested {
    for rows in [0_u32, 1, 64, 65, 130] {
        let mut set = RowSet::empty(rows);
        assert_eq!((set.rows(), set.count()), (rows, 0));
        for row in (0..rows).step_by(3) {
            set.insert(row);
        }
        set.insert(rows);
        set.insert(rows + 700);
        assert_eq!(set.count(), rows.div_ceil(3));
        assert!(!set.contains(rows) && !set.contains(rows + 700));
        assert_eq!(RowSet::decode(&set.encode())?, set);
    }
    let mut set = RowSet::empty(130);
    set.insert(64);
    set.insert(129);
    assert!(set.contains(64) && set.contains(129) && !set.contains(63) && !set.contains(65));
    set.remove(64);
    set.remove(5);
    set.remove(9000);
    assert!(!set.contains(64) && set.contains(129));
    let mut other = RowSet::empty(130);
    other.insert(3);
    other.join(&set);
    assert_eq!((other.count(), other.contains(3), other.contains(129)), (2, true, true));
    Ok(())
}

#[test]
fn a_row_set_with_missing_spare_or_stray_bytes_is_damaged() {
    let mut set = RowSet::empty(70);
    set.insert(69);
    let bytes = set.encode();
    assert_eq!(RowSet::decode(bytes.get(..bytes.len() - 1).unwrap_or_default()), Err(Damaged));
    let mut longer = bytes.clone();
    longer.push(0);
    assert_eq!(RowSet::decode(&longer), Err(Damaged));
    let mut spare = bytes;
    if let Some(last) = spare.last_mut() {
        *last = 0x80;
    }
    assert_eq!(RowSet::decode(&spare), Err(Damaged));
    assert_eq!(RowSet::decode(&[]), Err(Damaged));
}

#[test]
fn a_content_is_named_by_its_hash_and_bytes_are_summed() {
    let hash = ContentHash::of(b"one");
    assert_eq!(hash, ContentHash::from_bytes(*hash.bytes()));
    assert_ne!(hash, ContentHash::of(b"two"));
    assert_eq!(hash.to_string().len(), 64);
    assert_eq!(format!("{hash:?}"), hash.to_string());
    assert_eq!(ContentHash::default().to_string(), "0".repeat(64));
    assert!(hash.to_string().starts_with(&format!("{:02x}", hash.bytes().first().copied().unwrap_or(0))));
    assert_eq!(checksum(b"one"), checksum(b"one"));
    assert_ne!(checksum(b"one"), checksum(b"two"));
    assert_eq!(checksum(b"one").to_le_bytes(), hash.bytes().first_chunk::<8>().copied().unwrap_or_default());
}

#[test]
fn numbers_change_width_without_wrapping() {
    assert_eq!((at(7), far(9), wide(11), thin(13)), (7, 9, 11, 13));
    assert_eq!(thin(usize::MAX), u32::MAX);
    assert_eq!(wide(usize::MAX), u64::try_from(usize::MAX).unwrap_or(u64::MAX));
    assert_eq!(far(u64::MAX), usize::MAX);
    assert_eq!(at(u32::MAX), usize::try_from(u32::MAX).unwrap_or(usize::MAX));
}

#[test]
fn a_deadline_passes_when_the_clock_reaches_it() {
    let clock = Still::default();
    let deadline = Deadline::within(&clock, Duration::from_millis(5));
    assert!(!deadline.passed(&clock));
    assert_eq!(deadline.left(&clock), Duration::from_millis(5));
    clock.advance(Duration::from_millis(4));
    assert!(!deadline.passed(&clock));
    assert_eq!(deadline.left(&clock), Duration::from_millis(1));
    clock.advance(Duration::from_millis(1));
    assert!(deadline.passed(&clock));
    assert_eq!(deadline.left(&clock), Duration::ZERO);
    assert_eq!(clock.now(), Moment::at(5_000_000));
    assert_eq!(Moment::at(5).nanos(), 5);
    assert_eq!(Moment::at(u64::MAX - 1).after(Duration::from_secs(9)), Moment::at(u64::MAX));
    assert_eq!(Moment::at(3).after(Duration::MAX), Moment::at(u64::MAX));
    assert_eq!(Moment::at(3).since(Moment::at(9)), Duration::ZERO);
    assert_eq!(Moment::at(9).since(Moment::at(3)), Duration::from_nanos(6));
    assert!(Deadline::within(&clock, Duration::ZERO) < Deadline::within(&clock, Duration::from_nanos(1)));
    assert_eq!(Deadline::never(), Deadline::within(&clock, Duration::MAX));
}

#[test]
fn a_lock_whose_holder_died_is_still_taken_and_waited_on() {
    let shared = Arc::new((Mutex::new(5_u32), Condvar::new()));
    let poisoner = Arc::clone(&shared);
    let died = std::thread::spawn(move || {
        let _held = locked(&poisoner.0);
        std::panic::resume_unwind(Box::new(()));
    });
    assert_eq!(died.join().err().map(|payload| payload.is::<()>()), Some(true));
    assert!(shared.0.is_poisoned());
    *locked(&shared.0) += 1;
    let guard = waited(&shared.1, locked(&shared.0), Duration::from_millis(1));
    assert_eq!(*guard, 6);
    drop(guard);
    let fine = (Mutex::new(1_u32), Condvar::new());
    assert_eq!(*waited(&fine.1, locked(&fine.0), Duration::from_millis(1)), 1);
}

#[test]
fn a_rank_counts_the_rows_held_below_a_row_across_words() {
    let mut set = RowSet::empty(130);
    for row in [0, 3, 64, 65, 129] {
        set.insert(row);
    }
    let ranks = Ranks::of(&set);
    let counted: Vec<u32> =
        [0, 1, 4, 64, 65, 66, 128, 129, 130, 500].iter().map(|row| ranks.before(&set, *row)).collect();
    assert_eq!(counted, [0, 1, 2, 2, 3, 4, 4, 4, 5, 5]);
}

#[test]
fn a_removed_row_is_gone_from_its_word_and_the_rest_stay() {
    let mut set = RowSet::empty(130);
    for row in [3, 5, 70, 129] {
        set.insert(row);
    }
    set.remove(5);
    set.remove(70);
    let held: Vec<u32> = (0..130).filter(|row| set.contains(*row)).collect();
    assert_eq!(held, [3, 129]);
}
