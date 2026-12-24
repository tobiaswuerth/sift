use sift_proto::block::fits;
use sift_proto::readout::{Body, MOST_READ_NAME, MOST_READOUTS, Readout};
use sift_testkit::seeded::Seeded;

use crate::office::Tested;
use crate::tarred_kit::{
    BLOCK, NO_ARCHIVE, binary, file, gzip, header, long_name, member, octal, pax, plain, read_as, record, refusal_of,
    resealed, resized, tar,
};
use crate::zipped::{archive, listing, raw, refused};

const ROUNDS: u64 = 400;
const NO_SUM: &str = "a header does not add up";
const CUT: &str = "it ends inside an entry";
const MOST_NOTE: usize = 64 << 10;

fn torn(reason: &str) -> String {
    format!("{NO_ARCHIVE}: {reason}")
}

fn cut(mut bytes: Vec<u8>, to: usize) -> Vec<u8> {
    bytes.truncate(to);
    bytes
}

fn sample() -> Vec<u8> {
    plain(&[("a.txt", &[b'a'; 700]), ("b.txt", b"Beta\n")])
}

#[test]
fn a_header_with_a_wrong_checksum_refuses_the_file() -> Tested<()> {
    let mut bytes = sample();
    *bytes.get_mut(1536).ok_or("the second header")? ^= 1;
    assert_eq!(refusal_of("pack.tar", bytes)?, torn(NO_SUM));
    assert_eq!(refusal_of("pack.tar", b"not a tar at all".to_vec())?, torn(NO_SUM));
    Ok(())
}

#[test]
fn a_size_that_is_no_number_refuses_the_file() -> Tested<()> {
    let mut overflowing = binary(0);
    overflowing.get_mut(1..4).ok_or("the high bytes")?.copy_from_slice(&[1, 1, 1]);
    for field in [*b"0000000009 \0", *b"-1\0\0\0\0\0\0\0\0\0\0", overflowing] {
        let mut bytes = sample();
        resized(&mut bytes, 0, &field);
        assert_eq!(refusal_of("pack.tar", bytes)?, torn("an entry states no size"), "{field:?}");
    }
    Ok(())
}

#[test]
fn an_archive_cut_inside_a_header_an_entry_or_its_padding_refuses_the_file() -> Tested<()> {
    let cases = [(300, NO_SUM), (600, CUT), (1300, CUT), (1600, NO_SUM), (2100, CUT), (2500, CUT)];
    for (to, reason) in cases {
        assert_eq!(refusal_of("pack.tar", cut(sample(), to))?, torn(reason), "cut at {to}");
    }
    Ok(())
}

#[test]
fn an_archive_cut_inside_an_entry_that_is_not_read_refuses_the_file() -> Tested<()> {
    let bytes = cut(plain(&[("blob.bin", &[b'a'; 700])]), 900);
    assert_eq!(refusal_of("pack.tar", bytes)?, torn(CUT));
    let folder = cut(tar(&[member(b'5', b"d/", &[b'a'; 700])]), 900);
    assert_eq!(refusal_of("pack.tar", folder)?, torn(CUT));
    Ok(())
}

#[test]
fn an_archive_that_ends_after_a_whole_entry_without_the_empty_blocks_is_read() -> Tested<()> {
    let bytes = file("a.txt", b"Alpha\n");
    let expected = vec![listing("", &["a.txt"]), raw("a.txt", b"Alpha\n")];
    assert_eq!(read_as("pack.tar", bytes)?, expected);
    Ok(())
}

#[test]
fn a_long_name_is_read_up_to_64_kib_and_refused_beyond_or_when_cut() -> Tested<()> {
    let longest = "n".repeat(MOST_NOTE - 1);
    let read = read_as("pack.tar", tar(&[long_name(&longest), file("cut", b"1\n")]))?;
    assert_eq!(read, vec![listing("", &[&longest])]);
    let longer = tar(&[long_name(&"n".repeat(MOST_NOTE)), file("cut", b"1\n")]);
    assert_eq!(refusal_of("pack.tar", longer)?, torn("an entry's name is longer than is read"));
    let broken = cut(long_name(&"n".repeat(900)), BLOCK + 100);
    assert_eq!(refusal_of("pack.tar", broken)?, torn(CUT));
    Ok(())
}

#[test]
fn a_size_near_the_largest_number_refuses_the_file() -> Tested<()> {
    for size in [u64::MAX, u64::MAX - 100] {
        let mut bytes = sample();
        resized(&mut bytes, 0, &binary(size));
        assert_eq!(refusal_of("pack.tar", bytes)?, torn("an entry states a size beyond reading"), "{size}");
    }
    Ok(())
}

#[test]
fn a_tar_gz_with_a_wrong_checksum_after_its_last_entry_refuses_the_file() -> Tested<()> {
    let mut bytes = gzip(&sample());
    let at = bytes.len().checked_sub(8).ok_or("the checksum")?;
    *bytes.get_mut(at).ok_or("the checksum")? ^= 1;
    let reason = refusal_of("pack.tar.gz", bytes)?;
    assert_eq!(reason, torn("corrupt gzip stream does not have a matching checksum"));
    Ok(())
}

