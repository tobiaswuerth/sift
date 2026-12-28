use xtask::allowed::Allowed;
use xtask::bounds::{self, UNBOUNDED_CHANNEL, UNBOUNDED_FIELD, UNNEEDED_BOUND};
use xtask::sized::SIZED;
use xtask::unbounded::BOUNDS;
use xtask::unbounded_above::BOUNDS_ABOVE;
use xtask::unbounded_models::BOUNDS_OF_MODELS;
use xtask::unbounded_talks::BOUNDS_OF_TALKS;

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
        "use std::sync::mpsc;\nstruct Worker { sent: Vec<u8>, turn: Mutex<u8> }\nfn start() { let (tx, _rx) = mpsc::channel(); }\n",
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
    let code = "const LIMIT: usize = 2;\nstruct Collection { held: Vec<u8>, turn: Mutex<u8> }\nimpl Collection { fn touch(&self) { self.held.truncate(LIMIT); } }\n";
    let sources = [source(path, code), source("crates/two/tests/suite/main.rs", "fn helper() {}\n")];
    let faults = parsed_faults(&sources, |parsed| bounds::faults(parsed, &[]));
    assert_eq!(faults, [field(path, 2, "Collection", "held")]);
    let asserted =
        [source(path, code), source("crates/two/tests/suite/main.rs", "#[test]\nfn t() { assert_eq!(LIMIT, 2); }\n")];
    let clean = parsed_faults(&asserted, |parsed| bounds::faults(parsed, &[]));
    assert_eq!(clean, Vec::<String>::new());
}

#[test]
fn a_slice_a_long_lived_type_may_own_is_a_collection_in_every_form() {
    let path = "crates/one/src/a.rs";
    let faults = |kind: &str, bound: &str| {
        let code = format!(
            "const LIMIT: usize = 2;\ntype Row = Box<[u8]>;\nstruct Worker<'a> {{ held: {kind}, turn: Mutex<u8> }}\n\
             fn fits(worker: &Worker<'_>) -> bool {{ worker.held.len() <= {bound} }}\n"
        );
        let tests = "#[test]\nfn t() { assert_eq!(LIMIT, 2); }\n";
        parsed_faults(&[source(path, &code), source("crates/one/tests/suite/main.rs", tests)], |parsed| {
            bounds::faults(parsed, &[])
        })
    };
    let owned =
        ["Box<[u8]>", "Arc<[Mutex<u8>]>", "Rc<[u8]>", "Cow<'a, [u8]>", "Option<Box<[String]>>", "Row", "&'a Row"];
    for kind in owned {
        assert_eq!(faults(kind, "2"), [field(path, 3, "Worker", "held")], "{kind}");
        assert_eq!(faults(kind, "LIMIT"), Vec::<String>::new(), "{kind}");
    }
    for kind in ["&'a [u8]", "&'a mut [u8]", "[u8; 4]", "Box<[u8; 4]>", "Box<str>", "String", "Cow<'a, str>"] {
        assert_eq!(faults(kind, "2"), Vec::<String>::new(), "{kind}");
    }
    assert_eq!(faults("&'a [Vec<u8>]", "2"), [field(path, 3, "Worker", "held")]);
}

fn below() -> impl Iterator<Item = &'static Allowed> {
    BOUNDS.iter().chain(BOUNDS_OF_TALKS).chain(BOUNDS_OF_MODELS)
}

#[test]
fn the_lists_of_bounds_below_the_sync_are_kept_by_what_they_hold() {
    let crates_of = |list: &'static [Allowed]| -> Vec<&'static str> {
        let mut named: Vec<&str> = list.iter().filter_map(|entry| entry.place.split('/').nth(1)).collect();
        named.sort_unstable();
        named.dedup();
        named
    };
    assert_eq!(crates_of(BOUNDS_OF_TALKS), ["proto"]);
    assert_eq!(crates_of(BOUNDS_OF_MODELS), ["agent", "encode", "infer", "model", "plan"]);
    assert_eq!(crates_of(BOUNDS), ["core", "index", "reach", "sched", "store", "tls"]);
}

#[test]
fn every_bound_exception_names_its_reason() {
    assert_eq!(below().chain(BOUNDS_ABOVE).chain(SIZED).filter(|entry| entry.reason.trim().is_empty()).count(), 0);
}

#[test]
fn a_field_that_grows_with_the_input_is_listed_apart_from_one_bounded_elsewhere() {
    let grows = |reason: &str| reason.contains("input size");
    assert_eq!(SIZED.iter().filter(|entry| !grows(entry.reason)).map(|entry| entry.place).collect::<Vec<_>>(), [""; 0]);
    let elsewhere = below().chain(BOUNDS_ABOVE);
    assert_eq!(elsewhere.filter(|entry| grows(entry.reason)).map(|entry| entry.place).collect::<Vec<_>>(), [""; 0]);
}

