use tempfile::tempdir;
use xtask::manifests::{
    self, FIXED, INHERITED, LIBRARY_RENAMED, LINTED, MISNAMED, PLACED, PLATFORM, SHARED, UNREADABLE,
};

use crate::{Tested, failure, put};

const HEAD: &str = "[package]\nname = \"sift-one\"\nversion.workspace = true\nedition.workspace = true\nrust-version.workspace = true\nlicense.workspace = true\npublish.workspace = true\n";
const CLEAN: &str = "\n[dependencies]\nsift-core = { workspace = true }\nserde = { workspace = true, features = [\"derive\"], optional = true }\n\n[target.'cfg(windows)'.dependencies]\nwindows-sys = { workspace = true }\n\n[dev-dependencies]\ntempfile = { workspace = true }\n\n[features]\nfast = [\"serde\"]\n\n[lib]\npath = \"src/lib.rs\"\n\n[[bin]]\nname = \"one\"\npath = \"src/main.rs\"\n\n[lints]\nworkspace = true\n";
const ONE: &str = "crates/one/Cargo.toml";

fn of(what: &str, said: &str) -> String {
    format!("{ONE}: {what}: {said}")
}

#[test]
fn a_manifest_that_inherits_shares_its_dependencies_and_takes_the_lints_whole_is_clean() -> Tested {
    let folder = tempdir()?;
    put(folder.path(), ONE, &format!("{HEAD}{CLEAN}"))?;
    put(folder.path(), "xtask/Cargo.toml", &format!("{}{CLEAN}", HEAD.replace("sift-one", "xtask")))?;
    put(folder.path(), "crates/notes/readme.md", "no manifest here")?;
    put(folder.path(), "crates/loose.txt", "a file among the crates")?;
    assert_eq!(manifests::faults(folder.path())?, Vec::<String>::new());
    Ok(())
}

#[test]
fn quoted_keys_dotted_tables_and_targets_elsewhere_are_read_as_cargo_reads_them() {
    let manifest = "[package]\nname = \"sift-other\"\nedition = \"2015\"\n\"build\" = \"gen.rs\"\n\n[package.metadata.cargo-machete]\nignored = [\"two\"]\n\n[lib]\npath = \"../../elsewhere/lib.rs\"\n\n[[bin]]\nname = \"extra\"\npath = \"../../elsewhere/main.rs\"\n\n[[bin]]\nname = \"inside\"\npath = \"src/../../out.rs\"\n\n[dependencies.two]\npath = \"../two\"\n\n[dependencies]\nthree = \"1\"\n\n[target.'cfg(feature = \"x\")'.dependencies]\nfour = { workspace = true }\n\n[target.'cfg(unix)'.build-dependencies]\nfive = { workspace = true }\n";
    let found = manifests::manifest_faults(ONE, manifest);
    assert_eq!(
        found,
        [
            of("package.build", FIXED),
            of("package.metadata", FIXED),
            of("package.version", INHERITED),
            of("package.edition", INHERITED),
            of("package.rust-version", INHERITED),
            of("package.license", INHERITED),
            of("package.publish", INHERITED),
            of("package.name", MISNAMED),
            of("lib.path", PLACED),
            of("bin.path", PLACED),
            of("bin.path", PLACED),
            of("dependencies.three", SHARED),
            of("dependencies.two", SHARED),
            of("target.cfg(feature = \"x\")", PLATFORM),
            of("target.cfg(unix).build-dependencies", FIXED),
            of("lints", LINTED),
        ]
    );
}

