use sift_core::text::Kind;
use sift_proto::block::Piece;

use crate::html_text::{block, prose};
use crate::office::Tested;
use crate::tarred_kit::{NO_ARCHIVE, Runs, file, gzip, header, octal, plain, read_as, refusal_of, sparse};
use crate::zipped::{blocks, listing, raw, refused};

const MOST_INSIDE: usize = 64 << 20;
const MOST_NAME: usize = 1 << 10;
const MOST_NAMES: usize = 1 << 16;
const TOO_LARGE: &str = "is larger than 64 MiB: unpack it";
const TOO_MUCH: &str = "holds more text than is read at once: unpack it";
const TOO_MANY: &str = "holds more files than are read at once: unpack it";

fn left_out(names: &[&str], further: u32) -> Vec<Piece> {
    let rest = prose(&format!("Further names that this list leaves out: {further}"));
    names.iter().map(|name| block(Kind::Item, name)).chain([rest]).collect()
}

fn names(count: usize) -> Vec<String> {
    (0..count).map(|index| format!("note{index}.txt")).collect()
}

fn counted(count: usize) -> Vec<u8> {
    let owned = names(count);
    let entries: Vec<(&str, &[u8])> = owned.iter().map(|name| (name.as_str(), b"x".as_slice())).collect();
    plain(&entries)
}

#[test]
fn a_file_inside_over_64_mib_is_refused_alone_and_the_next_is_read() -> Tested<()> {
    let readouts = sparse("pack.tar", &[("big.txt", MOST_INSIDE + 1), ("blob.bin", MOST_INSIDE + 1), ("k.txt", 0)])?;
    let expected =
        vec![listing("", &["big.txt", "blob.bin", "k.txt"]), refused("big.txt", TOO_LARGE), raw("k.txt", b"")];
    assert_eq!(readouts, expected);
    Ok(())
}

#[test]
fn a_file_inside_of_exactly_64_mib_is_read() -> Tested<()> {
    let big = vec![0; MOST_INSIDE];
    let readouts = sparse("pack.tar", &[("big.txt", MOST_INSIDE)])?;
    assert_eq!(readouts, vec![listing("", &["big.txt"]), raw("big.txt", &big)]);
    Ok(())
}

#[test]
fn a_gzip_of_one_file_is_read_up_to_64_mib_and_refused_beyond() -> Tested<()> {
    let big = vec![0; MOST_INSIDE];
    let readouts = read_as("big.txt.gz", gzip(&big))?;
    assert_eq!(readouts, vec![listing("", &["big.txt"]), raw("big.txt", &big)]);
    let longer = Runs::new().zeros(u64::try_from(MOST_INSIDE)? + 1).unverified();
    let expected = vec![listing("", &["big.txt"]), refused("big.txt", TOO_LARGE)];
    assert_eq!(read_as("big.txt.gz", longer)?, expected);
    Ok(())
}

#[test]
fn a_tar_gz_that_unpacks_to_more_than_512_mib_is_read_to_its_end() -> Tested<()> {
    let mebibyte = 1 << 20;
    let zeros = Runs::new().zeros(u64::try_from(mebibyte)?).verified(&vec![0; mebibyte]);
    let bytes = [
        gzip(&header(b"blob.bin", b'0', &octal(520 * mebibyte), b"")),
        zeros.repeat(520),
        gzip(&crate::tarred_kit::tar(&[file("beyond.txt", b"Beyond\n")])),
    ];
    let expected = vec![listing("", &["blob.bin", "beyond.txt"]), raw("beyond.txt", b"Beyond\n")];
    assert_eq!(read_as("pack.tar.gz", bytes.concat())?, expected);
    Ok(())
}

#[test]
fn a_path_inside_longer_than_1024_bytes_is_listed_and_not_read() -> Tested<()> {
    let fits = format!("{}.txt", "a".repeat(MOST_NAME - 4));
    let long = format!("{}.txt", "b".repeat(MOST_NAME - 3));
    let members = [
        crate::tarred_kit::long_name(&fits),
        file("cut", b"Fits\n"),
        crate::tarred_kit::long_name(&long),
        file("cut", b"Long\n"),
    ];
    let expected = vec![listing("", &[&fits, &long]), raw(&fits, b"Fits\n")];
    assert_eq!(read_as("pack.tar", crate::tarred_kit::tar(&members))?, expected);
    Ok(())
}

