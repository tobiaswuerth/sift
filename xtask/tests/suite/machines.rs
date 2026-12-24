use std::path::Path;

use xtask::machines::{MADE_UP, TRACED, UNTRACED, traced, traces};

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
    ] {
        assert_eq!(traced(line), [1], "{line}");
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
    assert_eq!(traces("docs/new.md", b"\xff D:/work"), Vec::<String>::new());
    for entry in MADE_UP {
        assert_eq!(traces(entry.file, text.as_bytes()), Vec::<String>::new());
        assert_eq!(traces(entry.file, b"nothing"), [format!("{} {UNTRACED}", entry.file)]);
    }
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