#[test]
fn a_gzip_cut_short_or_no_gzip_refuses_the_file() -> Tested<()> {
    let whole = gzip(&sample());
    for to in [200, 1000, 1700] {
        let reason = refusal_of("pack.tar.gz", cut(whole.clone(), to))?;
        assert_eq!(reason, torn("incomplete deflate stream"), "cut at {to}");
    }
    assert_eq!(refusal_of("pack.tgz", b"no gzip at all".to_vec())?, torn("invalid gzip header"));
    let other = gzip(&plain(&[("blob.bin", &[b'a'; 700])]));
    assert_eq!(refusal_of("pack.tgz", cut(other, 700))?, torn("incomplete deflate stream"));
    Ok(())
}

#[test]
fn a_damaged_gzip_of_one_file_refuses_it() -> Tested<()> {
    let mut wrong = gzip(b"# Notes\n");
    let at = wrong.len().checked_sub(8).ok_or("the checksum")?;
    *wrong.get_mut(at).ok_or("the checksum")? ^= 1;
    assert_eq!(
        refusal_of("notes.md.gz", wrong)?,
        "cannot be unpacked: corrupt gzip stream does not have a matching checksum"
    );
    let short = cut(gzip(b"# Notes\n"), 14);
    assert_eq!(refusal_of("notes.md.gz", short)?, "cannot be unpacked: incomplete deflate stream");
    assert_eq!(refusal_of("notes.md.gz", b"no gzip".to_vec())?, "cannot be unpacked: unexpected end of file");
    Ok(())
}

fn damaged(inner: &[u8]) -> Vec<u8> {
    let nested = plain(&[("deep.md", b"# Deep\n")]);
    let mut bytes = [file("a.txt", b"Alpha\n"), file("inner.tar", &nested), file("z.txt", inner)].concat();
    let last = bytes.len().saturating_sub(BLOCK * 2);
    if let Some(byte) = bytes.get_mut(last) {
        *byte ^= 1;
    }
    bytes
}

#[test]
fn a_damaged_tar_inside_is_refused_alone_and_what_was_read_of_it_stays() -> Tested<()> {
    let bad = damaged(b"Last\n");
    for name in ["bad.tar", "bad.tgz"] {
        let held = if name == "bad.tar" { bad.clone() } else { gzip(&bad) };
        let bytes = archive(&[(name, &held), ("kept.txt", b"Kept\n")])?;
        let within = |inner: &str| format!("{name}/{inner}");
        let expected = vec![
            listing("", &[name, "kept.txt"]),
            refused(name, &torn(NO_SUM)),
            raw(&within("a.txt"), b"Alpha\n"),
            listing(&within("inner.tar"), &["deep.md"]),
            raw(&within("inner.tar/deep.md"), b"# Deep\n"),
            raw("kept.txt", b"Kept\n"),
        ];
        assert_eq!(read_as("pack.zip", bytes)?, expected, "{name}");
        let tarred = plain(&[(name, &held), ("kept.txt", b"Kept\n")]);
        assert_eq!(read_as("pack.tar", tarred)?, expected, "{name} in a tar");
    }
    Ok(())
}

#[test]
fn a_damaged_gzip_inside_is_refused_alone_and_nothing_of_it_stays() -> Tested<()> {
    let short = cut(gzip(b"# Notes\n"), 14);
    let bytes = plain(&[("n.md.gz", &short), ("kept.txt", b"Kept\n")]);
    let expected = vec![
        listing("", &["n.md.gz", "kept.txt"]),
        refused("n.md.gz", "cannot be unpacked: incomplete deflate stream"),
        raw("kept.txt", b"Kept\n"),
    ];
    assert_eq!(read_as("pack.tar", bytes)?, expected);
    Ok(())
}

fn outside(name: &str) -> String {
    format!("the archive holds an entry outside its folder: `{name}`")
}

#[test]
fn an_entry_outside_the_folder_of_a_tar_is_refused_alone() -> Tested<()> {
    let cases = [
        ("../x.txt", "../x.txt"),
        ("./../x.txt", "../x.txt"),
        ("/abs.txt", "/abs.txt"),
        ("a\\..\\x.txt", "a\\..\\x.txt"),
    ];
    for (name, shown) in cases {
        let bytes = plain(&[(name, b"Out\n"), ("kept.txt", b"Kept\n")]);
        let expected =
            vec![listing("", &[shown, "kept.txt"]), refused(shown, &outside(shown)), raw("kept.txt", b"Kept\n")];
        assert_eq!(read_as("pack.tar", bytes)?, expected, "{name}");
    }
    Ok(())
}

#[test]
fn a_name_with_a_colon_in_a_tar_is_a_name_like_any_other() -> Tested<()> {
    let bytes = plain(&[("2026-03-10T09:30:00.txt", b"Log\n")]);
    let expected = vec![listing("", &["2026-03-10T09:30:00.txt"]), raw("2026-03-10T09:30:00.txt", b"Log\n")];
    assert_eq!(read_as("pack.tar", bytes)?, expected);
    Ok(())
}

