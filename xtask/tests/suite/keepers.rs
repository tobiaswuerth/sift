use xtask::allowed::Allowed;
use xtask::lapses::UNHELD;

use crate::lapses::{BEFORE, PATH, entry, hash, hashed, kept, lapsed, said, written};

const BESIDE: &str = "crates/one/src/b.rs";

#[test]
fn an_entry_on_a_type_lapses_with_the_head_the_condition_and_the_constants_of_its_impls_wherever_they_lie() {
    let text =
        "struct Pool {\n    waiting: Vec<u8>,\n}\n\n#[cfg(windows)]\nimpl Pool {\n    const ROOM: usize = 4;\n}\n";
    let apart = "impl Room for Pool {\n    fn room(&self) -> usize { 4 }\n}\n\nimpl Room for Other {\n    fn room(&self) -> usize { 6 }\n}\n";
    let entry = Allowed { place: "crates/one/src/a.rs Pool", kind: "waiting", hash: "", reason: "fictional" };
    let of = |own: &str, other: &str| hashed(&[written(PATH, own), written(BESIDE, other)], &entry);
    let before = of(text, apart);
    assert_eq!(before.len(), 32);
    for changed in [
        text.replace("= 4", "= 5"),
        text.replace("cfg(windows)", "cfg(unix)"),
        text.replace("impl Pool", "impl Bounded for Pool"),
    ] {
        assert_ne!(of(&changed, apart), before);
    }
    assert_ne!(of(text, &apart.replace("{ 4 }", "{ 5 }")), before);
    assert_eq!(of(text, &apart.replace("{ 6 }", "{ 7 }")), before);
    let away = |other: &str| hashed(&[written(PATH, text), written("crates/two/src/c.rs", other)], &entry);
    assert_eq!(away(apart), away(&apart.replace("{ 4 }", "{ 5 }")));
}

const SHARD: &str = "struct Shard {
    order: Vec<u8>,
    room: usize,
}

struct Other {
    order: Vec<u8>,
}

fn evict(held: &mut Shard) {
    while held.order.len() > held.room { held.order.pop(); }
}

fn made() -> Shard {
    Shard { order: Vec::new(), room: 4 }
}

fn poured(shard: Shard) -> usize {
    let Shard { order: full, .. } = shard;
    full.len()
}

fn told(shard: &Shard) -> bool {
    matches!(shard.order.first(), Some(7))
}

fn sorted(rows: &mut Rows) {
    rows.order(8);
}

fn counted(order: usize) -> usize {
    (0..order).sum::<usize>() + 9
}

fn emptied() -> Other {
    Other { order: Vec::with_capacity(10) }
}
";
const EVICTED: &str = "while held.order.len() > held.room { held.order.pop(); }";

const fn bound(place: &'static str, kind: &'static str, reason: &'static str) -> Allowed {
    Allowed { place, kind, hash: "", reason }
}

#[test]
fn an_entry_on_a_field_lapses_when_any_function_that_touches_the_field_changes() {
    let entry = bound("crates/one/src/a.rs Shard", "order", "evicted while it holds more than its room");
    let of = |text: &str| hashed(&[written(PATH, text)], &entry);
    let before = of(SHARD);
    assert_eq!(before.len(), 32);
    let changes = [
        [EVICTED, "held.order.push(1);"],
        ["order: Vec::new(), room", "order: Vec::with_capacity(4), room"],
        ["full.len()", "full.capacity()"],
        ["Some(7)", "Some(6)"],
    ];
    for [from, to] in changes {
        assert_ne!(of(&SHARD.replace(from, to)), before, "{from}");
    }
    for [from, to] in [["order(8)", "order(7)"], ["+ 9", "+ 8"], ["with_capacity(10)", "with_capacity(9)"]] {
        assert_eq!(of(&SHARD.replace(from, to)), before, "{from}");
    }
    let grown = format!("{SHARD}\nfn grow(held: &mut Shard) {{\n    held.order.push(1);\n}}\n");
    assert_ne!(of(&grown), before);
}

#[test]
fn a_numbered_field_is_touched_by_its_number() {
    let text = "struct Stages(Vec<u8>);\n\nfn fill(stages: &mut Stages) {\n    stages.0.push(1);\n}\n\nfn tell(stages: &Stages) {\n    assert!(stages.0.1 == 2);\n}\n\nfn other(pair: &Pair) -> u8 {\n    pair.1 + 3\n}\n";
    let entry = bound("crates/one/src/a.rs Stages", "0", "fixed when it is made");
    let of = |changed: &str| hashed(&[written(PATH, changed)], &entry);
    assert_ne!(of(&text.replace("push(1)", "push(4)")), of(text));
    assert_ne!(of(&text.replace("== 2", "== 4")), of(text));
    assert_eq!(of(&text.replace("+ 3", "+ 4")), of(text));
}

