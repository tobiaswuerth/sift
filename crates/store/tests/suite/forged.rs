use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::time::{Clock, Deadline};
use sift_core::wire::Writer;
use sift_store::cache::Cache;
use sift_store::catalog::Catalog;
use sift_store::container::{Tagged, packed};
use sift_store::failure::Failure;
use sift_store::files::{Files, Io};
use sift_store::manifest::catalog_name;
use sift_testkit::clock::Still;
use sift_testkit::imprints::layers;
use sift_testkit::memory::Memory;

const FOLDER: &str = "store";

fn written(parts: impl FnOnce(&mut Writer)) -> Vec<u8> {
    let mut writer = Writer::default();
    parts(&mut writer);
    writer.finish()
}

fn block(writer: &mut Writer, (first, start, length, ordinal): (&str, u64, u64, u64)) {
    writer.text(first);
    writer.number(start);
    writer.number(length);
    writer.number(ordinal);
}

fn forged(rows: &[u8], blocks: &[u8]) -> Vec<u8> {
    sieved(rows, blocks, &[u8::MAX; 8])
}

fn sieved(rows: &[u8], blocks: &[u8], paths: &[u8]) -> Vec<u8> {
    counted(2, Tagged { tag: "rows", bytes: rows }, Tagged { tag: "blocks", bytes: blocks }, paths)
}

fn counted(count: u64, rows: Tagged<'_>, blocks: Tagged<'_>, paths: &[u8]) -> Vec<u8> {
    let counts = written(|writer| writer.number(count));
    let none = written(|writer| writer.number(0));
    let sections = [
        Tagged { tag: "counts", bytes: &counts },
        rows,
        blocks,
        Tagged { tag: "contents", bytes: &[] },
        Tagged { tag: "content-blocks", bytes: &none },
        Tagged { tag: "paths", bytes: paths },
    ];
    packed(&sections).bytes
}

#[test]
fn a_path_sieve_of_no_whole_word_is_damaged() {
    let blocks = written(|writer| writer.number(0));
    for paths in [&[][..], &[0; 7], &[0; 9]] {
        assert_eq!(opened(&sieved(&[0; 4], &blocks, paths), |_, _| Ok(())), Err(damaged()), "{} bytes", paths.len());
    }
    assert_eq!(opened(&sieved(&[0; 4], &blocks, &[0; 16]), |_, _| Ok(())), Ok(()));
}

fn opened<T>(bytes: &[u8], then: impl FnOnce(&Catalog, Io<'_>) -> Result<T, Failure>) -> Result<T, Failure> {
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(1));
    let (files, cache) = (Memory::from(clock), Cache::new(0));
    files.write(&Path::new(FOLDER).join(catalog_name(1)), bytes)?;
    let io = Io { files: &files, cache: &cache, deadline };
    let catalog = Catalog::open(io, Path::new(FOLDER), &layers(io, Path::new(FOLDER), &[1])?, &Catalog::default())?;
    then(&catalog, io)
}

fn damaged() -> Failure {
    Failure::Damaged(Path::new(FOLDER).join(catalog_name(1)))
}

#[test]
fn rows_of_an_unknown_kind_are_damaged_when_read() {
    let rows = written(|writer| {
        writer.text("a");
        writer.byte(9);
        writer.number(1);
        writer.number(1);
    });
    let blocks = written(|writer| {
        writer.number(1);
        block(writer, ("a", 0, u64::try_from(rows.len()).unwrap_or(0), 0));
    });
    assert_eq!(opened(&forged(&rows, &blocks), |catalog, io| catalog.get(io, "a")), Err(damaged()));
}

#[test]
fn a_failed_row_whose_trial_or_limit_is_of_an_unknown_kind_is_damaged_when_read() {
    let read = |tried: u8, memory: u8, millis: u8| {
        let rows = written(|writer| {
            writer.text("a");
            writer.byte(3);
            writer.number(1);
            writer.number(1);
            writer.text("too large");
            writer.byte(tried);
            writer.text("word");
            writer.number(7);
            writer.byte(memory);
            writer.byte(millis);
        });
        let blocks = written(|writer| {
            writer.number(1);
            block(writer, ("a", 0, u64::try_from(rows.len()).unwrap_or(0), 0));
        });
        opened(&forged(&rows, &blocks), |catalog, io| catalog.get(io, "a")).map(|entry| entry.is_some())
    };
    assert_eq!(read(1, 0, 0), Ok(true));
    assert_eq!([read(2, 0, 0), read(1, 2, 0), read(1, 0, 2)], [Err(damaged()), Err(damaged()), Err(damaged())]);
}

