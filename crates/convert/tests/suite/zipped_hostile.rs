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
fn an_archive_naming_an_entry_twice_is_refused() -> Tested<()> {
    let bytes = archive(&[("a.txX", b"One\n"), ("a.txt", b"Two\n")])?;
    let reason = refusal(replaced(bytes, b"a.txX", b"a.txt"))?;
    assert_eq!(reason, "the archive names one entry twice");
    Ok(())
}

#[test]
fn an_archive_naming_an_entry_twice_in_different_case_is_refused() -> Tested<()> {
    let reason = refusal(archive(&[("Notes.txt", b"One\n"), ("notes.TXT", b"Two\n")])?)?;
    assert_eq!(reason, "the archive names one entry twice");
    Ok(())
}

#[test]
fn an_archive_with_an_entry_outside_its_folder_is_refused() -> Tested<()> {
    let reason = refusal(archive(&[("kept.txt", b"Kept\n"), ("../x.txt", b"Out\n")])?)?;
    assert_eq!(reason, "the archive holds an entry outside its folder: `../x.txt`");
    Ok(())
}

#[test]
fn an_archive_with_too_many_entries_is_refused() -> Tested<()> {
    let names: Vec<String> = (0..4097).map(|index| format!("n{index}.bin")).collect();
    let entries: Vec<(&str, &[u8])> = names.iter().map(|name| (name.as_str(), b"".as_slice())).collect();
    let reason = refusal(archive(&entries)?)?;
    assert_eq!(reason, "the archive holds 4097 entries, more than the converter reads");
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
