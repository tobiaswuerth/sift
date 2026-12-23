use xtask::allowed::Allowed;
use xtask::bounds::{self, UNBOUNDED_CHANNEL, UNBOUNDED_FIELD, UNNEEDED_BOUND};
use xtask::sized::SIZED;
use xtask::unbounded::BOUNDS;

use crate::{parsed_faults, source};

const CODE: &str = "use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;
use std::sync::mpsc;
use std::sync::mpsc::channel as chan;

const BOUND: usize = 4;
const NAME: &str = \"not a bound\";

type Items = Vec<u8>;
type Loop = Other;
type Other = Loop;

struct Engine {
    held: Mutex<Held>,
    loose: Loose,
    aliased: Items,
    plain: u8,
    cycle: Loop,
    tuple: Tuple,
    unit: Unit,
}

struct Held {
    items: Items,
    rows: VecDeque<u8>,
}

struct Loose {
    values: Vec<u8>,
}

struct Detached {
    hidden: Vec<u8>,
}

struct Tuple(Vec<u8>);

struct Unit;

trait Declared {
    fn missing(&self);
}

impl Held {
    fn full(&self) -> bool {
        self.items.len() >= BOUND
    }
}

fn chat(sender: mpsc::Sender<u8>) {
    let (one, _) = mpsc::channel();
    let (two, _) = mpsc::unbounded_channel();
    let (three, _) = mpsc::sync_channel(BOUND);
    let (four, _) = chan();
    let five = channel(4);
    let called = (make)(1);
    drop((one, two, three, four, five, called, sender));
}

fn touch(held: Held, tuple: Tuple) -> bool {
    let _ = tuple.0;
    held.items.len() >= BOUND
}
";

const TESTS: &str = "use sift_one::BOUND;

trait Missing {
    fn gone(&self);
}

fn helper() {}

fn assert_bound(value: usize) {
    assert_eq!(value, BOUND);
}

#[test]
fn a_bound_has_a_value() {
    assert_bound(4);
}
";

fn at(path: &str, line: usize, said: &str) -> String {
    format!("{path}:{line}: {said}")
}

fn field(path: &str, line: usize, kind: &str, field: &str) -> String {
    at(path, line, &format!("{kind}.{field}: {UNBOUNDED_FIELD}"))
}

#[test]
fn channels_without_a_capacity_and_fields_without_a_checked_bound_are_named() {
    let path = "crates/one/src/a.rs";
    let sources = [source(path, CODE), source("crates/one/tests/suite/main.rs", TESTS)];
    let faults = parsed_faults(&sources, |parsed| bounds::faults(parsed, &[]));
    let channel = |line: usize, kind: &str| at(path, line, &format!("chat: {kind}: {UNBOUNDED_CHANNEL}"));
    let expected = [
        channel(51, "channel"),
        channel(52, "unbounded_channel"),
        channel(54, "channel"),
        field(path, 16, "Engine", "aliased"),
        field(path, 25, "Held", "rows"),
        field(path, 29, "Loose", "values"),
        field(path, 36, "Tuple", "0"),
    ];
    assert_eq!(faults, expected);
}

#[test]
fn an_allowed_place_is_not_named_and_one_no_longer_needed_is_reported() {
    let path = "crates/one/src/a.rs";
    let sources = [source(
        path,
        "use std::sync::mpsc;\nstruct Worker { sent: Vec<u8> }\nfn start() { let (tx, _rx) = mpsc::channel(); }\n",
    )];
    let faults = parsed_faults(&sources, |parsed| bounds::faults(parsed, &[]));
    assert_eq!(
        faults,
        [at(path, 3, &format!("start: channel: {UNBOUNDED_CHANNEL}")), field(path, 2, "Worker", "sent"),]
    );
    let allowed = [
        Allowed { place: "crates/one/src/a.rs Worker", kind: "sent", hash: "", reason: "a fictional bound" },
        Allowed { place: "crates/one/src/a.rs start", kind: "channel", hash: "", reason: "a fictional capacity" },
        Allowed { place: "crates/one/src/a.rs", kind: "bound", hash: "", reason: "a fictional whole file" },
        Allowed { place: "crates/two/src/b.rs Other", kind: "rows", hash: "", reason: "a fictional absent file" },
    ];
    let trees = xtask::syntax::parse(&sources);
    let kept = bounds::faults(&trees.parsed, &allowed);
    assert_eq!(kept, [format!("crates/one/src/a.rs bound {UNNEEDED_BOUND}")]);
}

#[test]
fn a_reachable_field_without_a_test_asserting_its_constant_is_named() {
    let path = "crates/two/src/a.rs";
    let code = "const LIMIT: usize = 2;\nstruct Collection { held: Vec<u8> }\nimpl Collection { fn touch(&self) { let _ = self.held.len() + LIMIT; } }\n";
    let sources = [source(path, code), source("crates/two/tests/suite/main.rs", "fn helper() {}\n")];
    let faults = parsed_faults(&sources, |parsed| bounds::faults(parsed, &[]));
    assert_eq!(faults, [field(path, 2, "Collection", "held")]);
    let asserted =
        [source(path, code), source("crates/two/tests/suite/main.rs", "#[test]\nfn t() { assert_eq!(LIMIT, 2); }\n")];
    let clean = parsed_faults(&asserted, |parsed| bounds::faults(parsed, &[]));
    assert_eq!(clean, Vec::<String>::new());
}

#[test]
fn every_bound_exception_names_its_reason() {
    assert_eq!(BOUNDS.iter().chain(SIZED).filter(|entry| entry.reason.trim().is_empty()).count(), 0);
}

#[test]
fn a_field_that_grows_with_the_input_is_listed_apart_from_one_bounded_elsewhere() {
    let grows = |reason: &str| reason.contains("input size");
    assert_eq!(SIZED.iter().filter(|entry| !grows(entry.reason)).map(|entry| entry.place).collect::<Vec<_>>(), [""; 0]);
    assert_eq!(BOUNDS.iter().filter(|entry| grows(entry.reason)).map(|entry| entry.place).collect::<Vec<_>>(), [""; 0]);
}
