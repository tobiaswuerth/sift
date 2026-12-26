use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::files::{relative, walked};

pub const NOTICES_FILE: &str = "NOTICES.txt";
pub const OWN_LICENCE: &str = "LICENSE";
const LICENCE_NAMES: &[&str] = &["LICENSE", "LICENCE", "COPYING", "NOTICE", "UNLICENSE", "COPYRIGHT"];
const LICENCE_FOLDERS: &[&str] = &["LICENSES", "LICENCES"];
const SOURCES: &[&str] = &[
    "asm", "c", "cc", "cpp", "go", "h", "hpp", "java", "js", "json", "ps1", "py", "rs", "s", "sh", "toml", "ts",
    "yaml", "yml",
];
const OPENING: &str = "sift is built from the crates and libraries named below. Each stands with its version, the \
                       licence it declares, and the licence texts and notices its package holds.";
const UNTEXTED: &str = "holds at its top no text named LICENSE, LICENCE, COPYING, NOTICE, UNLICENSE or COPYRIGHT, none \
                        in a folder LICENSES there, and names none in its manifest, so the package cannot carry its \
                        notice: find the text its licence asks for, or replace the crate";
pub const NO_GRAPH: &str = "the survey of the crates holds no graph of what needs what: it must resolve the workspace";
pub const NO_MEMBER: &str = "is named as a crate of the package and is no member of the workspace: correct the parcel";
pub const UNSURVEYED: &str = "is reached in the graph of the survey and not described there, so its notice cannot be \
                              found";
pub const NOTHING_SHIPPED: &str = "the programs of the package are built from no crate of another, which cannot be: \
                                   the survey or the parcel is wrong";
pub const BUILT_ALONE: &str = "is built from no crate of another, which cannot be: the survey or the parcel is wrong";
pub const GARBLED: &str = "is no UTF-8, and read as such it would stand damaged in the notices: the reviewer teaches \
                           xtask/src/notices.rs its encoding";
pub const EMPTY: &str = "is empty: a licence file without its text carries no notice";

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Shipped {
    pub name: String,
    pub version: String,
    pub licence: String,
    pub folder: PathBuf,
    pub stated: Option<PathBuf>,
}

pub struct Beside<'a> {
    pub name: &'a str,
    pub version: &'a str,
    pub texts: &'a [PathBuf],
}

struct Listed<'a> {
    packages: BTreeMap<&'a str, &'a Value>,
    needs: BTreeMap<&'a str, Vec<&'a str>>,
    own: BTreeSet<&'a str>,
}

fn word<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or_default()
}

fn items<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value.get(key).and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

fn built(need: &Value) -> bool {
    let kinds = items(need, "dep_kinds");
    kinds.is_empty() || kinds.iter().any(|kind| kind.get("kind").is_none_or(Value::is_null))
}

fn needed(node: &Value) -> Vec<&str> {
    items(node, "deps").iter().filter(|need| built(need)).map(|need| word(need, "pkg")).collect()
}

fn listed(metadata: &Value) -> Listed<'_> {
    let packages = items(metadata, "packages").iter().map(|package| (word(package, "id"), package)).collect();
    let nodes = metadata.get("resolve").map_or(&[][..], |resolve| items(resolve, "nodes"));
    let needs = nodes.iter().map(|node| (word(node, "id"), needed(node))).collect();
    let own = items(metadata, "workspace_members").iter().filter_map(Value::as_str).collect();
    Listed { packages, needs, own }
}

fn members<'a>(listed: &Listed<'a>, programs: &[&str], faults: &mut Vec<String>) -> Vec<&'a str> {
    let mut found = Vec::new();
    for program in programs {
        let named = |id: &&&str| listed.packages.get(**id).is_some_and(|package| word(package, "name") == *program);
        match listed.own.iter().find(named) {
            Some(id) => {
                let alone = listed.needs.contains_key(id) && reached(listed, vec![*id]).is_subset(&listed.own);
                faults.extend(alone.then(|| format!("{program} {BUILT_ALONE}")));
                found.push(*id);
            }
            None => faults.push(format!("{program} {NO_MEMBER}")),
        }
    }
    found
}

fn reached<'a>(listed: &Listed<'a>, from: Vec<&'a str>) -> BTreeSet<&'a str> {
    let mut waiting = from;
    let mut found = BTreeSet::new();
    while let Some(id) = waiting.pop() {
        if found.insert(id) {
            waiting.extend(listed.needs.get(id).into_iter().flatten().copied());
        }
    }
    found
}

