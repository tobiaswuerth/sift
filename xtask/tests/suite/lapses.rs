use xtask::allowed::Allowed;
use xtask::lapses::{LAPSED, faults, hashes};
use xtask::syntax;

use crate::source;

const PATH: &str = "crates/one/src/a.rs";
const BEFORE: &str = "pub struct Held {
    kept: Vec<u8>,
}

static SHARED: Lock = Lock::new();

impl Held {
    fn close(&self) {
        self.end().ok();
    }
}

enum Kind {
    One,
}

union Bits {
    low: u8,
}

const MOST: usize = 4;

type Row = Vec<u8>;

trait Kept {
    fn keep(&self);
}
";
const SPACED: &str = "pub struct Held { kept: Vec<u8>, }
static SHARED: Lock =
    Lock::new();
impl Held {
    fn close(&self) {

        self.end()
            .ok();
    }
}
enum Kind { One, }
union Bits { low: u8, }
const MOST: usize =
    4;
type Row =
    Vec<u8>;
trait Kept { fn keep(&self); }
";
const AFTER: &str = "pub struct Held {
    kept: Vec<u16>,
}

static SHARED: Lock = Lock::fresh();

impl Held {
    fn close(&self) {
        self.finish().ok();
    }
}

enum Kind {
    One,
    Two,
}

union Bits {
    low: u16,
}

const MOST: usize = 5;

type Row = Vec<u16>;

trait Kept {
    fn keep(&mut self);
}
";
const PLACES: [&str; 8] = ["Held::close", "Held", "SHARED", "Kind", "Bits", "MOST", "Row", "Kept"];

fn hash(text: &str, place: &str) -> String {
    let sources = [source(PATH, text)];
    let trees = syntax::parse(&sources);
    hashes(&trees.parsed).get(&format!("{PATH} {place}")).cloned().unwrap_or_default()
}

fn kept(text: String) -> &'static str {
    Box::leak(text.into_boxed_str())
}

fn lapsed(text: &str, entries: &[Allowed]) -> Vec<String> {
    let sources = [source(PATH, text)];
    let trees = syntax::parse(&sources);
    faults(&trees.parsed, &[entries])
}

const fn entry(place: &'static str, hash: &'static str) -> Allowed {
    Allowed { place, kind: "kept", hash, reason: "a fictional reason" }
}

fn listed() -> Vec<Allowed> {
    PLACES.iter().map(|place| entry(kept(format!("{PATH} {place}")), kept(hash(BEFORE, place)))).collect()
}

#[test]
fn an_entry_with_the_hash_of_its_code_passes_also_when_only_the_spacing_changed() {
    assert_eq!(PLACES.map(|place| hash(BEFORE, place).len()), [32; 8]);
    assert_eq!(lapsed(BEFORE, &listed()), Vec::<String>::new());
    assert_eq!(lapsed(SPACED, &listed()), Vec::<String>::new());
}

#[test]
fn an_entry_whose_function_type_constant_or_static_changed_is_named_with_the_new_hash() {
    let wanted: Vec<String> =
        PLACES.iter().map(|place| format!("{PATH} {place} kept: {LAPSED} {}", hash(AFTER, place))).collect();
    assert_eq!(lapsed(AFTER, &listed()), wanted);
    let changed: Vec<bool> = PLACES.iter().map(|place| hash(AFTER, place) != hash(BEFORE, place)).collect();
    assert_eq!(changed, [true; 8]);
}

#[test]
fn an_entry_for_a_place_that_is_gone_is_left_to_the_check_that_names_it_unneeded() {
    let gone = [entry("crates/one/src/a.rs Held::open", "0"), entry("crates/one/src/gone.rs Held", "0")];
    assert_eq!(lapsed(BEFORE, &gone), Vec::<String>::new());
}

