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

fn found(program: &[u8], words: &[&str]) -> Vec<usize> {
    let told = faults("bin/sift", program, &sought(words, &[], &[]));
    let private = |number: &usize| told.contains(&format!("bin/sift holds private word {number} {LISTED}"));
    let numbers: Vec<usize> = (1..=words.len()).filter(private).collect();
    assert_eq!(numbers.len(), told.len(), "{told:?}");
    numbers
}

fn everywhere(text: &str) -> [Vec<u8>; 3] {
    let spelled = wide(text);
    [
        [b"\x01\x00", text.as_bytes(), b"\x00\x02"].concat(),
        [b"\x01\x00\x00", &*spelled, b"\x00\x00"].concat(),
        [b"\x4e\x9f\x00", &*spelled, b"\x4e\x9f"].concat(),
    ]
}

const WHOLE: &[&str] = &[
    "hidden",
    "HIDDEN",
    "Q:/work/hidden/one.rs",
    "by hidden, 1996",
    "write to hidden@example.org",
    "one_hidden_two",
    "oneHiddenTwo",
    "HiddenTwo",
    "one-Hidden",
    "7.hidden.9",
    "unhidden or hidden",
];
const CHANCE: &[&str] = &[
    "unhidden",
    "hiddenness",
    "OnehiddenTwo",
    "Hidden7",
    "7hidden",
    "hid den",
    "oneHIDDENtwo",
    "h_idden",
    "HIDDENTwo",
];

#[test]
fn a_private_word_counts_in_a_program_where_it_stands_as_a_whole_word_narrow_or_wide() {
    for text in WHOLE {
        let read = everywhere(text).map(|program| found(&program, &["hidden"]));
        assert_eq!(read, [vec![1], vec![1], vec![1]], "{text}");
    }
    for text in CHANCE {
        let read = everywhere(text).map(|program| found(&program, &["hidden"]));
        assert_eq!(read, [const { Vec::<usize>::new() }; 3], "{text}");
    }
}

#[test]
fn the_end_of_one_name_and_the_start_of_the_next_make_no_word_and_one_whole_place_is_enough() {
    let laid = "UnreachableGrapeHarborLantern";
    let words = ["peharb", "grape", "harborlantern", "eh", "lantern", "unreach"];
    assert_eq!(everywhere(laid).map(|program| found(&program, &words)), [vec![2, 3, 5], vec![2, 3, 5], vec![2, 3, 5]]);
    assert_eq!(found(b"\x00peharbor grapeharb\x00to peharb now\x00", &words), [1]);
}

#[test]
fn an_entry_of_several_words_is_found_whole_and_only_where_both_its_ends_are_whole() {
    let words = ["hidden name", "hidden.name", "ada@harbor.example", "\\hidden\\"];
    let laid = "of Hidden Name; hidden.name=1; <ada@harbor.example> Q:\\hidden\\one";
    assert_eq!(
        everywhere(laid).map(|program| found(&program, &words)),
        [vec![1, 2, 3, 4], vec![1, 2, 3, 4], vec![1, 2, 3, 4]]
    );
    let parted = "unhidden name; hidden.names; hidden  name; granada@harbor.example";
    assert_eq!(everywhere(parted).map(|program| found(&program, &words)), [const { Vec::<usize>::new() }; 3]);
}

#[test]
fn letters_with_marks_are_read_narrow_and_wide_and_a_word_in_other_letters_is_sought_everywhere() {
    let words = ["j\u{f6}rgsen", "\u{4e2d}\u{6587}"];
    for text in ["Q:/work/J\u{f6}rgsen/one", "J\u{d6}RGSEN", "oneJ\u{f6}rgsen", "\u{c4}\u{f6} j\u{f6}rgsen now"] {
        assert_eq!(everywhere(text).map(|program| found(&program, &words)), [vec![1], vec![1], vec![1]], "{text}");
    }
    assert_eq!(found("\0xj\u{f6}rgsen\0".as_bytes(), &words), [0_usize; 0]);
    let other = "a\u{4e2d}\u{6587}b";
    assert_eq!(everywhere(other).map(|program| found(&program, &words)), [vec![2], vec![2], vec![2]]);
    let bounds = ["wide\u{24f}n", "wide\u{250}n"];
    let run = "xwide\u{24f}n xwide\u{250}n";
    assert_eq!(everywhere(run).map(|program| found(&program, &bounds)), [vec![2], vec![2], vec![2]]);
}

#[test]
fn a_run_of_fewer_letters_than_a_text_has_is_no_text() {
    for (run, read) in [("hid", vec![]), ("hid.", vec![1]), (".hid.", vec![1]), ("abc", vec![])] {
        assert_eq!(
            everywhere(run).map(|program| found(&program, &["hid"])),
            [read.clone(), read.clone(), read],
            "{run}"
        );
    }
    assert_eq!(found(b"\x07hid\x01\x02\x03hid\xff", &["hid"]), [0_usize; 0]);
    assert_eq!(
        everywhere("h\u{ef}d").map(|program| found(&program, &["h\u{ef}d"])),
        [const { Vec::<usize>::new() }; 3]
    );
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
