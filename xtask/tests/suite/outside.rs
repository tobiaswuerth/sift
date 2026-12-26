use xtask::allowed::Allowed;
use xtask::bounds::{self, UNBOUNDED_CHANNEL};
use xtask::hazards::{self, OR_LISTED, SWALLOWED, UNBOUND_WAIT};
use xtask::outside::{OUTSIDE, faults};

use crate::{parsed_faults, source};

const PATH: &str = "crates/one/src/a.rs";

fn named(text: &str) -> Vec<String> {
    parsed_faults(&[source(PATH, text)], faults)
}

#[test]
fn logic_outside_a_function_is_named_wherever_it_stands() {
    let text = "const TAKE: fn(u8) -> u8 = |one| if one > 1 { 1 } else { 2 };
static HELD: Lazy<u8> = Lazy::new(|| {
    let kept = open();
    kept
});
const CHOSEN: u8 = if WIDE { 1 } else { 2 };
const MATCHED: u8 = match WIDE { true => 1, false => 2 };
const COUNTED: u8 = { let mut count = 0; count += 1; count };
const ENDLESS: u8 = loop { break 1 };
const RAW: u8 = unsafe { read() };
const INNER: u8 = const { 1 + 1 };
impl Held {
    const ROOM: fn(u8) -> bool = |one| one > 1;
}
trait Kept {
    const ROOM: fn(u8) -> bool = |one| !one;
}
mod inner {
    const ROOM: [u8; if WIDE { 1 } else { 2 }] = ROOMS;
}
const PAIR: [fn(u8) -> u8; 2] = [half, |whole| match whole { _ => 1 }];
const SET: fn(&mut Held) = |held| held.kept = 1;
const WAITING: fn() = || while open() {};
const EACH: fn() = || for _one in open() {};
const LAID: fn(u8) -> Inner = |one| Inner { kept: one + 1 };
";
    let wanted = [1, 2, 6, 7, 8, 9, 10, 11, 13, 16, 19, 21, 22, 23, 24, 25];
    assert_eq!(named(text), wanted.map(|at| format!("{PATH}:{at}: {OUTSIDE}")));
}

#[test]
fn a_value_a_choice_by_platform_and_a_closure_that_hands_on_are_no_logic_and_a_function_is_judged_elsewhere() {
    let text = "const MOST: usize = 4 * wide(ROOM) - 1;
const LIST_MARK: &str = if cfg!(windows) { \";\" } else { \":\" };
static NAMES: &[Name] = &[Name { text: \"|a| { b + c }\", take: |held| Some(half(&mut held.kept[0])) }];
const MIXED: Pair = Pair { take: |held| *held.kept, most: 2 + 3 };
struct Held<const N: usize> { rows: [u8; { N }], kept: Sorted<{ N }> }
fn half(whole: u8) -> u8 {
    const EACH: fn(u8) -> u8 = |one| one + 1;
    if whole > 1 { EACH(whole) } else { whole }
}
impl Held<4> {
    fn all(&self) -> usize { self.rows.iter().map(|row| usize::from(*row) + 1).sum() }
}
trait Kept {
    fn keep(&self) { loop {} }
}
";
    assert_eq!(named(text), Vec::<String>::new());
}

const LOOSE: &str = "const TAKE: fn(&Receiver<u8>) -> Option<u8> = |from| from.recv().ok();
impl Held {
    const PAIR: fn() -> Pair = || Pair::of(std::sync::mpsc::channel());
}
trait Kept {
    const KEPT: fn(Read) -> u8 = |read| read.unwrap_or_else(|_| 0);
    const BARE: u8;
}
static HELD: Lazy<Got> = Lazy::new(|| open().ok());
fn within() {
    static INNER: fn(&Receiver<u8>) -> Got = |from| from.recv();
}
";

#[test]
fn a_wait_and_a_swallowed_error_outside_a_function_are_named_under_their_constant_unless_listed() {
    let sources =
        [source(PATH, LOOSE), source("crates/one/tests/suite/main.rs", LOOSE), source("xtask/src/b.rs", LOOSE)];
    let trees = xtask::syntax::parse(&sources);
    let said =
        |line: usize, name: &str, kind: &str, why: &str| format!("{PATH}:{line}: {name}: {kind}: {why}, {OR_LISTED}");
    let mut all = vec![
        said(11, "within", "recv", UNBOUND_WAIT),
        said(1, "TAKE", "ok", SWALLOWED),
        said(1, "TAKE", "recv", UNBOUND_WAIT),
        said(6, "KEPT", "unwrap_or_else", SWALLOWED),
        said(9, "HELD", "ok", SWALLOWED),
    ];
    assert_eq!(hazards::faults(&trees.parsed, &[]), all);
    let listed = [Allowed { place: "crates/one/src/a.rs TAKE", kind: "ok", hash: "", reason: "a fictional reason" }];
    all.remove(1);
    assert_eq!(hazards::faults(&trees.parsed, &listed), all);
}

#[test]
fn a_channel_without_a_capacity_outside_a_function_is_named_unless_listed() {
    let trees = [source(PATH, LOOSE)];
    let trees = xtask::syntax::parse(&trees);
    assert_eq!(bounds::faults(&trees.parsed, &[]), [format!("{PATH}:3: PAIR: channel: {UNBOUNDED_CHANNEL}")]);
    let listed =
        [Allowed { place: "crates/one/src/a.rs PAIR", kind: "channel", hash: "", reason: "a fictional reason" }];
    assert_eq!(bounds::faults(&trees.parsed, &listed), Vec::<String>::new());
}

#[test]
fn logic_inside_a_macro_outside_a_function_is_named_too() {
    let text = "static NAMES: LazyLock<Vec<u8>> = LazyLock::new(|| vec![if wide() { 1 } else { 2 }]);
const READY: bool = matches!(KIND, Kind::One | Kind::Two);
const PLAIN: &[u8] = &[1, 2];
static SAID: LazyLock<String> = LazyLock::new(|| format!(\"{}\", 1));
const LISTED: &[u8] = &[
    1,
    2,
];";
    assert_eq!(named(text), [1, 2].map(|line| format!("{PATH}:{line}: {OUTSIDE}")));
}