#[test]
fn a_bound_held_elsewhere_is_listed_by_the_side_of_the_sync_its_crate_stands_on() {
    let above = |entry: &&Allowed| {
        ["sync", "search", "engine", "serve", "cli"]
            .iter()
            .any(|name| entry.place.starts_with(&format!("crates/{name}/")))
    };
    let misplaced = below().filter(above).chain(BOUNDS_ABOVE.iter().filter(|entry| !above(entry)));
    assert_eq!(misplaced.map(|entry| entry.place).collect::<Vec<_>>(), [""; 0]);
}

#[test]
fn a_collection_under_another_name_is_a_collection_still() {
    let path = "crates/one/src/a.rs";
    let code = "use std::collections::{HashMap as Table, VecDeque as Line, hash_map as _};\nuse crate::rows::Rows as Kept;\nstruct Worker { held: Table<u8, u8>, waiting: Arc<Mutex<Line<u8>>>, kept: Kept }\n";
    let rows = source("crates/one/src/rows.rs", "pub struct Rows { all: Vec<u8> }");
    let faults = parsed_faults(&[source(path, code), rows], |parsed| bounds::faults(parsed, &[]));
    let named = [
        field(path, 3, "Worker", "held"),
        field(path, 3, "Worker", "waiting"),
        field("crates/one/src/rows.rs", 1, "Rows", "all"),
    ];
    assert_eq!(faults, named);
}

#[test]
fn a_constant_that_limits_nothing_is_no_bound() {
    let path = "crates/one/src/a.rs";
    let faults = |used: &str| {
        let code = format!(
            "const LIMIT: usize = 2;\nstruct Worker {{ held: Vec<u8>, turn: Mutex<u8> }}\nfn f(worker: &mut Worker) {{ {used} }}\n"
        );
        let tests = "#[test]\nfn t() { assert_eq!(LIMIT, 2); }\n";
        parsed_faults(&[source(path, &code), source("crates/one/tests/suite/main.rs", tests)], |parsed| {
            bounds::faults(parsed, &[])
        })
    };
    let limits = [
        "if worker.held.len() == LIMIT {}",
        "if worker.held.len() < other(LIMIT) {}",
        "worker.held.truncate(LIMIT);",
        "worker.held.drain(..LIMIT);",
        "let left = LIMIT.saturating_sub(worker.held.len());",
        "if matches!(worker.held.len() >= LIMIT, true) {}",
    ];
    assert_eq!(limits.map(faults), [const { Vec::<String>::new() }; 6]);
    let idle = [
        "sleep(Duration::from_millis(LIMIT)); worker.held.push(1);",
        "worker.held.len() + LIMIT;",
        "if one < two {} worker.held.push(LIMIT);",
        "if name.len() > LIMIT { return; } worker.held.push(1);",
        "let count = worker.held.len(); if count >= LIMIT { return; }",
    ];
    assert_eq!(idle.map(faults), std::array::from_fn::<_, 5, _>(|_| vec![field(path, 2, "Worker", "held")]));
}

fn told(code: &str) -> Vec<String> {
    parsed_faults(&[source("crates/one/src/a.rs", code)], |parsed| bounds::faults(parsed, &[]))
}

#[test]
fn every_collection_in_a_type_that_holds_shared_state_is_known() {
    let path = "crates/one/src/a.rs";
    let kinds = ["Vec", "VecDeque", "HashMap", "BTreeMap", "HashSet", "BTreeSet", "BinaryHeap", "LinkedList"];
    let held = |shared: &str, kind: &str| told(&format!("struct Held {{ rows: {kind}<u8>, state: {shared} }}"));
    assert_eq!(kinds.map(|kind| held("Mutex<u8>", kind)), kinds.map(|_| vec![field(path, 1, "Held", "rows")]));
    let states = [
        "Arc<Mutex<u8>>",
        "RwLock<u8>",
        "Condvar",
        "OnceLock<u8>",
        "OnceCell<u8>",
        "Option<JoinHandle<()>>",
        "Receiver<u8>",
        "SyncSender<u8>",
        "watch::Sender<bool>",
        "Semaphore",
        "AtomicU64",
        "Arc<Notify>",
        "LazyLock<u8>",
        "Barrier",
    ];
    assert_eq!(states.map(|state| held(state, "Vec")), states.map(|_| vec![field(path, 1, "Held", "rows")]));
    assert_eq!(["u8", "Arc<u8>", "Clock"].map(|state| held(state, "Vec")), [const { Vec::<String>::new() }; 3]);
}

#[test]
fn a_collection_in_a_variant_is_judged_as_one_in_a_struct() {
    let path = "crates/one/src/a.rs";
    let text = "struct Engine { state: Mutex<State> }
enum State { Idle, Waiting(Vec<u8>), Busy { jobs: Vec<u8>, most: u8 }, Deep(Inner) }
enum Inner { Rows { rows: Vec<u8> } }
enum Shared { Held(Mutex<u8>, Vec<u8>) }
enum Loose { Rows(Vec<u8>) }";
    let expected = [
        field(path, 2, "State", "Waiting.0"),
        field(path, 2, "State", "Busy.jobs"),
        field(path, 3, "Inner", "Rows.rows"),
        field(path, 4, "Shared", "Held.1"),
    ];
    assert_eq!(told(text), expected);
}

