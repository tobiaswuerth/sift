use xtask::allowed::Allowed;
use xtask::lapses::{GONE, LAPSED, List, faults};
use xtask::syntax;

use crate::source;

const LIST: &str = "xtask/src/fictional.rs";
pub(crate) const PATH: &str = "crates/one/src/a.rs";
pub(crate) const BEFORE: &str = "pub struct Held {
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
    fn keep(&self) {
        static INNER: Lock = Lock::new();
    }
}

const _: () = {
    static HIDDEN: Lock = Lock::new();
};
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
trait Kept { fn keep(&self) {
    static INNER: Lock =
        Lock::new();
} }
const _: () = {
    static HIDDEN: Lock =
        Lock::new();
};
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
    fn keep(&mut self) {
        static INNER: Lock = Lock::fresh();
    }
}

const _: () = {
    static HIDDEN: Lock = Lock::fresh();
};
";
const PLACES: [&str; 10] = ["Held::close", "Held", "SHARED", "Kind", "Bits", "MOST", "Row", "Kept", "INNER", "HIDDEN"];

pub(crate) struct Written<'a> {
    pub(crate) path: &'a str,
    pub(crate) text: &'a str,
}

pub(crate) const fn written<'a>(path: &'a str, text: &'a str) -> Written<'a> {
    Written { path, text }
}

pub(crate) fn lapsed(files: &[Written<'_>], entries: &[Allowed]) -> Vec<String> {
    let sources: Vec<_> = files.iter().map(|file| source(file.path, file.text)).collect();
    let trees = syntax::parse(&sources);
    faults(&trees.parsed, &[List { file: LIST, entries }])
}

pub(crate) fn kept(text: String) -> &'static str {
    Box::leak(text.into_boxed_str())
}

pub(crate) const fn entry(place: &'static str, hash: &'static str) -> Allowed {
    Allowed { place, kind: "kept", hash, reason: "a fictional reason" }
}

pub(crate) fn said(entry: &Allowed, what: &str) -> String {
    format!("{LIST}: {} {} {what}", entry.place, entry.kind)
}

