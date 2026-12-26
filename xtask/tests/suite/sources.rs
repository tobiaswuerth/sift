use std::fs;
use std::io::ErrorKind;

use tempfile::tempdir;
use xtask::sources;

use crate::{Tested, failure, put, source};

#[test]
fn a_path_tells_whether_it_is_a_test_support_code_and_which_package() {
    let product = source("crates/one/src/a.rs", "");
    let test = source("crates/one/tests/suite/main.rs", "");
    let kit = source("crates/testkit/src/lib.rs", "");
    let tool = source("xtask/src/lib.rs", "");
    let flags = |one: &sources::Source| (one.test(), one.support(), one.package());
    assert_eq!(flags(&product), (false, false, "crates/one".to_owned()));
    assert_eq!(flags(&test), (true, false, "crates/one".to_owned()));
    assert_eq!(flags(&kit), (false, true, "crates/testkit".to_owned()));
    assert_eq!(flags(&tool), (false, false, "xtask".to_owned()));
    assert_eq!(source("loose.rs", "").package(), "loose.rs");
}

#[test]
fn a_test_is_a_file_under_the_tests_folder_of_its_own_package() {
    let tested = |path: &str| {
        let one = source(path, "");
        format!("{} {} {}", one.test(), one.package(), one.within())
    };
    assert_eq!(tested("crates/core/src/kit/tests/deep/mod.rs"), "false crates/core src/kit/tests/deep/mod.rs");
    assert_eq!(tested("crates/core/tests/suite/main.rs"), "true crates/core tests/suite/main.rs");
    assert_eq!(tested("xtask/tests/suite/a.rs"), "true xtask tests/suite/a.rs");
    assert_eq!(tested("xtask/src/tests.rs"), "false xtask src/tests.rs");
    assert_eq!(tested("crates/core/build.rs"), "false crates/core build.rs");
}

#[test]
fn rust_files_under_crates_and_xtask_are_read_sorted_with_slashes() -> Tested {
    let folder = tempdir()?;
    put(folder.path(), "crates/two/src/b.rs", "fn b() {}\r\nfn c() {}\r\n")?;
    put(folder.path(), "crates/one/src/deep/a.rs", "fn a() {}")?;
    put(folder.path(), "crates/one/notes.txt", "not a source")?;
    put(folder.path(), "xtask/src/lib.rs", "")?;
    put(folder.path(), "other/src/lib.rs", "fn ignored() {}")?;
    let read = sources::read(folder.path())?;
    let shown: Vec<(&str, Vec<&str>)> =
        read.iter().map(|found| (found.path.as_str(), found.lines.iter().map(String::as_str).collect())).collect();
    assert_eq!(
        shown,
        [
            ("crates/one/src/deep/a.rs", vec!["fn a() {}"]),
            ("crates/two/src/b.rs", vec!["fn b() {}", "fn c() {}"]),
            ("xtask/src/lib.rs", Vec::new()),
        ]
    );
    Ok(())
}

#[test]
fn a_workspace_without_the_expected_folders_cannot_be_read() -> Tested {
    let folder = tempdir()?;
    fs::create_dir_all(folder.path().join("crates"))?;
    let kind = sources::read(folder.path()).map(|found| found.len()).map_err(|error| error.kind());
    assert_eq!(kind, Err(ErrorKind::NotFound));
    Ok(())
}

#[test]
fn a_rust_file_that_is_no_text_cannot_be_read() -> Tested {
    let folder = tempdir()?;
    fs::create_dir_all(folder.path().join("xtask"))?;
    put(folder.path(), "crates/one/src/a.rs", "")?;
    fs::write(folder.path().join("crates/one/src/a.rs"), [0xff_u8, 0xfe, 0x00])?;
    let kind = sources::read(folder.path()).map(|found| found.len()).map_err(|error| error.kind());
    assert_eq!(kind, Err(ErrorKind::InvalidData));
    let bare = failure(fs::read_to_string(folder.path().join("crates/one/src/a.rs")));
    assert_eq!(failure(sources::read(folder.path())), format!("crates/one/src/a.rs: {bare}"));
    Ok(())
}

#[test]
fn a_source_whose_ending_is_spelled_otherwise_is_read_and_no_module_line_declares_it() -> Tested {
    let folder = tempdir()?;
    put(folder.path(), "crates/one/src/lib.rs", "mod held;")?;
    put(folder.path(), "crates/one/src/held.RS", "fn f() {}")?;
    put(folder.path(), "xtask/src/lib.rs", "")?;
    let read = sources::read(folder.path())?;
    assert_eq!(read.len(), 3);
    let said = format!("crates/one/src/held.RS: {}", xtask::levels::UNDECLARED);
    assert_eq!(crate::parsed_faults(&read, xtask::levels::faults), [said]);
    Ok(())
}

#[test]
fn a_path_is_read_with_its_dots_resolved() {
    let resolved = sources::lexical(std::path::Path::new("one/./two/../three/four/.."));
    assert_eq!(resolved, std::path::Path::new("one").join("three"));
    assert_eq!(sources::lexical(std::path::Path::new("../up")), std::path::Path::new("up"));
    assert_eq!(sources::lexical(std::path::Path::new("./here/there")), std::path::Path::new("here").join("there"));
}
