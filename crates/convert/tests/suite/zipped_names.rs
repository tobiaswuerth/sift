use crate::office::Tested;
use crate::zipped::{archive, listing, raw, read, refusal, refused};
use crate::zipped_hostile::replaced;

#[test]
fn a_name_without_the_utf8_flag_that_is_no_utf8_is_read_by_code_page_437() -> Tested<()> {
    let bytes = replaced(archive(&[("nXtze.txt", b"Use\n")])?, b"X", &[0x81]);
    assert_eq!(read(bytes)?, vec![listing("", &["nütze.txt"]), raw("nütze.txt", b"Use\n")]);
    Ok(())
}

#[test]
fn a_name_without_the_utf8_flag_that_is_utf8_is_read_as_utf8() -> Tested<()> {
    let bytes = replaced(archive(&[("nXXtze.txt", b"Use\n")])?, b"XX", "ü".as_bytes());
    assert_eq!(read(bytes)?, vec![listing("", &["nütze.txt"]), raw("nütze.txt", b"Use\n")]);
    Ok(())
}

#[test]
fn two_names_that_read_alike_in_different_encodings_are_refused_as_one_named_twice() -> Tested<()> {
    let bytes = archive(&[("aX.txt", b"One\n"), ("aYY.txt", b"Two\n")])?;
    let broken = replaced(replaced(bytes, b"X", &[0x81]), b"YY", "ü".as_bytes());
    assert_eq!(refusal(broken)?, "the archive names one entry twice");
    Ok(())
}

#[test]
fn a_name_in_code_page_437_that_leaves_its_folder_is_refused_alone() -> Tested<()> {
    let bytes = replaced(archive(&[("../X.txt", b"Out\n")])?, b"X", &[0x81]);
    let name = "../\u{fc}.txt";
    let reason = format!("the archive holds an entry outside its folder: `{name}`");
    assert_eq!(read(bytes)?, vec![listing("", &[name]), refused(name, &reason)]);
    Ok(())
}
