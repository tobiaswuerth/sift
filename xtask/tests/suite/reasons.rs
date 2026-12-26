use xtask::allowed::Allowed;

use crate::lapses::{PATH, hashed, written};

const BESIDE: &str = "crates/one/src/b.rs";
const ROWS: &str = "struct Message {
    rows: Vec<u8>,
}

const MOST_ROWS: usize = 4;

fn rows(count: usize) -> bool {
    count > MOST_ROWS
}

fn beside(count: usize) -> bool {
    count > 9
}
";
const FAR: &str =
    "fn far(count: usize) -> bool {\n    count > MOST_ROWS\n}\n\nfn other(count: usize) -> bool {\n    count > 7\n}\n";

const fn bound(reason: &'static str) -> Allowed {
    Allowed { place: "crates/one/src/a.rs Message", kind: "rows", hash: "", reason }
}

#[test]
fn an_entry_follows_every_function_that_uses_a_constant_its_reason_names() {
    let entry = bound("a reader refuses more than MOST_ROWS rows");
    let of = |own: &str, other: &str| hashed(&[written(PATH, own), written(BESIDE, other)], &entry);
    let before = of(ROWS, FAR);
    assert_eq!(before.len(), 32);
    let changed = [
        of(&ROWS.replace("count > MOST_ROWS", "count > MOST_ROWS + 1"), FAR),
        of(&ROWS.replace("= 4", "= 5"), FAR),
        of(ROWS, &FAR.replace("count > MOST_ROWS", "count >= MOST_ROWS")),
    ];
    assert_eq!(changed.each_ref().map(|hash| *hash == before), [false; 3]);
    let beside = [of(&ROWS.replace("count > 9", "count > 8"), FAR), of(ROWS, &FAR.replace("count > 7", "count > 6"))];
    assert_eq!(beside, [before.clone(), before]);
    let unnamed = bound("its reader refuses more");
    let plain = |own: &str| hashed(&[written(PATH, own), written(BESIDE, FAR)], &unnamed);
    assert_eq!(plain(&ROWS.replace("count > MOST_ROWS", "count > MOST_ROWS + 1")), plain(ROWS));
}

#[test]
fn an_entry_follows_a_function_that_its_reason_names_with_its_type_and_no_plain_word() {
    let text = "struct Rooms {\n    rows: Vec<u8>,\n}\n\nimpl Rooms {\n    fn sweep(count: usize) -> bool {\n        count > 3\n    \
                }\n}\n\nfn asked() -> u8 {\n    1\n}\n";
    let ticked = Allowed { place: "crates/one/src/a.rs Rooms", ..bound("emptied by `Rooms::sweep` while asked holds") };
    let of = |own: &str| hashed(&[written(PATH, own)], &ticked);
    assert_ne!(of(&text.replace("count > 3", "count > 2")), of(text));
    assert_eq!(of(&text.replace("    1\n", "    2\n")), of(text));
}

#[test]
fn a_capital_word_of_a_reason_that_is_no_constant_ties_an_entry_to_no_function() {
    let entry = bound("an HTTP caller refuses more than MOST_ROWS rows");
    let far = "fn told() -> &'static str {\n    \"HTTP 404\"\n}\n";
    let of = |other: &str| hashed(&[written(PATH, ROWS), written(BESIDE, other)], &entry);
    assert_eq!(of(&far.replace("404", "500")), of(far));
    let own = "fn far(count: usize) -> bool {\n    count > MOST_ROWS\n}\n";
    assert_ne!(of(&own.replace("count >", "count >=")), of(own));
}
