use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use tempfile::tempdir;
use xtask::notices::{Beside, NOTICES_FILE, OWN_LICENCE, Shipped, notices, shipped};

use crate::{Tested, failure, put};

const OPENING: &str = "sift is built from the crates and libraries named below. Each stands with its version, the \
                       licence it declares, and the licence texts and notices its package holds.";
const UNTEXTED: &str = "holds no file named LICENSE, LICENCE, COPYING, NOTICE, UNLICENSE or COPYRIGHT and names none in \
                        its manifest, so the package cannot carry its notice: find the text its licence asks for, or \
                        replace the crate";

fn package(name: &str, version: &str) -> Value {
    json!({
        "id": format!("{name} {version}"),
        "name": name,
        "version": version,
        "license": "MIT",
        "manifest_path": format!("registry/{name}-{version}/Cargo.toml"),
    })
}

fn node(id: &str, needs: &[Value]) -> Value {
    json!({ "id": id, "deps": needs })
}

fn need(id: &str, kinds: &[Value]) -> Value {
    let kinds: Vec<Value> = kinds.iter().map(|kind| json!({ "kind": kind })).collect();
    json!({ "pkg": id, "dep_kinds": kinds })
}

fn normal(id: &str) -> Value {
    need(id, &[Value::Null])
}

fn graph() -> Value {
    let names = ["anchor", "beacon", "chart", "dredge", "estuary", "fathom", "gangway", "jetty", "harbor", "tool"];
    let mut packages: Vec<Value> = names.iter().map(|name| package(name, "1.0.0")).collect();
    packages.push(json!({
        "id": "older anchor",
        "name": "anchor",
        "version": "0.9.0",
        "license": "MIT",
        "manifest_path": "registry/anchor-0.9.0/Cargo.toml",
    }));
    json!({
        "packages": packages,
        "workspace_members": ["harbor 1.0.0", "jetty 1.0.0", "tool 1.0.0"],
        "resolve": { "nodes": [
            node("harbor 1.0.0", &[
                normal("jetty 1.0.0"),
                normal("chart 1.0.0"),
                need("dredge 1.0.0", &[json!("dev")]),
                need("estuary 1.0.0", &[json!("build")]),
                need("fathom 1.0.0", &[json!("dev"), Value::Null]),
                normal("unknown 1.0.0"),
            ]),
            node("jetty 1.0.0", &[normal("beacon 1.0.0")]),
            node("chart 1.0.0", &[normal("anchor 1.0.0"), normal("older anchor")]),
            node("anchor 1.0.0", &[normal("chart 1.0.0"), normal("harbor 1.0.0")]),
            node("tool 1.0.0", &[normal("gangway 1.0.0")]),
        ]},
    })
}

fn expected(name: &str, version: &str) -> Shipped {
    Shipped {
        name: name.to_owned(),
        version: version.to_owned(),
        licence: "MIT".to_owned(),
        folder: PathBuf::from(format!("registry/{name}-{version}")),
        stated: None,
    }
}

#[test]
fn the_shipped_crates_are_those_built_into_the_named_programs_sorted_by_name_and_version() {
    assert_eq!(
        shipped(&graph(), &["harbor"]),
        [
            expected("anchor", "0.9.0"),
            expected("anchor", "1.0.0"),
            expected("beacon", "1.0.0"),
            expected("chart", "1.0.0"),
            expected("fathom", "1.0.0"),
        ]
    );
}

#[test]
fn each_named_program_adds_what_it_needs_and_an_unnamed_or_foreign_name_adds_nothing() {
    assert_eq!(shipped(&graph(), &["tool", "jetty"]), [expected("beacon", "1.0.0"), expected("gangway", "1.0.0")]);
    assert_eq!(shipped(&graph(), &["chart"]), Vec::<Shipped>::new());
    assert_eq!(shipped(&graph(), &[]), Vec::<Shipped>::new());
    assert_eq!(shipped(&json!({}), &["harbor"]), Vec::<Shipped>::new());
}

fn section(title: &str, files: &[&str]) -> String {
    let files = files.concat();
    format!("\n======== {title} ========\n{files}")
}

fn file(name: &str, text: &str) -> String {
    format!("\n-------- {name} --------\n\n{text}\n")
}

fn unfiled(folder: &Path, licence: &str) -> Shipped {
    Shipped {
        name: "lantern".to_owned(),
        version: "2.1.0".to_owned(),
        licence: licence.to_owned(),
        folder: folder.to_path_buf(),
        stated: None,
    }
}

