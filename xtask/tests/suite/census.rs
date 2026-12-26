use std::fs;
use std::path::Path;

use tempfile::tempdir;
use xtask::census::{self, Dependency, Origin, UNRESOLVED};
use xtask::commands;

use crate::fixture::{Member, workspace};
use crate::{Heard, Tested, fail, heard, pass, put};

const PLAIN: Member = Member { name: "plain", needs: &[], borrows: &[] };
const BUILT: Member = Member { name: "built", needs: &["plain"], borrows: &[] };

fn told(root: &Path, name: &str) -> Heard {
    heard(|say| commands::run(&["census".to_owned(), name.to_owned()], root, &xtask::steps::GATE, say))
}

#[test]
fn the_census_of_a_plain_crate_says_that_there_is_nothing_out_of_the_ordinary() -> Tested {
    let folder = tempdir()?;
    workspace(folder.path(), &[PLAIN])?;
    put(folder.path(), "vendor/plain/src/lib.rs", "pub fn one() -> u8 {\n    1\n}\n")?;
    let said = "plain 0.1.0: no build script, no macro; 3 lines of Rust; words of unsafe code 0, of processes 0, of the network 0; binary files: none; files that are no Rust though named so: none";
    assert_eq!(told(folder.path(), "plain"), pass(&[said]));
    Ok(())
}

#[test]
fn the_census_counts_what_a_reader_has_to_look_at_and_names_each_binary_file() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    workspace(root, &[PLAIN, BUILT])?;
    let library = "// unsafe Command TcpStream in a comment\npub const TEXT: &str = \"unsafe Command\";\npub unsafe fn one() {}\npub fn two() {\n    unsafe { one() }\n}\n";
    put(root, "vendor/built/src/lib.rs", library)?;
    let build = "use std::process::Command;\nfn main() {\n    drop(Command::new(\"cl\").status());\n    drop(std::net::TcpStream::connect(\"example.org:80\"));\n}\n";
    put(root, "vendor/built/build.rs", build)?;
    put(root, "vendor/built/tests/all.rs", "unsafe fn outside() {}\n")?;
    put(root, "vendor/built/examples/one.rs", "unsafe fn outside() {}\n")?;
    put(root, "vendor/built/benches/one.rs", "unsafe fn outside() {}\n")?;
    put(root, "vendor/built/notes.txt", "unsafe\n")?;
    fs::write(root.join("vendor/built/tests/held.bin"), b"\x7fELF\0\0")?;
    fs::write(root.join("vendor/built/library.a"), b"a\0")?;
    put(root, "vendor/built/target/hidden.bin", "b\0")?;
    let said = "built 0.1.0: a build script, no macro; 11 lines of Rust; words of unsafe code 2, of processes 2, of the network 1; binary files: library.a, target/hidden.bin, tests/held.bin; files that are no Rust though named so: none";
    assert_eq!(told(root, "built"), pass(&[said]));
    Ok(())
}

#[test]
fn a_macro_is_named_and_a_file_that_is_no_rust_is_said_instead_of_counted() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    fs::create_dir_all(root.join("src"))?;
    put(root, "src/lib.rs", "unsafe fn one() {}\n")?;
    put(root, "src/template.rs", "unsafe { \"never closed\n")?;
    let found = Dependency {
        name: "derived".to_owned(),
        version: "1.2.3".to_owned(),
        folder: root.to_path_buf(),
        origin: Origin::Registry,
        script: false,
        compiled: true,
    };
    let said = "derived 1.2.3: no build script, a macro; 2 lines of Rust; words of unsafe code 1, of processes 0, of the network 0; binary files: none; files that are no Rust though named so: src/template.rs";
    assert_eq!(census::said(&found)?, said);
    Ok(())
}

#[test]
fn every_version_of_a_crate_is_told_and_an_unknown_one_is_refused() -> Tested {
    let folder = tempdir()?;
    workspace(folder.path(), &[PLAIN])?;
    assert_eq!(told(folder.path(), "other"), fail(&[&format!("other {UNRESOLVED}")]));
    let listed = serde_json::json!({ "packages": [
        { "name": "one", "version": "2.0.0", "manifest_path": "made/up/one-2/Cargo.toml", "targets": [{ "kind": ["lib"] }] },
        { "name": "one", "version": "1.0.0", "manifest_path": "made/up/one-1/Cargo.toml", "targets": [{ "kind": ["proc-macro"] }, { "kind": ["custom-build"] }] },
    ] });
    let read = census::dependencies(&listed);
    let shown: Vec<String> = read
        .iter()
        .map(|found| {
            format!("{} {} {} {} {}", found.name, found.version, found.folder.display(), found.script, found.compiled)
        })
        .collect();
    assert_eq!(shown, ["one 2.0.0 made/up/one-2 false false", "one 1.0.0 made/up/one-1 true true"]);
    Ok(())
}

#[test]
fn a_folder_without_a_workspace_and_a_crate_whose_files_are_gone_are_errors() -> Tested {
    let folder = tempdir()?;
    let nowhere = told(folder.path(), "plain");
    assert!(!nowhere.green);
    let first = nowhere.said.first().map_or_default(String::as_str);
    assert!(first.starts_with("the census of plain cannot be taken: ") && first.contains("Cargo.toml"), "{first}");
    let gone = Dependency {
        name: "gone".to_owned(),
        version: "1.0.0".to_owned(),
        folder: folder.path().join("gone"),
        origin: Origin::Registry,
        script: false,
        compiled: false,
    };
    let missing = std::fs::read_dir(&gone.folder).err().map(|error| error.kind());
    assert_eq!(census::said(&gone).err().map(|error| error.kind()), missing);
    Ok(())
}
