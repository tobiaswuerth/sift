use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use tempfile::tempdir;
use xtask::notices::{
    BUILT_ALONE, Beside, EMPTY, GARBLED, NO_GRAPH, NO_MEMBER, NOTHING_SHIPPED, NOTICES_FILE, OWN_LICENCE, Shipped,
    UNSURVEYED, notices, shipped,
};
use xtask::seal::hashed;

use crate::{Tested, failure, put};

const OPENING: &str = "sift is built from the crates and libraries named below. Each stands with its version, the \
                       licence it declares, and the licence texts and notices its package holds.";
const UNTEXTED: &str = "holds at its top no text named LICENSE, LICENCE, COPYING, NOTICE, UNLICENSE or COPYRIGHT, none \
                        in a folder LICENSES there, and names none in its manifest, so the package cannot carry its \
                        notice: find the text its licence asks for, or replace the crate";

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
            ]),
            node("jetty 1.0.0", &[normal("beacon 1.0.0")]),
            node("chart 1.0.0", &[normal("anchor 1.0.0"), normal("older anchor")]),
            node("anchor 1.0.0", &[normal("chart 1.0.0"), normal("harbor 1.0.0")]),
            node("tool 1.0.0", &[normal("gangway 1.0.0")]),
            node("beacon 1.0.0", &[]),
            node("fathom 1.0.0", &[]),
            node("gangway 1.0.0", &[]),
            node("older anchor", &[]),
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
        Ok(vec![
            expected("anchor", "0.9.0"),
            expected("anchor", "1.0.0"),
            expected("beacon", "1.0.0"),
            expected("chart", "1.0.0"),
            expected("fathom", "1.0.0"),
        ])
    );
    let both = vec![expected("beacon", "1.0.0"), expected("gangway", "1.0.0")];
    assert_eq!(shipped(&graph(), &["tool", "jetty"]), Ok(both));
}

#[test]
fn a_name_that_is_no_member_a_parcel_that_ships_nothing_and_a_survey_without_a_graph_are_faults() {
    let foreign = vec![format!("chart {NO_MEMBER}")];
    assert_eq!(shipped(&graph(), &["chart"]), Err(foreign));
    let misspelt = vec![format!("harbour {NO_MEMBER}"), format!("sift-gone {NO_MEMBER}")];
    assert_eq!(shipped(&graph(), &["harbour", "tool", "sift-gone"]), Err(misspelt));
    assert_eq!(shipped(&graph(), &[]), Err(vec![NOTHING_SHIPPED.to_owned()]));
    let graphless = vec![NO_GRAPH.to_owned(), format!("harbor {NO_MEMBER}")];
    assert_eq!(shipped(&json!({}), &["harbor"]), Err(graphless));
    let mut unresolved = graph();
    if let Some(resolve) = unresolved.get_mut("resolve") {
        *resolve = Value::Null;
    }
    let lost = vec![NO_GRAPH.to_owned(), format!("harbor 1.0.0 {UNSURVEYED}")];
    assert_eq!(shipped(&unresolved, &["harbor"]), Err(lost));
    let alone = json!({
        "packages": [package("harbor", "1.0.0")],
        "workspace_members": ["harbor 1.0.0"],
        "resolve": { "nodes": [node("harbor 1.0.0", &[])] },
    });
    assert_eq!(shipped(&alone, &["harbor"]), Err(vec![format!("harbor {BUILT_ALONE}")]));
}

#[test]
fn a_program_built_from_no_crate_of_another_is_named_also_beside_one_that_is() {
    let survey = |light: &[Value]| {
        json!({
            "packages": [package("harbor", "1.0.0"), package("jetty", "1.0.0"), package("beacon", "1.0.0")],
            "workspace_members": ["harbor 1.0.0", "jetty 1.0.0"],
            "resolve": { "nodes": [
                node("harbor 1.0.0", &[normal("jetty 1.0.0"), need("beacon 1.0.0", light)]),
                node("jetty 1.0.0", &[]),
                node("beacon 1.0.0", &[]),
            ]},
        })
    };
    let alone = |name: &str| format!("{name} {BUILT_ALONE}");
    let built = survey(&[Value::Null]);
    assert_eq!(shipped(&built, &["harbor"]), Ok(vec![expected("beacon", "1.0.0")]));
    assert_eq!(shipped(&built, &["harbor", "jetty"]), Err(vec![alone("jetty")]));
    let tested = survey(&[json!("dev")]);
    assert_eq!(shipped(&tested, &["harbor", "jetty"]), Err(vec![alone("harbor"), alone("jetty")]));
}