#[test]
fn the_notices_hold_sift_then_the_libraries_beside_it_then_each_crate_with_its_licence_files() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    put(root, "own/LICENSE", "sift terms\r\nsecond line\r\n\r\n\r\n")?;
    put(root, "pdf/LICENSE", "  pdf terms  \n\n")?;
    for name in ["license-mit", "Licence.txt", "COPYING", "NOTICE", "unlicense", "Copyright"] {
        put(root, &format!("lantern/{name}"), &format!("text of {name}\n"))?;
    }
    put(root, "lantern/README.md", "not a licence")?;
    put(root, "lantern/about-LICENSE", "not a licence")?;
    put(root, "lantern/LICENSES/inner", "not a file at the top")?;
    put(root, "pdf/licenses/zlib.txt", "zlib terms\n")?;
    let texts = [root.join("pdf/LICENSE"), root.join("pdf/licenses/zlib.txt")];
    let beside = [Beside { name: "PDFium", version: "chromium/1", texts: &texts }];
    let written = notices(&root.join("own/LICENSE"), &[unfiled(&root.join("lantern"), "MIT OR Zlib")], &beside);
    let crated: Vec<String> = ["COPYING", "Copyright", "Licence.txt", "NOTICE", "license-mit", "unlicense"]
        .iter()
        .map(|name| file(name, &format!("text of {name}")))
        .collect();
    let crated: Vec<&str> = crated.iter().map(String::as_str).collect();
    let whole = [
        format!("{OPENING}\n"),
        section("sift", &[&file("LICENSE", "sift terms\nsecond line")]),
        section("PDFium chromium/1", &[&file("LICENSE", "  pdf terms"), &file("zlib.txt", "zlib terms")]),
        section("lantern 2.1.0 (MIT OR Zlib)", &crated),
    ]
    .concat();
    assert_eq!(written, Ok(whole));
    assert_eq!((NOTICES_FILE, OWN_LICENCE), ("NOTICES.txt", "LICENSE"));
    Ok(())
}

#[test]
fn every_crate_and_library_without_a_readable_licence_is_a_fault_and_no_text_is_returned() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    put(root, "bare/README.md", "no licence here")?;
    put(root, "sound/LICENSE", "terms")?;
    let own = root.join("LICENSE");
    let library = root.join("pdf/LICENSE");
    let (bare, gone) = (root.join("bare"), root.join("gone"));
    let crates = [unfiled(&bare, "MIT"), unfiled(&root.join("sound"), "MIT"), unfiled(&gone, "Zlib")];
    let texts = [library.clone()];
    let beside = [Beside { name: "PDFium", version: "chromium/1", texts: &texts }];
    let faults = vec![
        format!("sift in {}: {}", own.display(), failure(fs::read(&own))),
        format!("PDFium chromium/1 in {}: {}", library.display(), failure(fs::read(&library))),
        format!("lantern 2.1.0 (MIT) in {}: {UNTEXTED}", bare.display()),
        format!("lantern 2.1.0 (Zlib) in {}: {}", gone.display(), failure(fs::read_dir(&gone))),
    ];
    assert_eq!(notices(&own, &crates, &beside), Err(faults));
    Ok(())
}

#[test]
fn a_licence_file_that_the_manifest_names_is_quoted_and_a_crate_that_declares_no_licence_has_a_bare_title() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    put(root, "own/LICENSE", "sift terms\n")?;
    put(root, "lantern/TERMS.md", "lantern terms\n")?;
    put(root, "lantern/LICENSE", "more terms\n")?;
    let metadata = json!({
        "packages": [
            { "id": "harbor", "name": "harbor", "version": "1.0.0", "manifest_path": "harbor/Cargo.toml" },
            {
                "id": "lantern",
                "name": "lantern",
                "version": "2.1.0",
                "license": null,
                "license_file": "TERMS.md",
                "manifest_path": root.join("lantern/Cargo.toml"),
            },
        ],
        "workspace_members": ["harbor"],
        "resolve": { "nodes": [node("harbor", &[normal("lantern")])] },
    });
    let found = shipped(&metadata, &["harbor"]);
    let stated = Some(root.join("lantern").join("TERMS.md"));
    assert_eq!(found.iter().map(|one| one.stated.clone()).collect::<Vec<_>>(), [stated]);
    let whole = [
        format!("{OPENING}\n"),
        section("sift", &[&file("LICENSE", "sift terms")]),
        section("lantern 2.1.0", &[&file("LICENSE", "more terms"), &file("TERMS.md", "lantern terms")]),
    ]
    .concat();
    assert_eq!(notices(&root.join("own/LICENSE"), &found, &[]), Ok(whole));
    Ok(())
}

#[test]
fn a_library_without_any_text_is_a_fault_at_the_place_of_sifts_own_licence() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    put(root, "own/LICENSE", "sift terms\n")?;
    let own = root.join("own/LICENSE");
    let beside = [Beside { name: "PDFium", version: "chromium/1", texts: &[] }];
    let fault = format!("PDFium chromium/1 in {}: {UNTEXTED}", own.display());
    assert_eq!(notices(&own, &[], &beside), Err(vec![fault]));
    Ok(())
}
