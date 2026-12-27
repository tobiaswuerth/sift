use std::path::Path;

use xtask::machines::{MADE_UP, TRACED, TRACED_WITHIN, UNTRACED, traced, traces};
use xtask::private::held;

use crate::hostile::drawn;
use crate::hostile_texts::{ROUNDS, SIGNS};
use crate::seeded::Seeded;

#[test]
fn a_line_that_names_a_drive_a_mounted_drive_or_the_home_of_somebody_is_found() {
    for line in [
        "D:\\work\\notes.md",
        "see \"d:/work\" for more",
        "\"folder\": \"D:\\\\\\\\work\"",
        "(C:/Users/ada/notes)",
        "C:\\_hidden",
        "/mnt/d/work",
        "D:/.cache/notes",
        "/mnt/d/.cache",
        "/cygdrive/d/work",
        "/home/ada/.local",
        "in /home/ada",
        "/Users/ada/Library",
        "/c/Users/ada",
        "a: b, c:/d",
        "/d/work/notes.md",
        "cd /c/work",
        "\"/z/_hidden\"",
    ] {
        assert_eq!(traced(line), [1], "{line}");
    }
}

#[test]
fn a_path_right_behind_an_escape_of_a_string_is_found_and_one_behind_an_escaped_stroke_is_none() {
    for path in ["D:/work", "D:\\\\work", "/home/ada", "/d/work/notes.md", "/mnt/d/work"] {
        for escape in ["\\n", "\\t", "\\r", "\\0", "\\\"", "\\\\\\n"] {
            let line = format!("say(\"one{escape}{path}\")");
            assert_eq!(traced(&line), [1], "{line}");
        }
    }
    for line in [
        "say(\"one\\\\nD:/work\")",
        "say(\"one\\\\n/home/ada\")",
        "say(\"one\\qD:/work\")",
        "say(\"c: one\\nd:\\ne: two\")",
        "say(\"one\\nd:\\work\")",
        "nD:/work",
        "n/home/ada",
    ] {
        assert_eq!(traced(line), [0_usize; 0], "{line}");
    }
}

#[test]
fn what_only_looks_like_such_a_path_is_left_alone() {
    for line in [
        "https://example.org/home/ada",
        "file://notes",
        "std::path",
        "D: a drive",
        "D:",
        "D:\\",
        "D:/ alone",
        "at 12:/30",
        "/mnt/data/work",
        "/mnt/d",
        "a Windows drive (/mnt/d/...)",
        "/cygdrive/d/",
        "~/notes",
        "%USERPROFILE%\\notes",
        "/home/",
        "/Users/{name}",
        "docs/home/page.md",
        "GET /a/b HTTP/1.1",
        "crates/c/src",
        "./d/work",
        "~/d/work",
        "https://example.org//d/work",
        "/d/",
        "/data/work",
        "/d/{name}",
        "",
    ] {
        assert_eq!(traced(line), [0_usize; 0], "{line}");
    }
}

#[test]
fn a_file_is_refused_with_each_line_unless_it_is_listed_and_a_listed_one_needs_its_entry() {
    let text = "one\nD:/work\nthree\n/home/ada/x";
    let faults = [format!("docs/new.md:2: {TRACED}"), format!("docs/new.md:4: {TRACED}")];
    assert_eq!(traces("docs/new.md", text.as_bytes()), faults);
    for entry in MADE_UP {
        assert_eq!(traces(entry.file, text.as_bytes()), Vec::<String>::new());
        assert_eq!(traces(entry.file, b"nothing"), [format!("{} {UNTRACED}", entry.file)]);
    }
}

#[test]
fn a_text_that_is_not_whole_utf_8_is_searched_line_by_line_all_the_same() {
    let latin = b"Gr\xfc\xdfe\nfrom D:/work/notes.md\n";
    assert_eq!(traces("docs/new.eml", latin), [format!("docs/new.eml:2: {TRACED}")]);
    assert_eq!(traces("docs/new.eml", b"\xff nothing"), Vec::<String>::new());
}