pub(crate) fn hashed(files: &[Written<'_>], entry: &Allowed) -> String {
    let stale = [Allowed { hash: "stale", ..*entry }];
    let told = lapsed(files, &stale).concat();
    told.strip_prefix(&said(entry, &format!("{LAPSED} "))).unwrap_or(&told).to_owned()
}

pub(crate) fn hash(text: &str, place: &str) -> String {
    hashed(&[written(PATH, text)], &entry(kept(format!("{PATH} {place}")), ""))
}

fn listed() -> Vec<Allowed> {
    PLACES.iter().map(|place| entry(kept(format!("{PATH} {place}")), kept(hash(BEFORE, place)))).collect()
}

#[test]
fn an_entry_with_the_hash_of_its_code_passes_also_when_only_the_spacing_changed() {
    assert_eq!(PLACES.map(|place| hash(BEFORE, place).len()), [32; 10]);
    assert_eq!(lapsed(&[written(PATH, BEFORE)], &listed()), Vec::<String>::new());
    assert_eq!(lapsed(&[written(PATH, SPACED)], &listed()), Vec::<String>::new());
}

#[test]
fn an_entry_whose_function_type_constant_or_static_changed_is_named_with_its_list_and_the_new_hash() {
    let wanted: Vec<String> =
        PLACES.iter().map(|place| format!("{LIST}: {PATH} {place} kept {LAPSED} {}", hash(AFTER, place))).collect();
    assert_eq!(lapsed(&[written(PATH, AFTER)], &listed()), wanted);
    let changed: Vec<bool> = PLACES.iter().map(|place| hash(AFTER, place) != hash(BEFORE, place)).collect();
    assert_eq!(changed, [true; 10]);
}

#[test]
fn an_entry_whose_place_or_whose_whole_file_is_gone_is_named() {
    let gone = [
        entry("crates/one/src/a.rs Held::open", "0"),
        entry("crates/one/src/gone.rs Held", "0"),
        entry("crates/one/src/gone.rs", "0"),
        entry("crates/gone/src/a.rs Held", "0"),
    ];
    let wanted = gone.map(|entry| said(&entry, GONE));
    assert_eq!(lapsed(&[written(PATH, BEFORE)], &gone), wanted);
}

#[test]
fn functions_of_one_title_in_a_file_are_hashed_together() {
    let twice = "impl Held {\n    fn close(&self) {}\n}\n\nimpl Held {\n    fn close(&self, late: bool) {}\n}\n";
    let once = "impl Held {\n    fn close(&self) {}\n}\n";
    assert_eq!([hash(twice, "Held::close").len(), hash(once, "Held::close").len()], [32; 2]);
    assert_ne!(hash(twice, "Held::close"), hash(once, "Held::close"));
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
    assert_eq!(lapsed(&[written(PATH, POOL)], &listed), Vec::<String>::new());
    assert_eq!(lapsed(&[written(PATH, &elsewhere)], &listed), Vec::<String>::new());
    let renewed = format!("{LIST}: {PATH} Pool kept {LAPSED} {}", hash(&unbounded, "Pool"));
    assert_eq!(lapsed(&[written(PATH, &unbounded)], &listed), [renewed]);
}

#[test]
fn an_entry_for_a_whole_file_lapses_when_anything_in_the_file_changes() {
    let whole = |text: &str| hashed(&[written(PATH, text)], &entry(PATH, ""));
    let listed = [entry(PATH, kept(whole(POOL)))];
    assert_eq!(whole(POOL).len(), 32);
    assert_eq!(lapsed(&[written(PATH, POOL)], &listed), Vec::<String>::new());
    let spaced = POOL.replace("fn beside() {}", "fn  beside()  {}");
    assert_eq!(lapsed(&[written(PATH, &spaced)], &listed), Vec::<String>::new());
    let changed = POOL.replace("fn beside() {}", "fn beside() { let _ = 1; }");
    let renewed = format!("{LIST}: {PATH} kept {LAPSED} {}", whole(&changed));
    assert_eq!(lapsed(&[written(PATH, &changed)], &listed), [renewed]);
}

#[test]
fn every_entry_of_the_lists_carries_a_hash_and_a_function_is_hashed_as_the_ledger_hashes_it() {
    use xtask::structure::ALLOWLISTS;
    let hashed = |hash: &str| hash.len() == 32 && hash.chars().all(|letter| letter.is_ascii_hexdigit());
    let low = [ALLOWLISTS.unbounded, ALLOWLISTS.talk_bounds, ALLOWLISTS.model_bounds].concat();
    let high = [ALLOWLISTS.sync_bounds, ALLOWLISTS.unbounded_above, ALLOWLISTS.sized].concat();
    let bounds = [low.as_slice(), high.as_slice()].concat();
    let all = [ALLOWLISTS.hazards, ALLOWLISTS.model_hazards, ALLOWLISTS.globals, &bounds];
    let unhashed = all.iter().flat_map(|list| list.iter()).filter(|entry| !hashed(entry.hash));
    let bare: Vec<&str> = unhashed.map(|entry| entry.place).collect();
    assert_eq!(bare, Vec::<&str>::new());
    let sources = [source(PATH, POOL)];
    let trees = syntax::parse(&sources);
    let ledger: Vec<String> = xtask::ledger::known(&trees.parsed).into_iter().map(|known| known.hash).collect();
    let ours = ["Pool::take", "Pool::drop", "beside"].map(|place| hash(POOL, place));
    assert_eq!(ledger, ours);
}

fn reasoned(files: &[Written<'_>], reason: &'static str) -> Allowed {
    let stale = Allowed { reason, ..entry(kept(format!("{PATH} beside")), "") };
    Allowed { hash: kept(hashed(files, &stale)), ..stale }
}

#[test]
fn a_function_that_a_reason_names_in_backticks_is_part_of_what_the_entry_rests_on() {
    let code = "fn beside() {}\nimpl Pool {\n    fn take_all(&self) { self.one(); }\n}\n";
    let changed = code.replace("self.one();", "self.two();");
    let listed = reasoned(&[written(PATH, code)], "leans on `Pool::take_all` alone");
    assert_eq!(lapsed(&[written(PATH, code)], &[listed]), Vec::<String>::new());
    let elsewhere = code.replace("width: u8", "width: u16");
    assert_eq!(lapsed(&[written(PATH, &elsewhere)], &[listed]), Vec::<String>::new());
    let now = hashed(&[written(PATH, &changed)], &listed);
    let renewed = said(&listed, &format!("{LAPSED} {now}"));
    assert_eq!(lapsed(&[written(PATH, &changed)], &[listed]), [renewed]);
}

#[test]
fn words_in_backticks_that_are_no_single_name_bring_no_function_into_the_hash() {
    let code = "fn beside() {}\nimpl dyn Kept {\n    fn keep(&self) { self.one(); }\n}\n";
    let changed = code.replace("self.one();", "self.two();");
    let listed = reasoned(&[written(PATH, code)], "leans on `dyn Kept::keep` alone");
    assert_eq!(lapsed(&[written(PATH, &changed)], &[listed]), Vec::<String>::new());
}

#[test]
fn a_constant_of_a_reason_brings_the_functions_of_its_own_crate_that_use_it() {
    let code = "const MOST: usize = 4;\nfn beside() {}\nfn cut(rows: &mut Vec<u8>) { rows.truncate(MOST); }\n";
    let far = "fn other(rows: &mut Vec<u8>) { rows.truncate(MOST); }\n";
    let changed = code.replace("rows.truncate(MOST);", "rows.push(MOST);");
    let other = "crates/two/src/a.rs";
    let listed = reasoned(&[written(PATH, code), written(other, far)], "cut at MOST");
    assert_eq!(lapsed(&[written(PATH, code), written(other, far)], &[listed]), Vec::<String>::new());
    let now = hashed(&[written(PATH, &changed), written(other, far)], &listed);
    let renewed = said(&listed, &format!("{LAPSED} {now}"));
    assert_eq!(lapsed(&[written(PATH, &changed), written(other, far)], &[listed]), [renewed]);
}

#[test]
fn an_entry_on_a_field_rests_on_the_code_that_touches_that_field_and_no_other() {
    let code = "struct Shard { order: Vec<u8> }\nstruct Other { width: u8 }\n\nfn sound(shard: &Shard) -> bool {\n    shard.order.len() < 9\n}\n";
    let changed = code.replace("< 9", "< 99");
    let stale = Allowed { kind: "order", ..entry(kept(format!("{PATH} Shard")), "") };
    let listed = Allowed { hash: kept(hashed(&[written(PATH, code)], &stale)), ..stale };
    assert_eq!(lapsed(&[written(PATH, code)], &[listed]), Vec::<String>::new());
    let elsewhere = code.replace("width: u8", "width: u16");
    assert_eq!(lapsed(&[written(PATH, &elsewhere)], &[listed]), Vec::<String>::new());
    let now = hashed(&[written(PATH, &changed)], &listed);
    let renewed = said(&listed, &format!("{LAPSED} {now}"));
    assert_eq!(lapsed(&[written(PATH, &changed)], &[listed]), [renewed]);
}
