pub mod bans;
pub mod comments;
pub mod duplicates;
pub mod idioms;
pub mod layers;
pub mod methods;
pub mod names;
pub mod sizes;
pub mod sources;
pub mod steps;

use std::path::Path;

use steps::Step;

pub const USAGE: &str = "usage: cargo xtask gate [STEP ...]";

pub fn run(arguments: &[String], root: &Path, steps: &[Step], say: &mut dyn FnMut(&str)) -> bool {
    let (command, named) = arguments.split_first().map_or(("", &[][..]), |(first, rest)| (first.as_str(), rest));
    let wanted = |step: &&Step| named.is_empty() || named.iter().any(|name| name == step.name);
    let chosen: Vec<&Step> = steps.iter().filter(wanted).collect();
    if command != "gate" || chosen.is_empty() {
        say(USAGE);
        return false;
    }
    let mut green = true;
    for step in chosen {
        let passed = step.passed(root, say);
        say(&format!("{} {}", if passed { "pass" } else { "FAIL" }, step.name));
        green &= passed;
    }
    green
}

#[must_use]
pub fn structure(root: &Path) -> Vec<String> {
    let sources = match sources::read(root) {
        Ok(sources) => sources,
        Err(error) => {
            return vec![format!("the sources under {} cannot be read: {error}", root.display())];
        }
    };
    let mut faults = match layers::packages("cargo", root) {
        Ok(packages) => layers::faults(&packages),
        Err(fault) => vec![fault],
    };
    faults.extend(sizes::faults(&sources));
    faults.extend(methods::faults(&sources));
    faults.extend(bans::faults(&sources, bans::BANS));
    faults.extend(comments::faults(&sources));
    faults.extend(idioms::faults(&sources));
    faults.extend(names::faults(&sources));
    faults.extend(duplicates::faults(&sources));
    faults
}
