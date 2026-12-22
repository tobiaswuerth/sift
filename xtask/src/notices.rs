use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::Value;

pub const NOTICES_FILE: &str = "NOTICES.txt";
pub const OWN_LICENCE: &str = "LICENSE";
const LICENCE_NAMES: &[&str] = &["LICENSE", "LICENCE", "COPYING", "NOTICE", "UNLICENSE", "COPYRIGHT"];
const OPENING: &str = "sift is built from the crates and libraries named below. Each stands with its version, the \
                       licence it declares, and the licence texts and notices its package holds.";
const UNTEXTED: &str = "holds no file named LICENSE, LICENCE, COPYING, NOTICE, UNLICENSE or COPYRIGHT and names none in \
                        its manifest, so the package cannot carry its notice: find the text its licence asks for, or \
                        replace the crate";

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
    items(need, "dep_kinds").iter().any(|kind| kind.get("kind").is_none_or(Value::is_null))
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

#[must_use]
pub fn shipped(metadata: &Value, programs: &[&str]) -> Vec<Shipped> {
    let listed = listed(metadata);
    let named = |id: &&str| listed.packages.get(*id).is_some_and(|package| programs.contains(&word(package, "name")));
    let mut waiting: Vec<&str> = listed.own.iter().copied().filter(named).collect();
    let mut reached = BTreeSet::new();
    while let Some(id) = waiting.pop() {
        if reached.insert(id) {
            waiting.extend(listed.needs.get(id).into_iter().flatten().copied());
        }
    }
    let foreign = reached.iter().filter(|id| !listed.own.contains(*id)).filter_map(|id| listed.packages.get(id));
    let mut found: Vec<Shipped> = foreign.map(|package| described(package)).collect();
    found.sort();
    found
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

fn texts(one: &Shipped) -> io::Result<Vec<PathBuf>> {
    let mut found: Vec<PathBuf> = one.stated.iter().cloned().collect();
    for entry in fs::read_dir(&one.folder)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().to_uppercase();
        if entry.file_type()?.is_file() && LICENCE_NAMES.iter().any(|known| name.starts_with(known)) {
            found.push(entry.path());
        }
    }
    found.sort();
    found.dedup();
    Ok(found)
}

fn titled(one: &Shipped) -> String {
    let declared = if one.licence.is_empty() { String::new() } else { format!(" ({})", one.licence) };
    format!("{} {}{declared}", one.name, one.version)
}

fn quoted(title: &str, files: &[PathBuf]) -> io::Result<String> {
    let mut written = format!("\n======== {title} ========\n");
    for file in files {
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        let text = String::from_utf8_lossy(&fs::read(file)?).replace("\r\n", "\n");
        let part = format!("\n-------- {name} --------\n\n{}\n", text.trim_end());
        written.push_str(&part);
    }
    Ok(written)
}

pub fn notices(own: &Path, shipped: &[Shipped], beside: &[Beside<'_>]) -> Result<String, Vec<String>> {
    let mut written = format!("{OPENING}\n");
    let mut faults = Vec::new();
    let mut quote = |title: &str, files: io::Result<Vec<PathBuf>>, place: &Path| {
        let quoted = files
            .and_then(|files| if files.is_empty() { Err(io::Error::other(UNTEXTED)) } else { quoted(title, &files) });
        match quoted {
            Ok(part) => written.push_str(&part),
            Err(error) => faults.push(format!("{title} in {}: {error}", place.display())),
        }
    };
    quote("sift", Ok(vec![own.to_path_buf()]), own);
    for library in beside {
        let place = library.texts.first().map_or(own, PathBuf::as_path);
        quote(&format!("{} {}", library.name, library.version), Ok(library.texts.to_vec()), place);
    }
    for one in shipped {
        quote(&titled(one), texts(one), &one.folder);
    }
    if faults.is_empty() { Ok(written) } else { Err(faults) }
}