#[test]
fn blocks_whose_ranges_overlap_are_damaged() {
    let rows = written(|writer| {
        writer.text("a");
        writer.byte(0);
        writer.text("b");
        writer.byte(0);
    });
    for (first, second) in
        [((0_u64, 3_u64), (0_u64, 3_u64)), ((0_u64, 4_u64), (2_u64, 2_u64)), ((0_u64, 4_u64), (5_u64, 1_u64))]
    {
        let blocks = written(|writer| {
            writer.number(2);
            block(writer, ("a", first.0, first.1, 0));
            block(writer, ("b", second.0, second.1, 1));
        });
        assert_eq!(opened(&forged(&rows, &blocks), |_, _| Ok(())), Err(damaged()), "{first:?} {second:?}");
    }
}

#[test]
fn blocks_that_do_not_ascend_are_damaged() {
    for second in [("a", 1, 1, 1), ("b", 1, 1, 0)] {
        let blocks = written(|writer| {
            writer.number(2);
            block(writer, ("a", 0, 1, 0));
            block(writer, second);
        });
        assert_eq!(opened(&forged(&[0; 4], &blocks), |_, _| Ok(())), Err(damaged()), "{second:?}");
    }
    let ascending = written(|writer| {
        writer.number(2);
        block(writer, ("a", 0, 1, 0));
        block(writer, ("b", 1, 1, 1));
    });
    assert_eq!(opened(&forged(&[0; 4], &ascending), |_, _| Ok(())), Ok(()));
}

#[test]
fn blocks_past_the_rows_and_heads_past_the_contents_are_damaged() {
    let past = written(|writer| {
        writer.number(1);
        block(writer, ("a", 0, 9, 0));
    });
    assert_eq!(opened(&forged(&[0; 4], &past), |_, _| Ok(())), Err(damaged()));
    let counts = written(|writer| writer.number(0));
    let blocks = written(|writer| writer.number(0));
    let heads = written(|writer| {
        writer.number(1);
        writer.raw(&[0; 32]);
        writer.number(0);
        writer.number(9);
    });
    let sections = [
        Tagged { tag: "counts", bytes: &counts },
        Tagged { tag: "rows", bytes: &[] },
        Tagged { tag: "blocks", bytes: &blocks },
        Tagged { tag: "contents", bytes: &[] },
        Tagged { tag: "content-blocks", bytes: &heads },
        Tagged { tag: "paths", bytes: &[u8::MAX; 8] },
    ];
    assert_eq!(opened(&packed(&sections).bytes, |_, _| Ok(())), Err(damaged()));
}

fn held(rows: &[u8], contents: &[u8]) -> Vec<u8> {
    let counts = written(|writer| writer.number(1));
    let blocks = written(|writer| {
        writer.number(1);
        block(writer, ("a", 0, u64::try_from(rows.len()).unwrap_or(0), 0));
    });
    let heads = written(|writer| {
        writer.number(1);
        writer.raw(&[0; 32]);
        writer.number(0);
        writer.number(u64::try_from(contents.len()).unwrap_or(0));
    });
    packed(&[
        Tagged { tag: "counts", bytes: &counts },
        Tagged { tag: "rows", bytes: rows },
        Tagged { tag: "blocks", bytes: &blocks },
        Tagged { tag: "contents", bytes: contents },
        Tagged { tag: "content-blocks", bytes: &heads },
        Tagged { tag: "paths", bytes: &[u8::MAX; 8] },
    ])
    .bytes
}

#[test]
fn rows_cut_off_inside_a_path_or_before_a_state_are_damaged_when_looked_up_or_scanned() {
    let cut_path = held(&[5, 0], &[]);
    assert_eq!(opened(&cut_path, |catalog, io| catalog.get(io, "a")), Err(damaged()));
    assert_eq!(opened(&cut_path, |catalog, io| catalog.scan(io, "", &mut |_| true)), Err(damaged()));
    let no_state = held(&written(|writer| writer.text("a")), &[]);
    assert_eq!(opened(&no_state, |catalog, io| catalog.scan(io, "", &mut |_| true)), Err(damaged()));
}