#[test]
fn a_need_whose_kind_the_survey_does_not_say_counts_as_built() {
    let survey = json!({
        "packages": [package("harbor", "1.0.0"), package("beacon", "1.0.0"), package("chart", "1.0.0")],
        "workspace_members": ["harbor 1.0.0"],
        "resolve": { "nodes": [
            node("harbor 1.0.0", &[json!({ "pkg": "beacon 1.0.0" }), need("chart 1.0.0", &[])]),
            node("beacon 1.0.0", &[]),
            node("chart 1.0.0", &[]),
        ]},
    });
    assert_eq!(shipped(&survey, &["harbor"]), Ok(vec![expected("beacon", "1.0.0"), expected("chart", "1.0.0")]));
}

#[test]
fn a_crate_the_survey_reaches_and_does_not_describe_is_a_fault_named_once() {
    let holed = json!({
        "packages": [package("harbor", "1.0.0"), package("beacon", "1.0.0"), package("chart", "1.0.0")],
        "workspace_members": ["harbor 1.0.0"],
        "resolve": { "nodes": [
            node("harbor 1.0.0", &[normal("beacon 1.0.0"), normal("chart 1.0.0"), normal("unknown 1.0.0")]),
            node("unknown 1.0.0", &[]),
            node("chart 1.0.0", &[]),
        ]},
    });
    let lost = vec![format!("beacon 1.0.0 {UNSURVEYED}"), format!("unknown 1.0.0 {UNSURVEYED}")];
    assert_eq!(shipped(&holed, &["harbor"]), Err(lost));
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
    put(root, "lantern/vendored/engine/LICENSE", "terms of the code built in\n")?;
    put(root, "lantern/vendored/engine/third/notice.txt", "a notice two folders down\n")?;
    put(root, "lantern/vendored/engine/README", "not a licence")?;
    put(root, "lantern/licenses/MIT.txt", "a text kept by its name\n")?;
    put(root, "lantern/src/licensed/mod.rs", "not a licence")?;
    put(root, "pdf/licenses/zlib.txt", "zlib terms\n")?;
    let texts = [root.join("pdf/LICENSE"), root.join("pdf/licenses/zlib.txt")];
    let beside = [Beside { name: "PDFium", version: "chromium/1", texts: &texts }];
    let written = notices(&root.join("own/LICENSE"), &[unfiled(&root.join("lantern"), "MIT OR Zlib")], &beside, &[]);
    let top: Vec<String> = ["COPYING", "Copyright", "Licence.txt", "NOTICE", "license-mit"]
        .iter()
        .map(|name| file(name, &format!("text of {name}")))
        .collect();
    let nested = [
        file("licenses/MIT.txt", "a text kept by its name"),
        file("unlicense", "text of unlicense"),
        file("vendored/engine/LICENSE", "terms of the code built in"),
        file("vendored/engine/third/notice.txt", "a notice two folders down"),
    ];
    let crated: Vec<&str> = top.iter().chain(&nested).map(String::as_str).collect();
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
    assert_eq!(notices(&own, &crates, &beside, &[]), Err(faults));
    Ok(())
}

#[test]
fn neither_a_source_nor_the_licence_of_code_brought_along_speaks_for_a_crate() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    put(root, "own/LICENSE", "sift terms\n")?;
    put(root, "coded/src/notice.rs", "pub fn notice() {}\n")?;
    put(root, "coded/license.h", "int licensed;\n")?;
    put(root, "coded/src/licenses/mod.RS", "")?;
    put(root, "lent/vendored/zlib/LICENSE", "zlib terms\n")?;
    put(root, "lent/vendored/LICENSES/MIT.txt", "MIT terms\n")?;
    let own = root.join("own/LICENSE");
    let untexted = |name: &str| format!("lantern 2.1.0 (MIT) in {}: {UNTEXTED}", root.join(name).display());
    let crates = [unfiled(&root.join("coded"), "MIT"), unfiled(&root.join("lent"), "MIT")];
    assert_eq!(notices(&own, &crates, &[], &[]), Err(vec![untexted("coded"), untexted("lent")]));
    put(root, "coded/LICENSE-2.0", "coded terms\n")?;
    put(root, "lent/Licences/MIT", "lent terms\n")?;
    let whole = [
        format!("{OPENING}\n"),
        section("sift", &[&file("LICENSE", "sift terms")]),
        section("lantern 2.1.0 (MIT)", &[&file("LICENSE-2.0", "coded terms")]),
        section(
            "lantern 2.1.0 (MIT)",
            &[
                &file("Licences/MIT", "lent terms"),
                &file("vendored/LICENSES/MIT.txt", "MIT terms"),
                &file("vendored/zlib/LICENSE", "zlib terms"),
            ],
        ),
    ]
    .concat();
    assert_eq!(notices(&own, &crates, &[], &[]), Ok(whole));
    Ok(())
}

