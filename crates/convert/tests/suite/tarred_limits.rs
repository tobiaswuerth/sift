use sift_core::text::Kind;
use sift_proto::block::Piece;
use sift_proto::readout::Readout;

use crate::html_text::block;
use crate::html_text::prose;
use crate::office::Tested;
use crate::tarred_kit::Runs;
use crate::tarred_kit::file;
use crate::tarred_kit::gzip;
use crate::tarred_kit::header;
use crate::tarred_kit::octal;
use crate::tarred_kit::plain;
use crate::tarred_kit::read_as;
use crate::tarred_kit::refusal_of;
use crate::tarred_kit::sparse;
use crate::zipped::blocks;
use crate::zipped::listing;
use crate::zipped::raw;
use crate::zipped::refused;

pub(crate) const MOST_INSIDE: usize = 64 << 20;
const MOST_NAME: usize = 1 << 10;
pub(crate) const MOST_NAMES: usize = 1 << 16;
const TOO_LARGE: &str = "is larger than 64 MiB: unpack it";
pub(crate) const TOO_MUCH: &str = "holds more text than is read at once: unpack it";
const TOO_MANY: &str = "holds more files than are read at once: unpack it";

pub(crate) fn left_out(names: &[&str], further: u32) -> Vec<Piece> {
    let rest = prose(&format!("Further names that this list leaves out: {further}"));
    names.iter().map(|name| block(Kind::Item, name)).chain([rest]).collect()
}

pub(crate) fn names(count: usize) -> Vec<String> {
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
fn a_gzip_of_one_file_over_64_mib_is_refused() -> Tested<()> {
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
fn a_listing_that_takes_the_text_past_128_mib_refuses_the_whole_file() -> Tested<()> {
    let entries = [("one.txt", MOST_INSIDE), ("two.txt", MOST_INSIDE)];
    let reason = sparse("pack.tar", &entries).err().ok_or("a refusal")?.to_string();
    assert_eq!(reason, TOO_MUCH);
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

pub(crate) fn filled_with(others: usize) -> Tested<Vec<Readout>> {
    let members = [file("x.bin", b"").repeat(others), file("kept.txt", b"Kept\n")];
    read_as("pack.tar", crate::tarred_kit::tar(&members))
}

#[test]
fn a_list_of_more_than_65536_names_counts_the_rest_while_the_files_are_read() -> Tested<()> {
    let cut = blocks("", left_out(&"x.bin ".repeat(MOST_NAMES).split_whitespace().collect::<Vec<&str>>(), 1));
    assert_eq!(filled_with(MOST_NAMES)?, vec![cut, raw("kept.txt", b"Kept\n")]);
    Ok(())
}

#[test]
fn a_name_is_listed_without_the_blanks_around_it_and_one_of_blanks_alone_is_not() -> Tested<()> {
    let members = [file(" quay.bin ", b""), file("  ", b""), file("tide.bin", b"")];
    assert_eq!(read_as("pack.tar", crate::tarred_kit::tar(&members))?, [listing("", &["quay.bin", "tide.bin"])]);
    Ok(())
}
