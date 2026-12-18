pub mod approved;
pub mod bans;
pub mod comments;
pub mod complexity;
pub mod duplicates;
pub mod guard;
pub mod layers;
pub mod ledger;
pub mod manifests;
pub mod methods;
pub mod names;
pub mod private;
pub mod proof;
pub mod ratchet;
pub mod rings;
pub mod seal;
pub mod shapes;
pub mod sizes;
pub mod sources;
pub mod steps;
pub mod structure;
pub mod syntax;
pub mod tools;
pub mod trials;

use std::path::Path;

use steps::{Gate, Step};

pub const USAGE: &str =
    "usage: cargo xtask gate [STEP ...] | bar | debt | seal | adopt PACKAGE | prove PACKAGE | attest PACKAGE BY";

fn gate(named: &[String], root: &Path, steps: &[Step], say: &mut dyn FnMut(&str)) -> bool {
    let wanted = |step: &&Step| named.is_empty() || named.iter().any(|name| name == step.name);
    let chosen: Vec<&Step> = steps.iter().filter(wanted).collect();
    if chosen.is_empty() {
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

fn bar(root: &Path, steps: &[Step], say: &mut dyn FnMut(&str)) -> bool {
    if seal::stamped(root) {
        say("pass bar: this tree passed it already");
        return true;
    }
    let green = gate(&[], root, steps, say);
    if green && let Err(error) = seal::stamp(root) {
        say(&format!("the pass could not be stamped: {error}"));
    }
    green
}

fn sealed(root: &Path, say: &mut dyn FnMut(&str)) -> bool {
    match seal::seal(root) {
        Ok(()) => true,
        Err(error) => {
            say(&format!("the seal could not be written: {error}"));
            false
        }
    }
}

pub fn run(arguments: &[String], root: &Path, plan: &Gate<'_>, say: &mut dyn FnMut(&str)) -> bool {
    let words: Vec<&str> = arguments.iter().map(String::as_str).collect();
    match words.as_slice() {
        ["gate", ..] => gate(arguments.get(1..).unwrap_or_default(), root, plan.full, say),
        ["bar"] => bar(root, plan.bar, say),
        ["debt"] => proof::debt(root, say),
        ["seal"] => sealed(root, say),
        ["adopt", package] => proof::adopt(root, package, say),
        ["prove", package] => proof::prove(&proof::Tool { root, mutate: &proof::cargo_mutants }, package, say),
        ["attest", package, by] => proof::attest(root, package, by, say),
        _ => {
            say(USAGE);
            false
        }
    }
}
