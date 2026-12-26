use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde_json::Value;

use crate::coverage::{Lines, proves};

pub const UNRUN: &str = "no test runs this function or closure: test it, or remove it if nothing can reach it";
const UNPARSED: &str = "the coverage report could not be read";

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Place {
    path: String,
    line: u64,
    column: u64,
}

struct Seen {
    place: Place,
    ran: bool,
}

fn listed<'a>(export: &'a Value, list: &str) -> &'a [Value] {
    export.get(list).and_then(Value::as_array).map_or(&[][..], Vec::as_slice)
}

fn seen(function: &Value, root: &Path, measured: &BTreeSet<&str>) -> Option<Seen> {
    let file = function.get("filenames")?.get(0)?.as_str().filter(|file| measured.contains(file))?;
    let path = Path::new(file).strip_prefix(root).ok()?.to_string_lossy().replace('\\', "/");
    let region = function.get("regions")?.get(0)?;
    let (line, column) = (region.get(0)?.as_u64()?, region.get(1)?.as_u64()?);
    let ran = proves(function.get("count")?.as_u64()?);
    path.contains("/src/").then_some(Seen { place: Place { path, line, column }, ran })
}

#[must_use]
pub fn unrun(report: &str, root: &Path, lines: &Lines) -> Vec<String> {
    let parsed: Value = match serde_json::from_str(report) {
        Ok(parsed) => parsed,
        Err(error) => return vec![format!("{UNPARSED}: {error}")],
    };
    let mut places: BTreeMap<Place, bool> = BTreeMap::new();
    for export in listed(&parsed, "data") {
        let measured: BTreeSet<&str> =
            listed(export, "files").iter().filter_map(|file| file.get("filename")?.as_str()).collect();
        for found in listed(export, "functions").iter().filter_map(|function| seen(function, root, &measured)) {
            let ran = places.entry(found.place).or_insert(false);
            *ran = *ran || found.ran;
        }
    }
    let known = |place: &Place| lines.get(&place.path).and_then(|entries| entries.get(&place.line)) == Some(&true);
    let never = places.into_iter().filter(|(place, ran)| !ran && !known(place));
    never.map(|(place, _)| format!("{}:{}:{}: {UNRUN}", place.path, place.line, place.column)).collect()
}
