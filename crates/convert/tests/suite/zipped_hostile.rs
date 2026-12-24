use crate::office::{Tested, convert};
use crate::zipped::{archive, listing, packed, raw, read, refusal, refused};

pub(crate) fn replaced(mut bytes: Vec<u8>, from: &[u8], to: &[u8]) -> Vec<u8> {
    let mut at = 0_usize;
    while let Some(found) = bytes.get(at..).and_then(|rest| rest.windows(from.len()).position(|part| part == from)) {
        let start = at.saturating_add(found);
        if let Some(part) = bytes.get_mut(start..start.saturating_add(from.len())) {
            part.copy_from_slice(to);
        }
        at = start.saturating_add(from.len());
    }
    bytes
}

fn directory(count: u32) -> Tested<Vec<u8>> {
    let mut bytes = b"PK\x03\x04\x14\0".to_vec();
    bytes.resize(30, 0);
    let begun = u64::try_from(bytes.len())?;
    for number in 0..count {
        let mut entry = b"PK\x01\x02\x14\0\x14\0".to_vec();
        entry.resize(46, 0);
        let entry = patched(entry, 28, &8_u16.to_le_bytes())?;
        bytes.extend(entry);
        bytes.extend(format!("{number:08}").bytes());
    }
    let size = u64::try_from(bytes.len())?.saturating_sub(begun);
    let end = u64::try_from(bytes.len())?;
    bytes.extend(b"PK\x06\x06");
    for field in [44_u64, 0x2d_002d, 0, u64::from(count), u64::from(count), size, begun] {
        bytes.extend(field.to_le_bytes());
    }
    let wide = bytes.split_off(usize::try_from(end)?);
    let wide = [wide.get(..16).unwrap_or_default(), wide.get(20..).unwrap_or_default()].concat();
    bytes.extend(wide);
    bytes.extend(b"PK\x06\x07\0\0\0\0");
    bytes.extend(end.to_le_bytes());
    bytes.extend(1_u32.to_le_bytes());
    bytes.extend(b"PK\x05\x06\0\0\0\0");
    bytes.extend([0xff; 12]);
    bytes.extend([0; 2]);
    Ok(bytes)
}

pub(crate) fn first_at(bytes: &[u8], pattern: &[u8]) -> Tested<usize> {
    Ok(bytes.windows(pattern.len()).position(|part| part == pattern).ok_or("the pattern")?)
}

pub(crate) fn patched(mut bytes: Vec<u8>, at: usize, with: &[u8]) -> Tested<Vec<u8>> {
    bytes.get_mut(at..at.saturating_add(with.len())).ok_or("the place")?.copy_from_slice(with);
    Ok(bytes)
}

#[test]
fn bytes_that_are_no_zip_are_refused_as_no_readable_archive() -> Tested<()> {
    let reason = refusal(b"not a zip at all".to_vec())?;
    assert_eq!(reason.split(':').next(), Some("the file is not a readable archive"));
    Ok(())
}

#[test]
fn a_damaged_word_file_inside_is_refused_alone_with_the_readers_reason() -> Tested<()> {
    let reason = convert("bad.docx", b"damaged".to_vec()).err().ok_or("a refusal")?.to_string();
    let bytes = archive(&[("bad.docx", b"damaged"), ("kept.txt", b"Kept\n")])?;
    let expected =
        vec![listing("", &["bad.docx", "kept.txt"]), refused("bad.docx", &reason), raw("kept.txt", b"Kept\n")];
    assert_eq!(read(bytes)?, expected);
    assert_eq!(reason.split(':').next(), Some("the file is not a readable archive"));
    Ok(())
}

#[test]
fn a_damaged_zip_inside_is_refused_alone_and_the_other_files_are_read() -> Tested<()> {
    let reason = refusal(b"damaged".to_vec())?;
    let bytes = archive(&[("bad.zip", b"damaged"), ("kept.txt", b"Kept\n")])?;
    let expected = vec![listing("", &["bad.zip", "kept.txt"]), refused("bad.zip", &reason), raw("kept.txt", b"Kept\n")];
    assert_eq!(read(bytes)?, expected);
    Ok(())
}

#[test]
fn of_an_entry_that_an_archive_names_twice_the_later_one_stands_as_an_unpacker_leaves_it() -> Tested<()> {
    let bytes = archive(&[("a.txX", b"One\n"), ("b.txt", b"B\n"), ("a.txt", b"Two\n")])?;
    let expected = vec![listing("", &["a.txt", "b.txt"]), raw("a.txt", b"Two\n"), raw("b.txt", b"B\n")];
    assert_eq!(read(replaced(bytes, b"a.txX", b"a.txt"))?, expected);
    Ok(())
}

#[test]
fn names_that_differ_only_in_case_are_two_files() -> Tested<()> {
    let bytes = archive(&[("notes.TXT", b"Two\n"), ("Notes.txt", b"One\n"), ("a.txt", b"A\n")])?;
    let expected = vec![
        listing("", &["a.txt", "Notes.txt", "notes.TXT"]),
        raw("a.txt", b"A\n"),
        raw("Notes.txt", b"One\n"),
        raw("notes.TXT", b"Two\n"),
    ];
    assert_eq!(read(bytes)?, expected);
    Ok(())
}