#[test]
fn an_entry_without_a_name_is_passed_over() -> Tested<()> {
    let bytes = plain(&[("./", b"Out\n"), ("kept.txt", b"Kept\n")]);
    assert_eq!(read_as("pack.tar", bytes)?, vec![listing("", &["kept.txt"]), raw("kept.txt", b"Kept\n")]);
    Ok(())
}

#[test]
fn a_stated_name_outside_the_folder_is_refused_alone() -> Tested<()> {
    let read = |members: &[Vec<u8>], name: &str| -> Tested<()> {
        let bytes = tar(&[members, &[file("kept.txt", b"Kept\n")]].concat());
        let expected =
            vec![listing("", &[name, "kept.txt"]), refused(name, &outside(name)), raw("kept.txt", b"Kept\n")];
        assert_eq!(read_as("pack.tar", bytes)?, expected, "{name}");
        Ok(())
    };
    read(&[long_name("../long.txt"), file("fine.txt", b"1\n")], "../long.txt")?;
    read(&[pax(&record("path", "/stated.txt")), file("fine.txt", b"1\n")], "/stated.txt")?;
    read(&[header(b"x.txt", b'0', &octal(0), b"..")], "../x.txt")
}

fn drawn(random: &mut Seeded, bound: usize) -> usize {
    usize::try_from(random.below(u64::try_from(bound).unwrap_or(1))).unwrap_or(0)
}

fn hostile(random: &mut Seeded, round: u64, valid: &[u8]) -> Vec<u8> {
    let mut bytes = valid.to_vec();
    let at = drawn(random, bytes.len());
    match round.checked_rem(4) {
        Some(0) => {
            if let Some(byte) = bytes.get_mut(at) {
                *byte ^= u8::try_from(random.below(255)).unwrap_or(0).saturating_add(1);
            }
            let block = at.saturating_sub(at.checked_rem(BLOCK).unwrap_or(0));
            if random.below(2) == 0 {
                resealed(&mut bytes, block);
            }
        }
        Some(1) => bytes.truncate(at),
        Some(2) => {
            let from = drawn(random, valid.len());
            let length = drawn(random, 1200);
            let part = valid.get(from..valid.len().min(from.saturating_add(length))).unwrap_or_default();
            bytes.splice(at..at, part.iter().copied());
        }
        _ => {
            let headers: Vec<usize> = (0..valid.len())
                .step_by(BLOCK)
                .filter(|start| valid.get(start.saturating_add(257)..start.saturating_add(262)) == Some(b"ustar"))
                .collect();
            let start = headers.get(drawn(random, headers.len())).copied().unwrap_or(0);
            let huge = [u64::MAX, u64::MAX.saturating_sub(random.below(600)), 1 << 62, 9 << 30, random.draw()];
            let size = huge.get(drawn(random, huge.len())).copied().unwrap_or(0);
            resized(&mut bytes, start, &binary(size));
        }
    }
    bytes
}

fn bounded(readout: &Readout) -> bool {
    let named = readout.name.len() <= usize::try_from(MOST_READ_NAME).unwrap_or(0);
    named
        && match &readout.body {
            Body::Blocks(pieces) => fits(pieces),
            Body::Raw(bytes) => bytes.len() <= 64 << 20,
            Body::Refused(reason) | Body::Unread(reason) => !reason.is_empty(),
        }
}

fn sound(result: Tested<Vec<Readout>>) -> bool {
    match result {
        Ok(readouts) => {
            u64::try_from(readouts.len()).unwrap_or(u64::MAX) <= MOST_READOUTS && readouts.iter().all(bounded)
        }
        Err(reason) => !reason.to_string().is_empty(),
    }
}

#[test]
fn hostile_tar_and_gzip_files_are_read_or_refused() -> Tested<()> {
    let mut random = Seeded::new(0x7461_7201);
    let inner = plain(&[("deep.txt", b"Deep words\n")]);
    let zipped = archive(&[("z.txt", b"Zipped\n")])?;
    let valid = tar(&[
        file("notes.txt", &[b'n'; 900]),
        long_name(&"long/".repeat(30)),
        file("cut", b"1\n"),
        pax(&record("path", "stated.md")),
        file("cut", b"2\n"),
        member(b'5', b"d/", b""),
        file("inner.tar", &inner),
        file("in.zip", &zipped),
        file("n.md.gz", &gzip(b"# N\n")),
    ]);
    let mut found = Vec::new();
    for round in 0..ROUNDS {
        let bytes = hostile(&mut random, round, &valid);
        let (name, sent) = match round.checked_rem(12) {
            Some(4..=7) => ("pack.tar.gz", gzip(&bytes)),
            Some(8..) => ("pack.tgz", hostile(&mut random, round % 3, &gzip(&valid))),
            _ => ("pack.tar", bytes),
        };
        if !sound(read_as(name, sent)) {
            found.push(round);
        }
    }
    assert_eq!(found, Vec::<u64>::new());
    Ok(())
}
