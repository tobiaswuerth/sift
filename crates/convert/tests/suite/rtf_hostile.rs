use sift_proto::block::fits;
use sift_testkit::seeded::Seeded;

use crate::html_text::prose;
use crate::office::{Tested, convert};

const ROUNDS: usize = 1500;
const MOST_PARTS: usize = 200;
const BROKE: &str = "the reader broke on this file";
const PARTS: &[&str] = &[
    "{",
    "}",
    "\\",
    "\\*",
    "\\'",
    "\\'e9",
    "\\'82",
    "\\par ",
    "\\pard ",
    "\\intbl ",
    "\\cell ",
    "\\row ",
    "\\u-1 ",
    "\\u55357?",
    "\\u99999999999 ",
    "\\uc9999 ",
    "\\uc-1 ",
    "\\bin99999 ",
    "\\bin-2147483647 ",
    "\\fonttbl ",
    "\\stylesheet ",
    "\\footnote ",
    "\\htmltag ",
    "\\htmlrtf ",
    "\\fromhtml1 ",
    "\\f1 ",
    "\\deff1 ",
    "\\fcharset128 ",
    "\\cpg1200 ",
    "\\ansicpg65001 ",
    "\\s1 ",
    "\\ls1 ",
    "\\outlinelevel2147483647 ",
    "\\v ",
    "\\plain ",
    "heading 1;",
    "<p>",
    "<table><td colspan=0>",
    "word ",
    "\r\n",
    "\0",
    "\u{fc}",
];
const SOUND: &str = concat!(
    r"{\rtf1\ansi\deff0{\fonttbl{\f0\fcharset0 Plain;}{\f1\fcharset204 Cyr;}}{\stylesheet{\s1 heading 1;}}",
    r"\pard\s1 Harbour\par\pard Caf\'e9 \u8212?{\footnote A note.}\par\f1\'c0\par",
    r"\trowd\intbl A\cell B\cell\row\pard{\pict\bin4 }}{{}\ls1 Item\par}",
);

fn below(random: &mut Seeded, bound: usize) -> usize {
    usize::try_from(random.below(u64::try_from(bound).unwrap_or(1))).unwrap_or(0)
}

fn assembled(random: &mut Seeded) -> Vec<u8> {
    let count = below(random, MOST_PARTS);
    let parts: String = (0..count).map(|_| PARTS.get(below(random, PARTS.len())).copied().unwrap_or("{")).collect();
    format!("{{\\rtf1 {parts}").into_bytes()
}

fn mutated(random: &mut Seeded, base: &[u8]) -> Vec<u8> {
    let mut bytes = base.to_vec();
    let position = below(random, bytes.len());
    let change = u8::try_from(random.below(255)).unwrap_or(0).saturating_add(1);
    if let Some(byte) = bytes.get_mut(position) {
        *byte ^= change;
    }
    bytes
}

fn drawn(random: &mut Seeded, round: usize) -> Vec<u8> {
    let base = SOUND.as_bytes();
    match round.checked_rem(5) {
        Some(0) => mutated(random, base),
        Some(1) => base.get(..below(random, base.len())).unwrap_or_default().to_vec(),
        Some(2) => {
            let count = below(random, 256);
            [br"{\rtf1".to_vec(), random.bytes(count)].concat()
        }
        Some(3) => {
            let count = below(random, 256);
            random.bytes(count)
        }
        _ => assembled(random),
    }
}

fn sound(bytes: Vec<u8>) -> bool {
    match convert("mutant.rtf", bytes) {
        Ok(pieces) => fits(&pieces),
        Err(reason) => {
            let said = reason.to_string();
            !said.is_empty() && !said.starts_with(BROKE)
        }
    }
}

#[test]
fn hostile_rich_text_is_read_or_refused() {
    let mut random = Seeded::new(0x7274_6601);
    let violations: Vec<usize> = (0..ROUNDS).filter(|round| !sound(drawn(&mut random, *round))).collect();
    assert_eq!(violations, Vec::<usize>::new());
}

#[test]
fn a_damaged_escape_and_an_unfinished_one_are_read_without_failing() -> Tested<()> {
    assert_eq!(convert("note.rtf", br"{\rtf1 a\'zz}".to_vec())?, vec![prose("azz")]);
    assert_eq!(convert("note.rtf", br"{\rtf1 a\'4".to_vec())?, vec![prose("a4")]);
    assert_eq!(convert("note.rtf", br"{\rtf1 a\".to_vec())?, vec![prose("a")]);
    assert_eq!(convert("note.rtf", br"{\rtf1 a}}}b".to_vec())?, vec![prose("ab")]);
    Ok(())
}