#[test]
fn a_licence_text_that_is_no_utf_8_is_a_fault_and_never_quoted_damaged() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    put(root, "own/LICENSE", "sift terms\n")?;
    put(root, "lantern/LICENSE", "Copyright \u{a9} the lantern makers\n")?;
    let (own, crates) = (root.join("own/LICENSE"), [unfiled(&root.join("lantern"), "MIT")]);
    let whole = [
        format!("{OPENING}\n"),
        section("sift", &[&file("LICENSE", "sift terms")]),
        section("lantern 2.1.0 (MIT)", &[&file("LICENSE", "Copyright \u{a9} the lantern makers")]),
    ];
    assert_eq!(notices(&own, &crates, &[], &[]), Ok(whole.concat()));
    fs::write(root.join("lantern/LICENSE"), b"Copyright \xa9 the lantern makers\n")?;
    let hash = hashed(b"Copyright \xa9 the lantern makers\n");
    let place = root.join("lantern");
    let garbled = format!("lantern 2.1.0 (MIT) in {}: LICENSE {GARBLED} (its hash is {hash})", place.display());
    assert_eq!(notices(&own, &crates, &[], &[]), Err(vec![garbled]));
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
        "resolve": { "nodes": [node("harbor", &[normal("lantern")]), node("lantern", &[])] },
    });
    let found = shipped(&metadata, &["harbor"]).map_err(|faults| faults.join("; "))?;
    let stated = Some(root.join("lantern").join("TERMS.md"));
    assert_eq!(found.iter().map(|one| one.stated.clone()).collect::<Vec<_>>(), [stated]);
    let whole = [
        format!("{OPENING}\n"),
        section("sift", &[&file("LICENSE", "sift terms")]),
        section("lantern 2.1.0", &[&file("LICENSE", "more terms"), &file("TERMS.md", "lantern terms")]),
    ]
    .concat();
    assert_eq!(notices(&root.join("own/LICENSE"), &found, &[], &[]), Ok(whole));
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
    assert_eq!(notices(&own, &[], &beside, &[]), Err(vec![fault]));
    Ok(())
}

#[test]
fn a_licence_file_without_text_is_a_fault_and_one_the_manifest_names_outside_the_crate_is_quoted_by_its_name() -> Tested
{
    let folder = tempdir()?;
    let root = folder.path();
    put(root, "own/LICENSE", "sift terms\n")?;
    put(root, "shared/TERMS", "terms kept above the crate\n")?;
    put(root, "lantern/src/lib.rs", "")?;
    let outside = Shipped { stated: Some(root.join("shared/TERMS")), ..unfiled(&root.join("lantern"), "MIT") };
    let whole = [
        format!("{OPENING}\n"),
        section("sift", &[&file("LICENSE", "sift terms")]),
        section("lantern 2.1.0 (MIT)", &[&file("TERMS", "terms kept above the crate")]),
    ]
    .concat();
    assert_eq!(notices(&root.join("own/LICENSE"), std::slice::from_ref(&outside), &[], &[]), Ok(whole));
    put(root, "lantern/vendored/LICENSE", " \r\n\t\n")?;
    let blank = format!("lantern 2.1.0 (MIT) in {}: vendored/LICENSE {EMPTY}", root.join("lantern").display());
    assert_eq!(notices(&root.join("own/LICENSE"), std::slice::from_ref(&outside), &[], &[]), Err(vec![blank]));
    put(root, "own/LICENSE", "")?;
    put(root, "lantern/vendored/LICENSE", "terms\n")?;
    let own = format!("sift in {}: LICENSE {EMPTY}", root.join("own/LICENSE").display());
    assert_eq!(notices(&root.join("own/LICENSE"), &[outside], &[], &[]), Err(vec![own]));
    Ok(())
}
