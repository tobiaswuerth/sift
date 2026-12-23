use crate::office::{Tested, paragraph, word};
use crate::zipped::{archive, listing, raw, read, refusal, refused};

const MOST_INSIDE: usize = 64 << 20;
const MOST_NAME: usize = 1 << 10;
const FILES_EACH: usize = 2100;

fn names(count: usize) -> Vec<String> {
    (0..count).map(|index| format!("note{index}.txt")).collect()
}

#[test]
fn an_inner_file_one_byte_over_64_mib_is_refused_alone() -> Tested<()> {
    let big = vec![b' '; MOST_INSIDE + 1];
    let bytes = archive(&[("big.txt", &big), ("kept.txt", b"Kept\n")])?;
    let expected = vec![
        listing("", &["big.txt", "kept.txt"]),
        refused("big.txt", "is larger than 64 MiB: unpack it"),
        raw("kept.txt", b"Kept\n"),
    ];
    assert_eq!(read(bytes)?, expected);
    Ok(())
}

#[test]
fn an_inner_file_of_exactly_64_mib_is_read() -> Tested<()> {
    let big = vec![b' '; MOST_INSIDE];
    let readouts = read(archive(&[("big.txt", &big)])?)?;
    assert_eq!(readouts, vec![listing("", &["big.txt"]), raw("big.txt", &big)]);
    Ok(())
}

#[test]
fn a_path_inside_longer_than_1024_bytes_is_listed_and_not_read() -> Tested<()> {
    let fits = format!("{}.txt", "a".repeat(MOST_NAME - 4));
    let long = format!("{}.txt", "b".repeat(MOST_NAME - 3));
    let bytes = archive(&[(&fits, b"Fits\n"), (&long, b"Long\n")])?;
    let expected = vec![listing("", &[&fits, &long]), raw(&fits, b"Fits\n")];
    assert_eq!(read(bytes)?, expected);
    Ok(())
}

#[test]
fn more_than_128_mib_of_text_in_all_refuses_the_whole_file() -> Tested<()> {
    let big = vec![b' '; MOST_INSIDE];
    let bytes = archive(&[("one.txt", &big), ("two.txt", &big)])?;
    assert_eq!(refusal(bytes)?, "holds more text than is read at once: unpack it");
    Ok(())
}

#[test]
fn more_than_4096_readouts_refuse_the_whole_file() -> Tested<()> {
    let names = names(FILES_EACH);
    let entries: Vec<(&str, &[u8])> = names.iter().map(|name| (name.as_str(), b"x".as_slice())).collect();
    let inner = archive(&entries)?;
    let bytes = archive(&[("one.zip", &inner), ("two.zip", &inner)])?;
    assert_eq!(refusal(bytes)?, "holds more files than are read at once: unpack it");
    Ok(())
}

#[test]
fn exactly_4096_readouts_are_read() -> Tested<()> {
    let names = names(4095);
    let entries: Vec<(&str, &[u8])> = names.iter().map(|name| (name.as_str(), b"x".as_slice())).collect();
    let readouts = read(archive(&entries)?)?;
    assert_eq!(readouts.len(), 4096);
    Ok(())
}

#[test]
fn a_file_inside_whose_reason_is_long_is_refused_alone_with_the_start_of_the_reason() -> Tested<()> {
    let odd = word(&paragraph(&format!("&{};", "é".repeat(MOST_NAME))))?;
    let whole = format!("the XML names an entity `{}", "é".repeat(MOST_NAME));
    let kept = whole.get(..whole.floor_char_boundary(MOST_NAME - "…".len())).ok_or("a start")?;
    let bytes = archive(&[("kept.txt", b"Kept\n"), ("odd.docx", &odd)])?;
    let expected = vec![
        listing("", &["kept.txt", "odd.docx"]),
        raw("kept.txt", b"Kept\n"),
        refused("odd.docx", &format!("{kept}…")),
    ];
    assert_eq!(read(bytes)?, expected);
    Ok(())
}
