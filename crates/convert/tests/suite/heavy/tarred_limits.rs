use crate::office::Tested;
use crate::tarred_kit::NO_ARCHIVE;
use crate::tarred_kit::Runs;
use crate::tarred_kit::file;
use crate::tarred_kit::gzip;
use crate::tarred_kit::header;
use crate::tarred_kit::octal;
use crate::tarred_kit::read_as;
use crate::tarred_kit::refusal_of;
use crate::tarred_kit::sparse;
use crate::tarred_limits::MOST_INSIDE;
use crate::tarred_limits::MOST_NAMES;
use crate::tarred_limits::TOO_MUCH;
use crate::tarred_limits::filled_with;
use crate::tarred_limits::left_out;
use crate::zipped::blocks;
use crate::zipped::listing;
use crate::zipped::raw;
use crate::zipped::refused;

fn damaged_after_a_large_file() -> Tested<Vec<u8>> {
    let size = u64::try_from(MOST_INSIDE - 2048)?;
    Ok(Runs::new()
        .held(&header(b"a.txt", b'0', &octal(MOST_INSIDE - 2048), b""))
        .zeros(size)
        .held(&[1; 512])
        .unverified())
}

#[test]
fn a_gzip_of_one_file_of_64_mib_is_read() -> Tested<()> {
    let big = vec![0; MOST_INSIDE];
    let readouts = read_as("big.txt.gz", gzip(&big))?;
    assert_eq!(readouts, vec![listing("", &["big.txt"]), raw("big.txt", &big)]);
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
fn a_list_of_65536_names_is_whole() -> Tested<()> {
    let whole: Vec<&str> = [vec!["x.bin"; MOST_NAMES - 1], vec!["kept.txt"]].concat();
    assert_eq!(filled_with(MOST_NAMES - 1)?, vec![listing("", &whole), raw("kept.txt", b"Kept\n")]);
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