#[test]
fn more_than_128_mib_of_files_refuses_the_whole_file() -> Tested<()> {
    let entries = [("one.txt", MOST_INSIDE), ("two.txt", MOST_INSIDE), ("three.txt", 1)];
    let reason = sparse("pack.tar", &entries).err().ok_or("a refusal")?.to_string();
    assert_eq!(reason, TOO_MUCH);
    Ok(())
}

#[test]
fn a_listing_that_takes_the_text_past_128_mib_refuses_the_whole_file() -> Tested<()> {
    let entries = [("one.txt", MOST_INSIDE), ("two.txt", MOST_INSIDE)];
    let reason = sparse("pack.tar", &entries).err().ok_or("a refusal")?.to_string();
    assert_eq!(reason, TOO_MUCH);
    Ok(())
}

fn damaged_after_a_large_file() -> Tested<Vec<u8>> {
    let size = u64::try_from(MOST_INSIDE - 2048)?;
    Ok(Runs::new()
        .held(&header(b"a.txt", b'0', &octal(MOST_INSIDE - 2048), b""))
        .zeros(size)
        .held(&[1; 512])
        .unverified())
}

#[test]
fn what_was_read_of_a_damaged_archive_stays_and_counts_as_text() -> Tested<()> {
    let bad = damaged_after_a_large_file()?;
    let entries: [(&str, &[u8]); 3] = [("a.tgz", &bad), ("b.tgz", &bad), ("c.tgz", &bad)];
    let two = read_as("pack.zip", crate::zipped::archive(entries.get(..2).ok_or("two")?)?)?;
    let names: Vec<&str> = two.iter().map(|readout| readout.name.as_str()).collect();
    assert_eq!(names, ["", "a.tgz", "a.tgz/a.txt", "b.tgz", "b.tgz/a.txt"]);
    let reason = format!("{NO_ARCHIVE}: a header does not add up");
    assert_eq!(two.get(1), Some(&refused("a.tgz", &reason)));
    assert_eq!(refusal_of("pack.zip", crate::zipped::archive(&entries)?)?, TOO_MUCH);
    Ok(())
}

#[test]
fn more_than_4096_readouts_refuse_the_whole_file() -> Tested<()> {
    assert_eq!(refusal_of("pack.tar", counted(4096))?, TOO_MANY);
    let gzipped = gzip(&counted(4096));
    assert_eq!(refusal_of("pack.tar.gz", gzipped)?, TOO_MANY);
    Ok(())
}

#[test]
fn exactly_4096_readouts_are_read() -> Tested<()> {
    assert_eq!(read_as("pack.tar", counted(4095))?.len(), 4096);
    Ok(())
}

#[test]
fn a_list_of_65536_names_is_whole_and_a_longer_one_counts_the_rest_while_the_files_are_read() -> Tested<()> {
    let held = |others: usize| {
        let members = [file("x.bin", b"").repeat(others), file("kept.txt", b"Kept\n")];
        read_as("pack.tar", crate::tarred_kit::tar(&members))
    };
    let whole: Vec<&str> = [vec!["x.bin"; MOST_NAMES - 1], vec!["kept.txt"]].concat();
    assert_eq!(held(MOST_NAMES - 1)?, vec![listing("", &whole), raw("kept.txt", b"Kept\n")]);
    let cut = blocks("", left_out(&"x.bin ".repeat(MOST_NAMES).split_whitespace().collect::<Vec<&str>>(), 1));
    assert_eq!(held(MOST_NAMES)?, vec![cut, raw("kept.txt", b"Kept\n")]);
    Ok(())
}

#[test]
fn a_list_ends_where_its_names_would_take_more_text_than_one_file_gives() -> Tested<()> {
    let long = "n".repeat((64 << 10) - 1);
    let filled = [crate::tarred_kit::long_name(&long), file("cut", b"")].concat().repeat(1 << 10);
    let members = [filled, file("y", b""), file("kept.txt", b"Kept\n")];
    let names = vec![long.as_str(); 1 << 10];
    let cut = blocks("", left_out(&names, 2));
    assert_eq!(read_as("pack.tar", crate::tarred_kit::tar(&members))?, vec![cut, raw("kept.txt", b"Kept\n")]);
    Ok(())
}

#[test]
fn a_name_is_listed_without_the_blanks_around_it_and_one_of_blanks_alone_is_not() -> Tested<()> {
    let members = [file(" quay.bin ", b""), file("  ", b""), file("tide.bin", b"")];
    assert_eq!(read_as("pack.tar", crate::tarred_kit::tar(&members))?, [listing("", &["quay.bin", "tide.bin"])]);
    Ok(())
}