#[test]
fn a_variant_is_bounded_where_the_name_it_is_taken_by_is_limited() {
    let path = "crates/one/src/a.rs";
    let faults = |taken: &str| {
        let code = format!(
            "const LIMIT: usize = 2;\nenum Held {{ Busy {{ jobs: Vec<u8>, turn: Mutex<u8> }} }}\nfn f(held: &Held) {{ {taken} }}\n"
        );
        let tests = "#[test]\nfn t() { assert_eq!(LIMIT, 2); }\n";
        parsed_faults(&[source(path, &code), source("crates/one/tests/suite/main.rs", tests)], |parsed| {
            bounds::faults(parsed, &[])
        })
    };
    assert_eq!(faults("let Held::Busy { jobs, .. } = held; jobs.len() < LIMIT;"), Vec::<String>::new());
    let named = [field(path, 2, "Held", "Busy.jobs")];
    assert_eq!(faults("let Held::Busy { jobs, .. } = held; other.len() < LIMIT;"), named);
}

#[test]
fn shared_state_behind_another_name_makes_a_root_and_two_meanings_of_one_name_are_both_followed() {
    let path = "crates/one/src/a.rs";
    let code = "type Pieces = Receiver<io::Result<Vec<u8>>>;
use std::sync::Mutex as Lock;
struct Tethered { pieces: Pieces, held: Vec<u8> }
struct Locked { state: Lock<u8>, rows: Vec<u8> }
struct Plain { rows: Vec<u8> }";
    let named =
        [field(path, 3, "Tethered", "pieces"), field(path, 3, "Tethered", "held"), field(path, 4, "Locked", "rows")];
    assert_eq!(told(code), named);
    let one = "use std::collections::VecDeque as Queue;\nstruct Worker { waiting: Queue<u8>, turn: Mutex<u8> }";
    let two = "use crate::line::Line as Queue;\npub struct Line { width: u8 }\nstruct Other { one: Queue }";
    let sources = [source(path, one), source("crates/one/src/line.rs", two)];
    let found = parsed_faults(&sources, |parsed| bounds::faults(parsed, &[]));
    assert_eq!(found, [field(path, 2, "Worker", "waiting")]);
}

#[test]
fn a_field_is_bounded_by_a_comparison_of_its_own_type_and_not_by_a_cut_that_only_reads() {
    let path = "crates/one/src/a.rs";
    let faults = |held: &str, used: &str| {
        let code = format!("const LIMIT: usize = 2;\nstruct Worker{held}\n{used}\n");
        let tests = "#[test]\nfn t() { assert_eq!(LIMIT, 2); assert_eq!(MOST, 2); }\n";
        parsed_faults(&[source(path, &code), source("crates/one/tests/suite/main.rs", tests)], |parsed| {
            bounds::faults(parsed, &[])
        })
    };
    let named = " { held: Vec<u8>, turn: Mutex<u8> }";
    let bounded = [
        (named, "impl Worker { fn add(&mut self) { if self.held.len() < LIMIT { self.held.push(1); } } }"),
        (named, "impl Worker { const MOST: usize = 2; fn add(&mut self) { if self.held.len() < Self::MOST {} } }"),
        ("(Mutex<u8>, Vec<u8>);", "impl Worker { fn add(&mut self) { if self.1.len() < LIMIT { self.1.push(1); } } }"),
    ];
    assert_eq!(bounded.map(|(held, used)| faults(held, used)), [const { Vec::<String>::new() }; 3]);
    let loose = [
        "impl Worker { fn shown(&self) -> Vec<&u8> { self.held.iter().take(LIMIT).collect() } }",
        "impl Worker { fn shown(&self) -> usize { self.held.chunks(LIMIT).count() } }",
        "struct Other { held: Vec<u8> }\nimpl Other { fn add(&mut self) { if self.held.len() < LIMIT {} } }",
    ];
    assert_eq!(
        loose.map(|used| faults(named, used)),
        std::array::from_fn::<_, 3, _>(|_| vec![field(path, 2, "Worker", "held")])
    );
    let numbered = faults("(Mutex<u8>, Vec<u8>);", "impl Worker { fn add(&mut self) { self.1.push(1); } }");
    assert_eq!(numbered, [field(path, 2, "Worker", "1")]);
}

#[test]
fn a_comparison_ties_all_it_names_and_nothing_that_was_named_outside_it() {
    let path = "crates/one/src/a.rs";
    let faults = |used: &str| {
        let code = format!(
            "const LIMIT: usize = 2;\nstruct Worker {{ held: Vec<u8>, turn: Mutex<u8> }}\nfn f(worker: &mut Worker) {{ {used} }}\n"
        );
        let tests = "#[test]\nfn t() { assert_eq!(LIMIT, 2); }\n";
        parsed_faults(&[source(path, &code), source("crates/one/tests/suite/main.rs", tests)], |parsed| {
            bounds::faults(parsed, &[])
        })
    };
    assert_eq!(faults("if LIMIT.min(other) > worker.held.len() {}"), Vec::<String>::new());
    let named = [field(path, 2, "Worker", "held")];
    assert_eq!(faults("drop(LIMIT); if worker.held.len() < 3 {}"), named);
}
