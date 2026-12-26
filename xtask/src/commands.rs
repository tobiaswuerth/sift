use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use crate::attests::{self, Attack};
use crate::children::TURN_ABOVE;
use crate::events::{self, Station};
use crate::grounds::homestead;
use crate::guard::{self, Answer};
use crate::posted::{self, Placed};
use crate::pushes::{self, Judging, Remote};
use crate::stamp::{self, Sight};
use crate::steps::{Gate, Step};
use crate::syntax::{Parsed, Platform};
use crate::tries::Tool;
use crate::turns::{self, Above, Asked, Wall};
use crate::{api, census, expectations, private, proof, recording, seal, sources, syntax};

pub const USAGE: &str = "usage: cargo xtask gate [STEP ...] | bar | message FILE | pushed REMOTE ADDRESS | debt | seal | api | sign | adopt PACKAGE | prove PACKAGE | attest PACKAGE BY COMMIT | mutants PLATFORM | census CRATE";

pub const FAILED_STEPS: &str = "the steps that failed:";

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
    turns::alone(&asked, say, |say| current(called.root, say) && act(say))
}

fn current(root: &Path, say: &mut dyn FnMut(&str)) -> bool {
    let old = outdated(root, std::env::current_exe());
    if let Some(old) = &old {
        say(old);
    }
    old.is_none()
}

fn stepped(chosen: &[&Step], root: &Path, say: &mut dyn FnMut(&str)) -> bool {
    let mut failed = Vec::new();
    for step in chosen {
        let passed = step.passed(root, say);
        say(&format!("{} {}", if passed { "pass" } else { "FAIL" }, step.name));
        failed.extend((!passed).then_some(step.name));
    }
    if chosen.len() > 1 && !failed.is_empty() {
        say(&format!("{FAILED_STEPS} {}", failed.join(", ")));
    }
    failed.is_empty()
}

fn known(steps: &[Step], named: &[String], say: &mut dyn FnMut(&str)) -> bool {
    let every: Vec<&str> = steps.iter().map(|step| step.name).collect();
    let strange: Vec<&String> = named.iter().filter(|word| !every.contains(&word.as_str())).collect();
    for word in &strange {
        say(&format!("`{word}` is no step of the gate, so nothing was run: name one of {}", every.join(", ")));
    }
    strange.is_empty()
}

fn gate(called: &Called<'_>, steps: &[Step], named: &[String], say: &mut dyn FnMut(&str)) -> bool {
    if steps.is_empty() {
        say(USAGE);
        return false;
    }
    let wanted = |step: &&Step| named.is_empty() || named.iter().any(|name| name == step.name);
    let chosen: Vec<&Step> = steps.iter().filter(wanted).collect();
    known(steps, named, say) && in_turn(called, &chosen, say, |say| stepped(&chosen, called.root, say))
}

fn in_turn(
    called: &Called<'_>,
    chosen: &[&Step],
    say: &mut dyn FnMut(&str),
    act: impl FnOnce(&mut dyn FnMut(&str)) -> bool,
) -> bool {
    if chosen.iter().any(|step| step.check.alone()) { alone(called, say, act) } else { act(say) }
}

fn judge() -> std::io::Result<String> {
    std::env::current_exe().and_then(|program| stamp::judging(&program))
}

fn seen(root: &Path, say: &mut dyn FnMut(&str)) -> Option<Sight> {
    match judge().and_then(|judge| Sight::taken(root, &judge)) {
        Ok(sight) => Some(sight),
        Err(error) => {
            say(&format!("the tree cannot be read, so nobody could tell what the bar checked: {error}"));
            None
        }
    }
}

fn unmoved(before: &Sight, after: &Sight, say: &mut dyn FnMut(&str)) -> bool {
    let changed = after.since(before);
    let Some(first) = changed.first() else { return true };
    let others = changed.len().saturating_sub(1);
    let more = if others == 0 { String::new() } else { format!(" and {others} more") };
    say(&format!(
        "the tree changed while the bar ran, so what it checked is not what lies here now: let the tree rest and run \
         the bar again. Changed: {first}{more}"
    ));
    false
}

#[must_use]
pub fn outdated(root: &Path, program: io::Result<PathBuf>) -> Option<String> {
    match program.and_then(|program| posted::newer(root, &program)) {
        Ok(None) => None,
        Ok(Some(source)) => Some(format!("{source} {}", posted::OUTDATED)),
        Err(error) => Some(format!("whether this gate tool is as new as its sources cannot be told: {error}")),
    }
}

fn certified(steps: &[&Step], root: &Path, say: &mut dyn FnMut(&str)) -> bool {
    let Some(before) = seen(root, say) else { return false };
    let whole = stepped(steps, root, say) && seen(root, say).is_some_and(|after| unmoved(&before, &after, say));
    if whole && let Err(error) = stamp::stamp(root, &before) {
        say(&format!("the pass could not be stamped: {error}"));
    }
    whole
}

fn bar(called: &Called<'_>, say: &mut dyn FnMut(&str)) -> bool {
    let steps = called.plan.bar.iter();
    if judge().is_ok_and(|judge| stamp::stamped(called.root, &judge)) {
        let beyond: Vec<&Step> = steps.filter(|step| step.looks_beyond_the_tree()).collect();
        let green = stepped(&beyond, called.root, say);
        if green {
            say("pass bar: this tree passed it already");
        }
        return green;
    }
    let all: Vec<&Step> = steps.collect();
    in_turn(called, &all, say, |say| certified(&all, called.root, say))
}