#[test]
fn contents_cut_off_inside_a_hash_or_before_a_row_number_are_damaged_when_asked_for_holders() {
    let content = ContentHash::of(b"content");
    for contents in [vec![1, 2, 3], vec![0; 32]] {
        let found = opened(&held(&[0, 0], &contents), |catalog, io| catalog.holders(io, &content, 4));
        assert_eq!(found, Err(damaged()), "{} bytes", contents.len());
    }
}

#[test]
fn rows_cut_off_inside_a_path_are_damaged_when_the_layers_are_folded() {
    let found = opened(&held(&[5, 0], &[]), |catalog, io| catalog.fold(io, 0, &mut |_| Ok(())));
    assert_eq!(found, Err(damaged()));
}

#[test]
fn a_first_block_that_does_not_start_at_row_zero_is_damaged() {
    let blocks = written(|writer| {
        writer.number(1);
        block(writer, ("a", 0, 0, 128));
    });
    assert_eq!(opened(&forged(&[0; 4], &blocks), |_, _| Ok(())), Err(damaged()));
}

#[test]
fn a_first_block_that_is_not_the_first_row_or_lies_past_the_rows_is_damaged() {
    let second = written(|writer| {
        writer.number(1);
        block(writer, ("a", 0, 1, 1));
    });
    assert_eq!(opened(&forged(&[0; 4], &second), |_, _| Ok(())), Err(damaged()));
    let beyond = written(|writer| {
        writer.number(1);
        block(writer, ("a", 0, 0, 0));
    });
    let empty = counted(0, Tagged { tag: "rows", bytes: &[] }, Tagged { tag: "blocks", bytes: &beyond }, &[u8::MAX; 8]);
    assert_eq!(opened(&empty, |_, _| Ok(())), Err(damaged()));
}

#[test]
fn hash_blocks_that_do_not_ascend_are_damaged() {
    let small = ContentHash::from_bytes([0; 32]);
    let large = ContentHash::from_bytes([u8::MAX; 32]);
    let rows = written(|writer| {
        writer.text("a");
        writer.byte(0);
    });
    let blocks = written(|writer| {
        writer.number(1);
        block(writer, ("a", 0, u64::try_from(rows.len()).unwrap_or(0), 0));
    });
    let counts = written(|writer| writer.number(1));
    let contents = written(|writer| {
        writer.raw(large.bytes());
        writer.number(0);
        writer.raw(small.bytes());
        writer.number(1);
    });
    let heads = written(|writer| {
        writer.number(2);
        writer.raw(large.bytes());
        writer.number(0);
        writer.number(33);
        writer.raw(small.bytes());
        writer.number(33);
        writer.number(33);
    });
    let sections = [
        Tagged { tag: "counts", bytes: &counts },
        Tagged { tag: "rows", bytes: &rows },
        Tagged { tag: "blocks", bytes: &blocks },
        Tagged { tag: "contents", bytes: &contents },
        Tagged { tag: "content-blocks", bytes: &heads },
        Tagged { tag: "paths", bytes: &[u8::MAX; 8] },
    ];
    assert_eq!(opened(&packed(&sections).bytes, |_, _| Ok(())), Err(damaged()));
}

#[test]
fn a_content_row_that_names_a_row_the_layer_lacks_is_damaged_when_asked_for_holders() {
    let content = ContentHash::of(b"content");
    let rows = written(|writer| {
        writer.text("a");
        writer.byte(0);
    });
    let contents = written(|writer| {
        writer.raw(content.bytes());
        writer.number(5);
    });
    let found = opened(&held(&rows, &contents), |catalog, io| catalog.holders(io, &content, 4));
    assert_eq!(found, Err(damaged()));
}

#[test]
fn a_layer_that_counts_more_rows_than_its_rows_can_hold_is_damaged() {
    let none = written(|writer| writer.number(0));
    for (count, whole) in [(2, true), (3, false), (u64::MAX, false)] {
        let (rows, blocks) = (Tagged { tag: "rows", bytes: &[0; 5] }, Tagged { tag: "blocks", bytes: &none });
        let found = opened(&counted(count, rows, blocks, &[u8::MAX; 8]), |catalog, _| {
            Ok(catalog.layers().iter().map(|layer| layer.rows()).sum::<u64>())
        });
        assert_eq!(found, if whole { Ok(count) } else { Err(damaged()) }, "{count} rows in five bytes");
    }
}
