use xtask::allowed::Allowed;
use xtask::bans::Scope;
use xtask::bounds::{self, ROOTS, UNBOUNDED_CHANNEL, UNBOUNDED_FIELD, UNNEEDED_BOUND};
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
    let code = "const LIMIT: usize = 2;\nstruct Collection { held: Vec<u8> }\nimpl Collection { fn touch(&self) { self.held.truncate(LIMIT); } }\n";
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
            "const LIMIT: usize = 2;\ntype Row = Box<[u8]>;\nstruct Worker<'a> {{ held: {kind} }}\n\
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
            "const LIMIT: usize = 2;\nstruct Worker {{ held: Vec<u8> }}\nfn f(worker: &mut Worker) {{ {used} }}\n"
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
    ];
    assert_eq!(idle.map(faults), std::array::from_fn::<_, 3, _>(|_| vec![field(path, 2, "Worker", "held")]));
}

#[test]
fn every_root_of_the_long_lived_types_is_a_type_of_the_product() -> crate::Tested {
    let sources = xtask::sources::read(crate::real_root())?;
    let product: Vec<_> = sources.iter().filter(|source| xtask::bans::scoped(source, Scope::Product)).collect();
    let there = |root: &&&str| {
        product.iter().any(|source| source.lines.iter().any(|line| line.contains(&format!("struct {root}"))))
    };
    assert_eq!(ROOTS.iter().filter(|root| !there(root)).collect::<Vec<_>>(), Vec::<&&str>::new());
    Ok(())
}

#[test]
fn every_collection_and_every_root_is_known() {
    let path = "crates/one/src/a.rs";
    let kinds = ["Vec", "VecDeque", "HashMap", "BTreeMap", "HashSet", "BTreeSet", "BinaryHeap", "LinkedList"];
    let held = |root: &str, kind: &str| {
        let sources = [source(path, &format!("struct {root} {{ held: {kind}<u8> }}"))];
        parsed_faults(&sources, |parsed| bounds::faults(parsed, &[]))
    };
    assert_eq!(kinds.map(|kind| held("Worker", kind)), kinds.map(|_| vec![field(path, 1, "Worker", "held")]));
    let roots = ["Engine", "Collection", "Worker", "Process", "Calls", "Run", "Pass", "Chain"];
    assert_eq!(roots.map(|root| held(root, "Vec")), roots.map(|root| vec![field(path, 1, root, "held")]));
    assert_eq!(held("Other", "Vec"), Vec::<String>::new());
}