#[test]
fn a_file_that_is_no_text_is_refused_for_the_home_of_somebody_and_not_for_letters_that_look_like_a_drive() {
    let refused = [format!("docs/new.bin {TRACED_WITHIN}")];
    assert_eq!(traces("docs/new.bin", b"\x00\x01/home/ada/notes\x00"), refused);
    let wide: Vec<u8> = "\u{feff}C:\\Users\\ada\\notes".encode_utf16().flat_map(u16::to_le_bytes).collect();
    assert_eq!(traces("docs/new.bin", &wide), refused);
    assert_eq!(traces("docs/new.bin", b"\x00\x01A:/T\x00"), Vec::<String>::new());
    let places = "D:\\work\\one /mnt/d/ada/x /d/ada/x\0\u{1}";
    for text in [places, "\0C:\\Users\\ada", "\0c:/users/ada\0", "\0C:\\\\Users\\\\ada", "\0/cygdrive/d/work\0"] {
        assert_eq!(traces("docs/new.bin", text.as_bytes()), refused, "{text:?}");
        assert!(xtask::machines::names_machine("docs/new.bin", text.as_bytes()), "{text:?}");
    }
    let ended: Vec<u8> = "C:\\Users\\ada".encode_utf16().flat_map(u16::to_le_bytes).collect();
    assert_eq!(traces("docs/new.bin", &ended), refused);
    for text in ["\0app://users/me", "\0profile:/users/x", "\0 1c:/users/me", "\0+nc:/users/me"] {
        assert_eq!(traces("docs/new.bin", text.as_bytes()), Vec::<String>::new(), "{text:?}");
    }
    assert_eq!(traces("docs/new.bin", b"\0a line\\nC:\\\\Users\\\\ada"), refused);
    for text in ["\0C:\\Users\\", "\0C:\\Users\\%NAME%", "\0 :\\Users\\ada", "\0/mnt/data/one"] {
        assert_eq!(traces("docs/new.bin", text.as_bytes()), Vec::<String>::new(), "{text:?}");
    }
}

#[test]
fn a_file_of_chance_bytes_names_no_folder_of_a_machine() {
    let mut seeded = Seeded::new(20_270_104);
    let drawn = (0..40_000).map(|_| u8::try_from(seeded.below(256)).unwrap_or_default());
    let bytes: Vec<u8> = std::iter::once(0).chain(drawn).collect();
    assert_eq!(traces("docs/new.bin", &bytes), Vec::<String>::new());
}

#[test]
fn every_file_on_the_list_of_made_up_paths_is_there_and_is_listed_once() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut files: Vec<&str> = MADE_UP.iter().map(|entry| entry.file).collect();
    assert_eq!(files.iter().filter(|file| !root.join(file).is_file()).count(), 0);
    assert_eq!(MADE_UP.iter().filter(|entry| entry.reason.is_empty()).count(), 0);
    files.dedup();
    assert_eq!((files.len(), files.is_sorted()), (MADE_UP.len(), true));
}

#[test]
fn hostile_commit_messages_hide_no_private_word() {
    let mut seeded = Seeded::new(20_270_101);
    let words = ["other".to_owned(), "hidden name".to_owned()];
    for _ in 0..ROUNDS {
        let (before, after) = (drawn(&mut seeded, SIGNS), drawn(&mut seeded, SIGNS));
        let spread: String = "Hidden Name".chars().flat_map(|letter| [letter, '\0']).collect();
        for word in ["Hidden Name", "HIDDEN NAME", spread.as_str()] {
            let message = format!("{before}{word}{after}");
            assert_eq!(held(message.as_bytes(), &words), [2], "{message:?}");
        }
        let line = before.lines().count().saturating_add(1);
        let message = format!("{before}\nsee D:/work/one\n{after}");
        assert!(traced(&message).iter().any(|number| line.abs_diff(*number) <= 1), "{message:?}");
    }
}

#[test]
fn a_word_beyond_ascii_is_found_in_wide_and_in_western_text_and_a_drive_in_wide_text() {
    let words = ["j\u{fc}rgen example".to_owned()];
    let plain = "written by J\u{fc}rgen Example, once";
    let wide: Vec<u8> = plain.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let western: Vec<u8> = plain.chars().map(|letter| u8::try_from(u32::from(letter)).unwrap_or(b'?')).collect();
    let shifted = [b"\x01".as_slice(), &wide].concat();
    for bytes in [plain.as_bytes(), &wide, &western, &shifted] {
        assert_eq!(held(bytes, &words), [1], "{bytes:?}");
    }
    assert_eq!(held(b"written by nobody", &words), [0_usize; 0]);
    let marked = |text: &str| -> Vec<u8> {
        [0xff, 0xfe].into_iter().chain(text.encode_utf16().flat_map(u16::to_le_bytes)).collect()
    };
    assert!(xtask::machines::names_machine("docs/page.md", &marked("see D:/work/notes.md\n")));
    assert!(!xtask::machines::names_machine("docs/page.md", &marked("see docs/notes.md\n")));
    assert_eq!(xtask::machines::traces("docs/page.md", &marked("see D:/work/notes.md\n")).len(), 1);
    assert_eq!(xtask::machines::traces("docs/page.md", &marked("see docs/notes.md\n")).len(), 0);
}
