use std::fs;
use std::path::{Path, PathBuf};

use tempfile::tempdir;
use xtask::notices::{Beside, GARBLED, IDLE_LATIN, LATIN, Latin, Shipped, notices};
use xtask::seal::hashed;
use xtask::steps::PARCEL;

use crate::lapses::kept;
use crate::{Tested, put};

const SIGNED: &[u8] = b"copyright \xa9 1996 The lantern makers, Jos\xe9\r\n";

fn listed(holder: &'static str, file: &'static str, bytes: &[u8]) -> Latin {
    Latin { holder, file, hash: kept(hashed(bytes)) }
}

fn written(root: &Path, latin: &[Latin]) -> Result<String, Vec<String>> {
    let texts = [root.join("beside/LICENSE"), root.join("beside/licenses/type.txt")];
    let beside = [Beside { name: "Beacon", version: "7", texts: &texts }];
    let lantern = Shipped {
        name: "lantern".to_owned(),
        version: "2.1.0".to_owned(),
        licence: "MIT".to_owned(),
        folder: root.join("lantern"),
        stated: None,
    };
    notices(&root.join("own/LICENSE"), &[lantern], &beside, latin)
}

fn laid(root: &Path) -> std::io::Result<[PathBuf; 2]> {
    put(root, "own/LICENSE", "sift terms\n")?;
    put(root, "beside/LICENSE", "beacon terms\n")?;
    put(root, "beside/licenses/type.txt", "type terms\n")?;
    put(root, "lantern/LICENSE", "lantern terms\n")?;
    Ok([root.join("beside/licenses/type.txt"), root.join("lantern/LICENSE")])
}

fn garbled(root: &Path, bytes: &[u8]) -> String {
    format!("Beacon 7 in {}: type.txt {GARBLED} (its hash is {})", root.join("beside/LICENSE").display(), hashed(bytes))
}

#[test]
fn a_text_listed_as_latin_1_is_quoted_with_the_letters_it_means() -> Tested {
    let folder = tempdir()?;
    let [kind, lantern] = laid(folder.path())?;
    fs::write(kind, SIGNED)?;
    fs::write(lantern, SIGNED)?;
    let latin = [listed("Beacon", "type.txt", SIGNED), listed("lantern", "LICENSE", SIGNED)];
    let text = written(folder.path(), &latin).map_err(|faults| faults.join("; "))?;
    let meant = "copyright \u{a9} 1996 The lantern makers, Jos\u{e9}\n";
    assert_eq!(text.matches(meant).count(), 2);
    assert_eq!(text.matches(char::REPLACEMENT_CHARACTER).count(), 0);
    Ok(())
}

#[test]
fn a_text_is_read_as_latin_1_only_by_an_entry_with_its_holder_its_name_and_its_hash() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    let [kind, _] = laid(root)?;
    fs::write(kind, SIGNED)?;
    let others = [
        listed("lantern", "type.txt", SIGNED),
        listed("Beacon", "LICENSE", SIGNED),
        listed("Beacon", "type.txt", b"copyright \xa9 1997"),
    ];
    for other in others {
        let unread = format!("{} {} {IDLE_LATIN}", other.holder, other.file);
        assert_eq!(written(root, &[other]), Err(vec![garbled(root, SIGNED), unread]));
    }
    Ok(())
}

#[test]
fn an_entry_whose_text_is_utf_8_or_gone_is_a_fault() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    laid(root)?;
    let entries = [listed("Beacon", "type.txt", b"type terms\n"), listed("Beacon", "gone.txt", SIGNED)];
    let unread = ["type.txt", "gone.txt"].map(|file| format!("Beacon {file} {IDLE_LATIN}"));
    assert_eq!(written(root, &entries), Err(unread.to_vec()));
    Ok(())
}

#[test]
fn bytes_that_latin_1_leaves_to_control_signs_are_no_latin_1_even_where_listed() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    for foreign in [b"the \x80 sign", b"the \x9f sign"] {
        let [kind, _] = laid(root)?;
        fs::write(kind, foreign)?;
        let unread = format!("Beacon type.txt {IDLE_LATIN}");
        assert_eq!(written(root, &[listed("Beacon", "type.txt", foreign)]), Err(vec![garbled(root, foreign), unread]));
    }
    let [kind, _] = laid(root)?;
    fs::write(kind, b"the \xa0 sign")?;
    let text = written(root, &[listed("Beacon", "type.txt", b"the \xa0 sign")]).map_err(|faults| faults.join("; "))?;
    assert_eq!(text.matches("the \u{a0} sign").count(), 1);
    Ok(())
}

#[test]
fn the_package_knows_the_one_text_of_the_pdf_library_that_is_latin_1() {
    let known: Vec<[&str; 2]> = PARCEL.latin.iter().map(|one| [one.holder, one.file]).collect();
    assert_eq!(known, [["PDFium", "freetype.txt"]]);
    assert_eq!(PARCEL.latin.len(), LATIN.len());
}
