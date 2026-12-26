use tempfile::tempdir;
use xtask::leaks::{UNREWRITTEN, Unwelcome, faults};
use xtask::private::{LISTED, Spared};

use crate::{Tested, put};

fn sought(words: &[&str], open: &[usize], folders: &[&str]) -> Unwelcome {
    let owned = |texts: &[&str]| texts.iter().map(|text| (*text).to_owned()).collect();
    Unwelcome { words: owned(words), open: open.to_vec(), folders: owned(folders) }
}

fn wide(text: &str) -> Vec<u8> {
    text.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

fn named(count: usize, first: &str) -> String {
    format!("bin/sift names a folder of this machine {count} times, first `{first}`: {UNREWRITTEN}")
}

#[test]
fn a_program_that_holds_the_home_of_its_builder_is_named_with_what_lies_behind_it() {
    let clean = sought(&["hidden name"], &[], &[]);
    let program =
        b"\x00\x01C:\\Users\\ada\\.cargo\\registry\\harbor-1.0.0\\src\\lib.rs\x00\x02/home/ada/.cargo/one.rs\x00";
    assert_eq!(faults("bin/sift", program, &clean), [named(2, ".cargo/registry/harbor-1.0.0/src/lib.rs")]);
    let doubled = b"C:\\\\Users\\\\ada\\\\.rustup\\\\core.rs";
    assert_eq!(faults("bin/sift", doubled, &clean), [named(1, ".rustup/core.rs")]);
    assert_eq!(faults("bin/sift", b"\x00/rustc/library/core.rs /cargo\\registry\x00", &clean), Vec::<String>::new());
}

#[test]
fn a_path_in_wide_letters_is_found_at_an_even_and_at_an_odd_place() {
    let clean = sought(&["hidden name"], &[], &[]);
    let path = wide("C:\\Users\\ada\\harbor.c");
    for before in [&b""[..], b"\x01", b"\xff\x00\x07"] {
        let program = [before, path.as_slice(), b"\x00\x00"].concat();
        assert_eq!(faults("bin/sift", &program, &clean), [named(1, "harbor.c")], "{before:?}");
    }
}

#[test]
fn a_folder_of_the_build_that_lies_in_no_home_is_found_however_its_slashes_and_letters_are_written() {
    let build = sought(&["hidden name"], &[], &["Q:\\Work\\one"]);
    for spelled in ["q:\\work\\one\\src\\lib.rs", "Q:/Work/one/src/lib.rs", "Q:\\\\Work\\\\one\\\\src\\\\lib.rs"] {
        assert_eq!(faults("bin/sift", spelled.as_bytes(), &build), [named(1, "/src/lib.rs")], "{spelled}");
    }
    let homely = sought(&["hidden name"], &[], &["C:\\Users\\ada\\.cargo"]);
    assert_eq!(faults("bin/sift", b"C:\\Users\\ada\\.cargo\\one.rs", &homely), [named(1, ".cargo/one.rs")]);
}

#[test]
fn a_private_word_in_a_program_is_named_unless_a_public_source_holds_it() {
    let words = ["hidden name", "harbor-account"];
    let program = b"\x00by Hidden Name, from harbor-account/one\x00";
    let private = |number: usize| format!("bin/sift holds private word {number} {LISTED}");
    assert_eq!(faults("bin/sift", program, &sought(&words, &[], &[])), [private(1), private(2)]);
    assert_eq!(faults("bin/sift", program, &sought(&words, &[2], &[])), [private(1)]);
    let spelled = wide("Hidden Name");
    assert_eq!(faults("bin/sift", &spelled, &sought(&words, &[], &[])), [private(1)]);
}

#[test]
fn the_notices_are_searched_for_folders_alone_since_they_are_texts_that_others_published() {
    let words = sought(&["hidden name"], &[], &[]);
    assert_eq!(faults("target/package/NOTICES.txt", b"Copyright Hidden Name", &words), Vec::<String>::new());
    let traced = faults("NOTICES.txt", b"see /home/ada/notes", &words);
    assert_eq!(traced.len(), 1);
}

#[test]
fn the_word_that_a_public_source_names_is_open_and_that_of_the_licence_is_not() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    crate::repository(root)?;
    let public = |file| [Spared { file, word: "3b97f48fc21540a1659dc30a4a26464e" }];
    let read =
        |file| Unwelcome::read(root, &public(file), vec!["/fictional".to_owned()]).map_err(|error| error.to_string());
    assert_eq!(read("LICENSE").err().as_deref(), Some(xtask::private::MISSING));
    put(root, ".git/info/private", "harbor-account\nhidden name\n")?;
    assert_eq!(read("LICENSE")?.open, [0_usize; 0]);
    let source = read("crates/one/src/table.rs")?;
    assert_eq!((source.open, source.folders), (vec![2], vec!["/fictional".to_owned()]));
    assert_eq!(source.words, ["harbor-account", "hidden name"]);
    Ok(())
}
