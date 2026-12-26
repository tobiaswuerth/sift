use std::io::{Read, Write};
use std::path::Path;

use crate::children::TURN_ABOVE;
use crate::grounds::Grounds;
use crate::steps::{Gate, Step};
use crate::syntax::{Parsed, Platform};
use crate::turns::{self, Above, Asked};
use crate::{api, excused, expectations, guard, private, proof, seal, sources, syntax};

pub const USAGE: &str = "usage: cargo xtask gate [STEP ...] | bar | message FILE | debt | seal | api | sign | adopt PACKAGE | prove PACKAGE | attest PACKAGE BY | mutants PLATFORM";

pub const TREELESS: &str = "the gate tool works on the checkout it is started in, and neither this folder nor one above it holds \
                            xtask/Cargo.toml: start it in a checkout of sift";

struct Called<'a> {
    words: &'a [String],
    root: &'a Path,
    plan: &'a Gate<'a>,
}

fn alone(called: &Called<'_>, say: &mut dyn FnMut(&str), act: impl FnOnce(&mut dyn FnMut(&str)) -> bool) -> bool {
    let told = std::env::var_os(TURN_ABOVE);
    let above = told.map(|said| Above::read(&said.to_string_lossy()).unwrap_or_default());
    let run = called.words.join(" ");
    let asked = Asked { root: called.root, run: &run, clock: called.plan.clock, above: above.as_ref() };
    turns::alone(&asked, say, act)
}

fn stepped(chosen: &[&Step], root: &Path, say: &mut dyn FnMut(&str)) -> bool {
    let mut green = true;
    for step in chosen {
        let passed = step.passed(root, say);
        say(&format!("{} {}", if passed { "pass" } else { "FAIL" }, step.name));
        green &= passed;
    }
    green
}

fn gate(called: &Called<'_>, steps: &[Step], named: &[String], say: &mut dyn FnMut(&str)) -> bool {
    let wanted = |step: &&Step| named.is_empty() || named.iter().any(|name| name == step.name);
    let chosen: Vec<&Step> = steps.iter().filter(wanted).collect();
    if chosen.is_empty() {
        say(USAGE);
        return false;
    }
    if chosen.iter().any(|step| called.plan.alone.contains(&step.name)) {
        alone(called, say, |say| stepped(&chosen, called.root, say))
    } else {
        stepped(&chosen, called.root, say)
    }
}

fn bar(called: &Called<'_>, say: &mut dyn FnMut(&str)) -> bool {
    if seal::stamped(called.root) {
        say("pass bar: this tree passed it already");
        return true;
    }
    let green = gate(called, called.plan.bar, &[], say);
    if green && let Err(error) = seal::stamp(called.root) {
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
    let called = Called { words: arguments, root, plan };
    match words.as_slice() {
        ["gate", ..] => gate(&called, plan.full, arguments.get(1..).unwrap_or_default(), say),
        ["bar"] => bar(&called, say),
        ["message", file] => message(root, Path::new(file), say),
        ["seal"] => sealed(root, say),
        ["api"] => recorded(root, "public interfaces", api::record, say),
        ["sign"] => recorded(root, "expectations", expectations::sign, say),
        _ => proving(&words, &called, say),
    }
}

fn proving(words: &[&str], called: &Called<'_>, say: &mut dyn FnMut(&str)) -> bool {
    let root = called.root;
    let tool = proof::Tool { root, mutate: &proof::cargo_mutants, excused: excused::EXCUSED };
    match words {
        ["debt"] => proof::debt(root, say),
        ["adopt", package] => proof::adopt(root, package, say),
        ["prove", package] => alone(called, say, |say| proof::prove(&tool, package, say)),
        ["attest", package, by] => proof::attest(root, package, by, say),
        ["mutants", word] => {
            let Some(target) = platform_target(word) else {
                say(USAGE);
                return false;
            };
            if target == Platform::host() {
                alone(called, say, |say| proof::platform_mutants(&tool, target, say))
            } else {
                proof::platform_mutants(&tool, target, say)
            }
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

fn written(out: &mut dyn Write, act: impl FnOnce(&mut dyn FnMut(&str)) -> u8) -> u8 {
    let mut unsaid = false;
    let code = act(&mut |text| unsaid |= writeln!(out, "{text}").is_err());
    if unsaid && code == SUCCESS { FAILURE } else { code }
}

#[must_use]
pub fn spoken(arguments: &[String], root: &Path, input: &mut dyn Read, out: &mut dyn Write) -> u8 {
    written(out, |say| exit(arguments, root, input, say))
}

pub struct Start<'a> {
    pub stand: &'a Path,
    pub built: &'a Path,
}

#[must_use]
pub fn started(arguments: &[String], start: &Start<'_>, input: &mut dyn Read, out: &mut dyn Write) -> u8 {
    let tree = if guarding(arguments) { Some(start.built) } else { sources::tree(start.stand) };
    match tree {
        Some(root) => spoken(arguments, root, input, out),
        None => written(out, |say| {
            say(TREELESS);
            FAILURE
        }),
    }
}

fn guarding(arguments: &[String]) -> bool {
    arguments == ["guard"]
}

#[must_use]
pub fn guarded(root: &Path, input: &mut dyn Read, say: &mut dyn FnMut(&str)) -> u8 {
    let mut call = String::new();
    if input.read_to_string(&mut call).is_err() {
        call.clear();
    }
    guard::refusal(&Grounds::read(root, std::env::temp_dir()), &call).map_or(SUCCESS, |reason| {
        say(&reason);
        guard::BLOCKED
    })
}

pub fn exit(arguments: &[String], root: &Path, input: &mut dyn Read, say: &mut dyn FnMut(&str)) -> u8 {
    if guarding(arguments) {
        return guarded(root, input, say);
    }
    if run(arguments, root, &crate::steps::GATE, say) { SUCCESS } else { FAILURE }
}