#[test]
fn a_field_is_followed_as_far_as_it_can_be_seen() {
    let touching = |said: &str| format!("fn fill(held: &mut {said}) {{\n    held.rows.push(1);\n}}\n");
    let grown = |said: &str| format!("fn fill(held: &mut {said}) {{\n    held.rows.push(2);\n}}\n");
    let reach = |visible: &str, path: &str, said: &str| {
        let text = format!("pub struct Table {{\n    {visible}rows: Vec<u8>,\n}}\n");
        let entry = bound("crates/one/src/a.rs Table", "rows", "fictional");
        let of = |other: &str| hashed(&[written(PATH, &text), written(path, other)], &entry);
        of(&touching(said)) != of(&grown(said))
    };
    let below = "crates/one/src/a/deep.rs";
    let away = "crates/two/src/c.rs";
    assert_eq!([reach("", below, "Table"), reach("", BESIDE, "Table"), reach("", away, "Table")], [true, false, false]);
    let within = "pub(crate) ";
    assert_eq!([reach(within, BESIDE, "Other"), reach(within, away, "Table")], [true, false]);
    assert_eq!([reach("pub ", BESIDE, "Other"), reach("pub ", away, "Table")], [true, true]);
    assert_eq!([reach("pub ", away, "Other"), reach("pub ", "crates/one/tests/suite/main.rs", "Table")], [false; 2]);
    assert_eq!(
        [reach("pub ", "crates/testkit/src/c.rs", "Table"), reach("pub ", "xtask/src/c.rs", "Table")],
        [false; 2]
    );
    let root = |path: &'static str| {
        let entry = bound(path, "rows", "fictional");
        let file = path.split(' ').next().unwrap_or_default();
        let text = "struct Table {\n    rows: Vec<u8>,\n}\n";
        let of = |other: &str| hashed(&[written(file, text), written(BESIDE, other)], &entry);
        of(&touching("Table")) != of(&grown("Table"))
    };
    assert_eq!([root("crates/one/src/lib.rs Table"), root("crates/one/src/main.rs Table")], [true; 2]);
}

const LEDGER: &str = "const MOST_ROWS: usize = MOST_PAGES * 2;
const MOST_PAGES: usize = 8;
const MOST_NAMES: usize = 5;
const UNUSED: usize = 6;

struct Rows {
    kept: Vec<u8>,
}

fn fill(rows: &mut Rows) {
    trim(&mut rows.kept);
    rows.kept.truncate(MOST_ROWS);
}

fn trim(kept: &mut Vec<u8>) {
    kept.truncate(7);
}
";

#[test]
fn an_entry_lapses_with_the_constants_its_keepers_use_and_with_what_its_reason_names() {
    let of = |text: &str, reason: &'static str| {
        hashed(&[written(PATH, text)], &bound("crates/one/src/a.rs Rows", "kept", reason))
    };
    let bare = of(LEDGER, "a fictional reason");
    let rows = LEDGER.replace("MOST_PAGES * 2", "MOST_PAGES * 3");
    let pages = LEDGER.replace("= 8", "= 9");
    let names = LEDGER.replace("= 5", "= 50");
    let trim = LEDGER.replace("truncate(7)", "truncate(70)");
    let unused = LEDGER.replace("= 6", "= 60");
    let lapse = |reason: &'static str| {
        let before = of(LEDGER, reason);
        [&rows, &pages, &names, &trim, &unused].map(|text| of(text, reason) != before)
    };
    assert_eq!(bare.len(), 32);
    assert_eq!(lapse("a fictional reason"), [true, true, false, false, false]);
    assert_eq!(lapse("held to MOST_NAMES by trim() in this module, UTF-8 or not"), [true, true, true, true, false]);
}

#[test]
fn what_a_reason_names_is_sought_in_the_entrys_own_crate_first_and_then_in_the_others() {
    let place = "crates/one/src/a.rs Held::close";
    let entry = bound(place, "ok", "Room::sweep() keeps what is left to MOST_LEFT");
    let own = "const MOST_LEFT: usize = 1;\n\nimpl Room {\n    fn sweep(&self) {}\n}\n";
    let other = "const MOST_LEFT: usize = 2;\n\nimpl Room {\n    fn sweep(&self) { self.go(); }\n}\n";
    let away = "crates/two/src/c.rs";
    let alone = |text: &str| hashed(&[written(PATH, BEFORE), written(away, text)], &entry);
    let both = |text: &str| hashed(&[written(PATH, BEFORE), written(BESIDE, own), written(away, text)], &entry);
    assert_ne!(alone(own), alone(other));
    assert_eq!(both(own), both(other));
    assert_eq!(both(own), alone(own));
    let test = [written(PATH, BEFORE), written("crates/one/tests/suite/main.rs", own), written("xtask/src/c.rs", own)];
    let unheld = said(&entry, &format!("{UNHELD} MOST_LEFT, Room::sweep()"));
    assert_eq!(lapsed(&test, &[entry]), [unheld]);
}

#[test]
fn a_reason_may_name_a_constant_of_a_type_and_a_static_and_a_number_is_no_name() {
    let text = "impl Room {\n    const MOST_SEATS: usize = 4;\n}\n\nstatic SHARED_ROOM: Room = Room::new(5);\n\nfn close() {}\n";
    let entry = bound("crates/one/src/a.rs close", "ok", "seats Room::MOST_SEATS of the 20_000 in SHARED_ROOM");
    let before = hashed(&[written(PATH, text)], &entry);
    assert_eq!(before.len(), 32);
    for changed in [text.replace("= 4", "= 6"), text.replace("new(5)", "new(6)")] {
        assert_ne!(hashed(&[written(PATH, &changed)], &entry), before);
    }
}

#[test]
fn a_reason_that_names_what_no_crate_holds_is_a_fault_also_where_the_hash_is_right() {
    let sound = Allowed { reason: "a plain reason", ..entry("crates/one/src/a.rs Held", kept(hash(BEFORE, "Held"))) };
    assert_eq!(lapsed(&[written(PATH, BEFORE)], &[sound]), Vec::<String>::new());
    let named = Allowed { reason: "held to MOST_GONE by HTTP and by gone(), see close()", ..sound };
    assert_eq!(lapsed(&[written(PATH, BEFORE)], &[named]), [said(&named, &format!("{UNHELD} MOST_GONE, gone()"))]);
}
