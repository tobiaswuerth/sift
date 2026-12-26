use std::collections::{BTreeMap, BTreeSet};

use crate::files::RUST_FILE;
use crate::sources::Source;

pub const MOD_FILE: &str = "a module's root lies beside its folder and is named like it (`pack.rs` beside `pack/`): \
                            rename this file";
pub const LONE: &str = "a folder that holds one module groups nothing: put the module beside its parent, or split \
                        the parent so that what belongs together lies in the folder";
const JUDGED: [&str; 2] = ["crates/", "xtask/"];
const CODE: &[&str] = &["src/", "tests/suite/"];
const ROOT_FILE: &str = "mod.rs";

#[must_use]
pub fn faults(sources: &[Source]) -> Vec<String> {
    let judged = |source: &&Source| {
        JUDGED.iter().any(|top| source.path.starts_with(top))
            && CODE.iter().any(|below| source.within().starts_with(below))
    };
    let paths: Vec<&str> = sources.iter().filter(judged).map(|source| source.path.as_str()).collect();
    let roots = paths.iter().filter(|path| path.ends_with(&format!("/{ROOT_FILE}")));
    let mut found: Vec<String> = roots.map(|path| format!("{path}: {MOD_FILE}")).collect();
    let mut held: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for path in &paths {
        let within = sources_folder(path);
        let mut at = *path;
        while let Some((folder, name)) = at.rsplit_once('/') {
            if folder.len() <= within {
                break;
            }
            if name != ROOT_FILE {
                held.entry(folder).or_default().insert(name.strip_suffix(RUST_FILE).unwrap_or(name));
            }
            at = folder;
        }
    }
    let lone = held.iter().filter(|(_, modules)| modules.len() == 1);
    found.extend(lone.map(|(folder, _)| format!("{folder}: {LONE}")));
    found
}

fn sources_folder(path: &str) -> usize {
    let ends = CODE.iter().filter_map(|below| Some(path.find(&format!("/{below}"))?.saturating_add(below.len())));
    ends.min().unwrap_or(path.len())
}