#[test]
fn an_entry_outside_the_folder_of_an_archive_is_refused_alone() -> Tested<()> {
    let bytes = archive(&[("../x.txt", b"Out\n"), ("/abs.txt", b"Out\n"), ("kept.txt", b"Kept\n")])?;
    let outside = |name: &str| refused(name, &format!("the archive holds an entry outside its folder: `{name}`"));
    let expected = vec![
        listing("", &["../x.txt", "/abs.txt", "kept.txt"]),
        outside("../x.txt"),
        outside("/abs.txt"),
        raw("kept.txt", b"Kept\n"),
    ];
    assert_eq!(read(bytes)?, expected);
    Ok(())
}

#[test]
fn a_name_with_a_colon_is_a_name_like_any_other() -> Tested<()> {
    let bytes = archive(&[("2026-03-10T09:30:00.txt", b"Log\n")])?;
    assert_eq!(read(bytes)?, [listing("", &["2026-03-10T09:30:00.txt"]), raw("2026-03-10T09:30:00.txt", b"Log\n")]);
    Ok(())
}

#[test]
fn an_archive_of_more_entries_than_files_are_read_at_once_is_read_for_what_it_holds() -> Tested<()> {
    let mut names: Vec<String> = (0..5000).map(|index| format!("n{index:04}.bin")).collect();
    names.push("notes.txt".to_owned());
    let entries: Vec<(&str, &[u8])> = names.iter().map(|name| (name.as_str(), b"x".as_slice())).collect();
    let listed: Vec<&str> = names.iter().map(String::as_str).collect();
    assert_eq!(read(archive(&entries)?)?, [listing("", &listed), raw("notes.txt", b"x")]);
    Ok(())
}

#[test]
fn an_archive_with_too_many_entries_is_refused() -> Tested<()> {
    let most = 65_536_u32;
    for (count, refused) in [(most, false), (most + 1, true)] {
        let reason = read(directory(count)?).err().map(|fault| fault.to_string());
        let expected = format!("the archive holds {count} entries, more than the converter reads");
        assert_eq!(reason, refused.then_some(expected), "{count}");
    }
    Ok(())
}

#[test]
fn an_entry_whose_name_claims_utf8_and_is_not_is_read_by_code_page_437() -> Tested<()> {
    let bytes = archive(&[("\u{e9}.txt", b"Hidden\n"), ("kept.txt", b"Kept\n")])?;
    assert_eq!(bytes.get(6..8), Some([0x00, 0x08].as_slice()));
    let broken = replaced(bytes, "\u{e9}".as_bytes(), &[0x81, 0x81]);
    let expected = vec![listing("", &["kept.txt", "üü.txt"]), raw("kept.txt", b"Kept\n"), raw("üü.txt", b"Hidden\n")];
    assert_eq!(read(broken)?, expected);
    Ok(())
}

#[test]
fn an_entry_whose_header_disagrees_with_the_directory_is_refused_alone() -> Tested<()> {
    let bytes = archive(&[("a.txt", b"Alpha\n"), ("b.txt", b"Beta\n")])?;
    let at = first_at(&bytes, b"a.txt")?;
    let broken = patched(bytes, at, b"a.txu")?;
    let readouts = read(broken)?;
    let reason = "the archive entry `a.txt` cannot be read: invalid Zip archive: header inconsistency detected: \
                  Local file header filename mismatch (does not match central directory)";
    assert_eq!(readouts, vec![listing("", &["a.txt", "b.txt"]), refused("a.txt", reason), raw("b.txt", b"Beta\n")]);
    Ok(())
}

#[test]
fn an_entry_that_fails_its_checksum_is_refused_alone() -> Tested<()> {
    let stored = packed(zip::CompressionMethod::Stored, &[("a.txt", b"hello world"), ("b.txt", b"Beta\n")])?;
    let at = first_at(&stored, b"hello world")?;
    let broken = patched(stored, at, b"jello world")?;
    let readouts = read(broken)?;
    let expected = vec![
        listing("", &["a.txt", "b.txt"]),
        refused("a.txt", "cannot be unpacked: Invalid checksum"),
        raw("b.txt", b"Beta\n"),
    ];
    assert_eq!(readouts, expected);
    Ok(())
}

#[test]
fn an_entry_that_claims_more_than_half_a_gibibyte_is_refused_alone() -> Tested<()> {
    let bytes = archive(&[("a.txt", b"Alpha\n"), ("b.txt", b"Beta\n")])?;
    let size = 0x2580_0000_u32.to_le_bytes();
    let local = first_at(&bytes, &[0x50, 0x4b, 0x03, 0x04])?;
    let central = first_at(&bytes, &[0x50, 0x4b, 0x01, 0x02])?;
    let broken = patched(patched(bytes, local.saturating_add(22), &size)?, central.saturating_add(24), &size)?;
    let reason = "the archive entry `a.txt` unpacks to a size larger than the converter reads";
    let expected = vec![listing("", &["a.txt", "b.txt"]), refused("a.txt", reason), raw("b.txt", b"Beta\n")];
    assert_eq!(read(broken)?, expected);
    Ok(())
}
