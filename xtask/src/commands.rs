use std::path::Path;

use std::io::{Read, Write};

use crate::steps::{Gate, Step};
use crate::syntax::{Parsed, Platform};
use crate::{api, excused, expectations, guard, private, proof, seal, sources, syntax};

pub const USAGE: &str = "usage: cargo xtask gate [STEP ...] | bar | message FILE | debt | seal | api | sign | adopt PACKAGE | prove PACKAGE | attest PACKAGE BY | mutants PLATFORM";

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

fn message(root: &Path, file: &Path, say: &mut dyn FnMut(&str)) -> bool {
    let faults = match std::fs::read_to_string(file) {
        Ok(text) => private::message_faults(root, &text),
        Err(error) => vec![format!("the commit message {} cannot be read: {error}", file.display())],
    };
    for fault in &faults {
        say(fault);
    }
    faults.is_empty()
}

fn sealed(root: &Path, say: &mut dyn FnMut(&str)) -> bool {
    let placed = seal::seal(root).and_then(|()| seal::place_guard(root, &std::env::current_exe()?));
    match placed {
        Ok(guard) => {
            say(&format!("sealed; the guard runs from {}", guard.display()));
            true
        }
        Err(error) => {
            say(&format!("the seal could not be written: {error}"));
            false
        }
    }
}

type Record = fn(&Path, &[Parsed<'_>]) -> std::io::Result<usize>;

fn recorded(root: &Path, what: &str, record: Record, say: &mut dyn FnMut(&str)) -> bool {
    let sources = match sources::read(root) {
        Ok(sources) => sources,
        Err(error) => {
            say(&format!("the sources under {} cannot be read: {error}", root.display()));
            return false;
        }
    };
    let trees = syntax::parse(&sources);
    for fault in &trees.faults {
        say(fault);
    }
    if !trees.faults.is_empty() {
        return false;
    }
    match record(root, &trees.parsed) {
        Ok(count) => {
            say(&format!("{count} {what} recorded"));
            true
        }
        Err(error) => {
            say(&format!("{what} cannot be written: {error}"));
            false
        }
    }
}

pub fn run(arguments: &[String], root: &Path, plan: &Gate<'_>, say: &mut dyn FnMut(&str)) -> bool {
    let words: Vec<&str> = arguments.iter().map(String::as_str).collect();
    match words.as_slice() {
        ["gate", ..] => gate(arguments.get(1..).unwrap_or_default(), root, plan.full, say),
        ["bar"] => bar(root, plan.bar, say),
        ["message", file] => message(root, Path::new(file), say),
        ["seal"] => sealed(root, say),
        ["api"] => recorded(root, "public interfaces", api::record, say),
        ["sign"] => recorded(root, "expectations", expectations::sign, say),
        _ => proving(&words, root, say),
    }
}

fn proving(words: &[&str], root: &Path, say: &mut dyn FnMut(&str)) -> bool {
    match words {
        ["debt"] => proof::debt(root, say),
        ["adopt", package] => proof::adopt(root, package, say),
        ["prove", package] => {
            let tool = proof::Tool { root, mutate: &proof::cargo_mutants, excused: excused::EXCUSED };
            proof::prove(&tool, package, say)
        }
        ["attest", package, by] => proof::attest(root, package, by, say),
        ["mutants", word] => {
            let Some(target) = platform_target(word) else {
                say(USAGE);
                return false;
            };
            let tool = proof::Tool { root, mutate: &proof::cargo_mutants, excused: excused::EXCUSED };
            proof::platform_mutants(&tool, target, say)
        }
        _ => {
            say(USAGE);
            false
        }
    }
}

fn platform_target(word: &str) -> Option<Platform> {
    match word {
        "unix" => Some(Platform::Unix),
        "windows" => Some(Platform::Windows),
        _ => None,
    }
}

pub const SUCCESS: u8 = 0;
pub const FAILURE: u8 = 1;

#[must_use]
pub fn spoken(arguments: &[String], root: &Path, input: &mut dyn Read, out: &mut dyn Write) -> u8 {
    let mut unsaid = false;
    let code = exit(arguments, root, input, &mut |text| unsaid |= writeln!(out, "{text}").is_err());
    if unsaid && code == SUCCESS { FAILURE } else { code }
}

#[must_use]
pub fn guarded(root: &Path, input: &mut dyn Read, say: &mut dyn FnMut(&str)) -> u8 {
    let mut call = String::new();
    if input.read_to_string(&mut call).is_err() {
        call.clear();
    }
    guard::refusal(root, &call).map_or(SUCCESS, |reason| {
        say(&reason);
        guard::BLOCKED
    })
}

pub fn exit(arguments: &[String], root: &Path, input: &mut dyn Read, say: &mut dyn FnMut(&str)) -> u8 {
    if arguments == ["guard"] {
        return guarded(root, input, say);
    }
    if run(arguments, root, &crate::steps::GATE, say) { SUCCESS } else { FAILURE }
}