#[test]
fn functions_of_one_title_in_a_file_are_hashed_together() {
    let twice = "impl Held {\n    fn close(&self) {}\n}\n\nimpl Held {\n    fn close(&self, late: bool) {}\n}\n";
    let once = "impl Held {\n    fn close(&self) {}\n}\n";
    assert_ne!(hash(twice, "Held::close"), hash(once, "Held::close"));
    assert_eq!(hash(once, "Held::open"), "");
}

const POOL: &str = "pub struct Pool {
    waiting: Vec<u8>,
}

impl Pool {
    fn take(&mut self) {
        self.waiting.truncate(MOST);
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        self.waiting.clear();
    }
}

fn beside() {}
";

#[test]
fn an_entry_on_a_type_lapses_when_a_method_of_the_type_changes_and_not_when_other_code_does() {
    let unbounded = POOL.replace("self.waiting.truncate(MOST);", "self.waiting.push(0);");
    let dropped = POOL.replace("self.waiting.clear();", "self.waiting.shrink_to_fit();");
    let elsewhere = POOL.replace("fn beside() {}", "fn beside() { let _ = 1; }");
    for changed in [&unbounded, &dropped] {
        assert_ne!(hash(changed, "Pool"), hash(POOL, "Pool"));
    }
    assert_eq!(hash(&elsewhere, "Pool"), hash(POOL, "Pool"));
    assert_eq!(hash(&unbounded, "Pool::drop"), hash(POOL, "Pool::drop"));
    assert_ne!(hash(&unbounded, "Pool::take"), hash(POOL, "Pool::take"));
    let listed = [entry(kept(format!("{PATH} Pool")), kept(hash(POOL, "Pool")))];
    assert_eq!(lapsed(POOL, &listed), Vec::<String>::new());
    assert_eq!(lapsed(&elsewhere, &listed), Vec::<String>::new());
    let renewed = format!("{PATH} Pool kept: {LAPSED} {}", hash(&unbounded, "Pool"));
    assert_eq!(lapsed(&unbounded, &listed), [renewed]);
}

#[test]
fn an_entry_for_a_whole_file_lapses_when_anything_in_the_file_changes() {
    let whole = |text: &str| {
        let sources = [source(PATH, text)];
        let trees = syntax::parse(&sources);
        hashes(&trees.parsed).get(PATH).cloned().unwrap_or_default()
    };
    let listed = [entry(PATH, kept(whole(POOL)))];
    assert_eq!(whole(POOL).len(), 32);
    assert_eq!(lapsed(POOL, &listed), Vec::<String>::new());
    assert_eq!(lapsed(&POOL.replace("fn beside() {}", "fn  beside()  {}"), &listed), Vec::<String>::new());
    let changed = POOL.replace("fn beside() {}", "fn beside() { let _ = 1; }");
    assert_eq!(lapsed(&changed, &listed), [format!("{PATH} kept: {LAPSED} {}", whole(&changed))]);
}

#[test]
fn every_entry_of_the_three_lists_carries_a_hash_and_a_function_is_hashed_as_the_ledger_hashes_it() {
    use xtask::allowed::{ALLOWED, GLOBALS};
    use xtask::sized::SIZED;
    use xtask::unbounded::BOUNDS;
    let hashed = |hash: &str| hash.len() == 32 && hash.chars().all(|letter| letter.is_ascii_hexdigit());
    let all = [ALLOWED, GLOBALS, BOUNDS, SIZED];
    let unhashed = all.iter().flat_map(|list| list.iter()).filter(|entry| !hashed(entry.hash));
    let bare: Vec<&str> = unhashed.map(|entry| entry.place).collect();
    assert_eq!(bare, Vec::<&str>::new());
    let sources = [source(PATH, POOL)];
    let trees = syntax::parse(&sources);
    let ledger: Vec<String> = xtask::ledger::known(&trees.parsed).into_iter().map(|known| known.hash).collect();
    let ours = ["Pool::take", "Pool::drop", "beside"].map(|place| hash(POOL, place));
    assert_eq!(ledger, ours);
}
