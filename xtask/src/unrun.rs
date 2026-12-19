use std::collections::BTreeMap;
use std::path::Path;

use serde_json::Value;

use crate::processes::{Run, command};

pub const MEASURED: &[&str] = &["llvm-cov", "report", "--json"];
const UNRUN: &str = "no test runs this function or closure: test it, or remove it if nothing can reach it";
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

fn seen(function: &Value, root: &Path) -> Option<Seen> {
    let file = function.get("filenames")?.get(0)?.as_str()?;
    let path = Path::new(file).strip_prefix(root).ok()?.to_string_lossy().replace('\\', "/");
    let region = function.get("regions")?.get(0)?;
    let (line, column) = (region.get(0)?.as_u64()?, region.get(1)?.as_u64()?);
    let ran = function.get("count")?.as_u64()? > 0;
    path.contains("/src/").then_some(Seen { place: Place { path, line, column }, ran })
}

#[must_use]
pub fn unrun(report: &str, root: &Path) -> Vec<String> {
    let parsed: Value = match serde_json::from_str(report) {
        Ok(parsed) => parsed,
        Err(error) => return vec![format!("{UNPARSED}: {error}")],
    };
    let exports = parsed.get("data").and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
    let functions = exports.iter().filter_map(|export| export.get("functions")?.as_array()).flatten();
    let mut places: BTreeMap<Place, bool> = BTreeMap::new();
    for found in functions.filter_map(|function| seen(function, root)) {
        let ran = places.entry(found.place).or_insert(false);
        *ran = *ran || found.ran;
    }
    let never = places.into_iter().filter(|(_, ran)| !ran);
    never.map(|(place, _)| format!("{}:{}:{}: {UNRUN}", place.path, place.line, place.column)).collect()
}

pub fn explain(report: &Run, root: &Path, say: &mut dyn FnMut(&str)) {
    match command(report, root).current_dir(root).output() {
        Ok(output) => unrun(&String::from_utf8_lossy(&output.stdout), root).iter().for_each(|fault| say(fault)),
        Err(error) => say(&format!("{} did not start: {error}", report.program)),
    }
}