pub fn shipped(metadata: &Value, programs: &[&str]) -> Result<Vec<Shipped>, Vec<String>> {
    let listed = listed(metadata);
    let mut faults = Vec::new();
    if listed.needs.is_empty() {
        faults.push(NO_GRAPH.to_owned());
    }
    let own = members(&listed, programs, &mut faults);
    let mut found = Vec::new();
    for id in reached(&listed, own) {
        match listed.packages.get(id).filter(|_| listed.needs.contains_key(id)) {
            Some(package) if !listed.own.contains(id) => found.push(described(package)),
            Some(_) => {}
            None => faults.push(format!("{id} {UNSURVEYED}")),
        }
    }
    if found.is_empty() && faults.is_empty() {
        faults.push(NOTHING_SHIPPED.to_owned());
    }
    found.sort();
    if faults.is_empty() { Ok(found) } else { Err(faults) }
}

fn described(package: &Value) -> Shipped {
    let manifest = Path::new(word(package, "manifest_path"));
    let folder = manifest.parent().unwrap_or(manifest).to_path_buf();
    let stated = package.get("license_file").and_then(Value::as_str).map(|file| folder.join(file));
    Shipped {
        name: word(package, "name").to_owned(),
        version: word(package, "version").to_owned(),
        licence: word(package, "license").to_owned(),
        folder,
        stated,
    }
}

fn licence(path: &str) -> bool {
    let coded = Path::new(path).extension().map(|kind| kind.to_string_lossy().to_lowercase());
    if coded.is_some_and(|kind| SOURCES.contains(&kind.as_str())) {
        return false;
    }
    let mut parts = path.rsplit('/').map(str::to_uppercase);
    let name = parts.next().unwrap_or_default();
    let named = LICENCE_NAMES.iter().any(|known| name.starts_with(known));
    named || parts.any(|folder| LICENCE_FOLDERS.contains(&folder.as_str()))
}

fn topmost(path: &str) -> bool {
    path.split_once('/').is_none_or(|(folder, _)| LICENCE_FOLDERS.contains(&folder.to_uppercase().as_str()))
}

fn texts(one: &Shipped) -> io::Result<Vec<PathBuf>> {
    let held: Vec<String> = walked(&one.folder, "")?.into_iter().filter(|path| licence(path)).collect();
    if one.stated.is_none() && !held.iter().any(|path| topmost(path)) {
        return Ok(Vec::new());
    }
    let mut found: Vec<PathBuf> =
        one.stated.iter().cloned().chain(held.iter().map(|path| one.folder.join(path))).collect();
    found.sort();
    found.dedup();
    Ok(found)
}

fn titled(one: &Shipped) -> String {
    let declared = if one.licence.is_empty() { String::new() } else { format!(" ({})", one.licence) };
    format!("{} {}{declared}", one.name, one.version)
}

struct Quoted<'a> {
    title: &'a str,
    files: &'a [PathBuf],
    within: Option<&'a Path>,
}

fn label(file: &Path, within: Option<&Path>) -> String {
    let inside = within.filter(|folder| file.starts_with(folder));
    let alone = || file.file_name().unwrap_or_default().to_string_lossy().into_owned();
    inside.map_or_else(alone, |folder| relative(folder, file))
}

fn quoted(asked: &Quoted<'_>) -> io::Result<String> {
    let mut written = format!("\n======== {} ========\n", asked.title);
    for file in asked.files {
        let name = label(file, asked.within);
        let held = String::from_utf8(fs::read(file)?);
        let text = held.map_err(|_foreign| io::Error::other(format!("{name} {GARBLED}")))?.replace("\r\n", "\n");
        if text.trim().is_empty() {
            return Err(io::Error::other(format!("{name} {EMPTY}")));
        }
        let part = format!("\n-------- {name} --------\n\n{}\n", text.trim_end());
        written.push_str(&part);
    }
    Ok(written)
}

pub fn notices(own: &Path, shipped: &[Shipped], beside: &[Beside<'_>]) -> Result<String, Vec<String>> {
    let mut written = format!("{OPENING}\n");
    let mut faults = Vec::new();
    let mut quote = |title: &str, files: io::Result<Vec<PathBuf>>, place: &Path, within: Option<&Path>| {
        let quoted = files.and_then(|files| {
            if files.is_empty() {
                Err(io::Error::other(UNTEXTED))
            } else {
                quoted(&Quoted { title, files: &files, within })
            }
        });
        match quoted {
            Ok(part) => written.push_str(&part),
            Err(error) => faults.push(format!("{title} in {}: {error}", place.display())),
        }
    };
    quote("sift", Ok(vec![own.to_path_buf()]), own, None);
    for library in beside {
        let place = library.texts.first().map_or(own, PathBuf::as_path);
        quote(&format!("{} {}", library.name, library.version), Ok(library.texts.to_vec()), place, None);
    }
    for one in shipped {
        quote(&titled(one), texts(one), &one.folder, Some(&one.folder));
    }
    if faults.is_empty() { Ok(written) } else { Err(faults) }
}