fn message(root: &Path, file: &Path, say: &mut dyn FnMut(&str)) -> bool {
    let faults = match std::fs::read_to_string(file) {
        Ok(text) => {
            let kept = private::kept(&text);
            [private::message_faults(root, kept), private::message_leaks(root, kept, private::SCANNER)].concat()
        }
        Err(error) => vec![format!("the commit message {} cannot be read: {error}", file.display())],
    };
    for fault in &faults {
        say(fault);
    }
    faults.is_empty()
}

fn sealed(root: &Path, say: &mut dyn FnMut(&str)) -> bool {
    if let Err(error) = seal::seal(root) {
        say(&format!("the seal could not be written: {error}"));
        return false;
    }
    let placed = std::env::current_exe().and_then(|program| posted::place(root, &program));
    say(&match &placed {
        Ok(Placed::Here(guard)) => format!("sealed; the guard runs from {}", guard.display()),
        Ok(Placed::Elsewhere(checkout)) => format!(
            "sealed; the guard is placed from the main checkout alone: once this change has landed there, run \
             `cargo xtask seal` in {}",
            checkout.display()
        ),
        Err(error) => format!(
            "the seal is written, but the guard could not be placed, so the one before it still stands: {error}: run \
             `cargo xtask seal` again"
        ),
    });
    placed.is_ok()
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
        ["seal"] => recording::alone(root, say, |say| sealed(root, say)),
        ["api"] => recording::alone(root, say, |say| recorded(root, "public interfaces", api::record, say)),
        ["sign"] => recording::alone(root, say, |say| recorded(root, "expectations", expectations::sign, say)),
        _ => proving(&words, &called, say),
    }
}

fn proving(words: &[&str], called: &Called<'_>, say: &mut dyn FnMut(&str)) -> bool {
    let root = called.root;
    let tool = Tool::installed(root);
    match words {
        ["census", name] => census::told(root, name, say),
        ["debt"] => proof::debt(root, say),
        ["adopt", package] => recording::alone(root, say, |say| proof::adopt(root, package, say)),
        ["prove", package] => alone(called, say, |say| proof::prove(&tool, package, say)),
        ["attest", package, by, commit] => {
            recording::alone(root, say, |say| attests::attest(root, &Attack { package, by, commit }, say))
        }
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

pub struct Outputs<'a> {
    pub said: &'a mut dyn Write,
    pub answered: &'a mut dyn Write,
}

#[must_use]
pub fn handed(answer: Answer, outputs: &mut Outputs<'_>) -> u8 {
    match answer {
        Answer::Passed => SUCCESS,
        Answer::Refused(reason) => written(outputs.said, |say| {
            say(&reason);
            guard::BLOCKED
        }),
        Answer::Told(context) => written(outputs.answered, |say| {
            say(&context);
            SUCCESS
        }),
    }
}

#[must_use]
pub fn started(arguments: &[String], start: &Start<'_>, input: &mut dyn Read, outputs: &mut Outputs<'_>) -> u8 {
    if arguments == ["guard"] {
        return handed(guarded(start.built, input), outputs);
    }
    match sources::tree(start.stand) {
        Some(root) => spoken(arguments, root, input, outputs.said),
        None => written(outputs.said, |say| {
            say(TREELESS);
            FAILURE
        }),
    }
}

fn stationed(root: &Path) -> Station<'_> {
    Station { root, temp: std::env::temp_dir(), clock: &Wall }
}

#[must_use]
pub fn guarded(root: &Path, input: &mut dyn Read) -> Answer {
    let mut call = String::new();
    if input.read_to_string(&mut call).is_err() {
        call.clear();
    }
    let root = std::env::current_exe().map_or_else(|_unnamed| root.to_path_buf(), |program| homestead(root, &program));
    let (place, said) = (root.clone(), call.clone());
    let judge = move || events::answer(&stationed(&place), &said);
    guard::answered(judge, guard::JUDGING_TIME).unwrap_or_else(|| events::silence(&stationed(&root), &call))
}

fn pushed(root: &Path, remote: Remote<'_>, input: &mut dyn Read, say: &mut dyn FnMut(&str)) -> u8 {
    let mut told = String::new();
    let heard = input.read_to_string(&mut told).and_then(|_| judge());
    let faults = match heard {
        Ok(judge) => pushes::faults(root, &told, &Judging { scanner: private::SCANNER, judge: &judge, remote }),
        Err(error) => vec![format!("{}: {error}", pushes::UNHEARD_PUSH)],
    };
    for fault in &faults {
        say(fault);
    }
    if faults.is_empty() { SUCCESS } else { FAILURE }
}

pub fn exit(arguments: &[String], root: &Path, input: &mut dyn Read, say: &mut dyn FnMut(&str)) -> u8 {
    if !current(root, say) {
        return FAILURE;
    }
    if let [word, name, address] = arguments
        && word == "pushed"
    {
        return pushed(root, Remote { name, address }, input, say);
    }
    if run(arguments, root, &crate::steps::GATE, say) { SUCCESS } else { FAILURE }
}