#[test]
fn other_lints_tables_cargo_does_not_need_and_text_that_is_no_toml_are_named() {
    let changed = format!(
        "{HEAD}\n[[test]]\nname = \"extra\"\nharness = false\n\n[profile.dev]\nopt-level = 3\n\n[lib]\nname = \"one\"\ntest = false\n\n[lints]\nworkspace = true\nrust.unsafe_code = \"allow\"\n"
    );
    assert_eq!(
        manifests::manifest_faults(ONE, &changed),
        [
            of("profile", FIXED),
            of("test", FIXED),
            of("lib.test", FIXED),
            of("lib.name", LIBRARY_RENAMED),
            of("lints", LINTED)
        ]
    );
    let broken = manifests::manifest_faults(ONE, "[package\nname = 1");
    assert_eq!(broken.len(), 1);
    assert!(broken.first().is_some_and(|fault| fault.starts_with(ONE) && fault.ends_with(UNREADABLE)));
    let bare = manifests::manifest_faults(ONE, "bin = [1]\n[lints]\nworkspace = true\n[target]\nlinux = 1\n");
    assert_eq!(bare, [of("[package]", FIXED), of("bin", PLACED), of("target.linux", PLATFORM)]);
}

#[test]
fn a_workspace_without_crates_has_no_manifest_to_check_and_an_unreadable_one_is_an_error() -> Tested {
    let folder = tempdir()?;
    assert_eq!(manifests::faults(folder.path())?, Vec::<String>::new());
    put(folder.path(), "crates", "a file where the folder should be")?;
    assert_eq!(manifests::faults(folder.path())?, Vec::<String>::new());
    let other = tempdir()?;
    std::fs::create_dir_all(other.path().join("crates/one"))?;
    std::fs::write(other.path().join(ONE), [0xff, 0xfe, 0x00])?;
    let why = failure(std::fs::read_to_string(other.path().join(ONE)));
    assert_eq!(failure(manifests::faults(other.path())), why);
    crate::repository(other.path())?;
    put(other.path(), "crates/one/src/lib.rs", "")?;
    put(other.path(), "xtask/src/lib.rs", "")?;
    let structured = xtask::structure::faults(other.path(), &crate::UNLISTED);
    assert_eq!(structured.get(1), Some(&format!("the crates' manifests cannot be read: {why}")));
    Ok(())
}

#[test]
fn a_shared_dependency_with_a_key_of_its_own_is_named() {
    let manifest = format!(
        "{HEAD}\n[dependencies]\nsift-core = {{ workspace = true, path = \"../core\" }}\nserde = {{ workspace = true, default-features = false }}\n\n[lints]\nworkspace = true\n"
    );
    assert_eq!(
        manifests::manifest_faults(ONE, &manifest),
        [of("dependencies.serde", SHARED), of("dependencies.sift-core", SHARED)]
    );
}

#[test]
fn a_target_path_written_with_the_other_stroke_is_refused() {
    let with = |path: &str| {
        let manifest = format!("{HEAD}\n[lib]\npath = '{path}'\n\n[lints]\nworkspace = true\n");
        manifests::manifest_faults(ONE, &manifest)
    };
    assert_eq!(with("src/lib.rs"), Vec::<String>::new());
    let refused = [of("lib.path", PLACED)];
    assert_eq!(with(r"src/..\..\elsewhere\lib.rs"), refused);
    assert_eq!(with(r"src/inner\lib.rs"), refused);
    assert_eq!(with(r"src\lib.rs"), refused);
}

#[test]
fn a_shared_dependency_that_takes_a_library_under_another_name_is_named() -> Tested {
    let shared = "[workspace]\nmembers = [\"crates/*\"]\n\n[workspace.dependencies]\nserde = { version = \"1\" }\njson = { \
                  package = \"serde_json\", version = \"1\" }\nplain = \"1\"\n";
    let renamed = format!("Cargo.toml: json.package: {}", manifests::LIBRARY_RENAMED);
    assert_eq!(manifests::shared_faults(shared), std::slice::from_ref(&renamed));
    for plain in ["not = [", "[package]\nname = \"sift-one\"\n", "[workspace]\nmembers = []\n"] {
        assert_eq!(manifests::shared_faults(plain), Vec::<String>::new(), "{plain}");
    }
    let folder = tempdir()?;
    put(folder.path(), "Cargo.toml", shared)?;
    assert_eq!(manifests::faults(folder.path())?, [renamed]);
    Ok(())
}
