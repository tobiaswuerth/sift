use sift_core::filter::{Filter, filter, passes};
use sift_core::front_matter;
use sift_core::markup::{markdown, plain, titled};
use sift_core::passages::{Policy, cut};
use sift_core::query::{MOST_TERMS, parsed};
use sift_core::rows::RowSet;
use sift_core::text::Converted;
use sift_core::wire::{Reader, Writer};
use sift_testkit::seeded::{Seeded, VOCABULARY};

const ROUNDS: u64 = 600;
const DOCUMENT_ROUNDS: u64 = 32;
const MOST_PASSAGE_BYTES: usize = 4 << 10;

fn pick<'a>(random: &mut Seeded, parts: &[&'a str]) -> &'a str {
    parts
        .get(usize::try_from(random.below(u64::try_from(parts.len()).unwrap_or(1))).unwrap_or(0))
        .copied()
        .unwrap_or("")
}

fn hostile(random: &mut Seeded, parts: &[&str], most: u64) -> String {
    let count = random.below(most);
    let shape = random.below(8);
    let mut text = String::new();
    for _ in 0..count {
        text.push_str(pick(random, parts));
        if shape == 0 {
            text.push_str(random.word());
        }
    }
    if shape == 1 {
        text = text.repeat(usize::try_from(random.below(40)).unwrap_or(1));
    }
    if shape == 2 {
        text.push_str(&"(".repeat(usize::try_from(random.below(6000)).unwrap_or(0)));
    }
    if shape == 3 {
        text.push_str(&"x ".repeat(usize::try_from(random.below(3000)).unwrap_or(0)));
    }
    text
}

const QUERY_PARTS: &[&str] = &[
    "\"",
    "\"",
    " ",
    " ",
    "-",
    "NOT ",
    "OR ",
    "AND ",
    "*",
    "a*",
    "-a*",
    "-\"",
    "NOT NOT ",
    "\t",
    "\u{0}",
    "\u{202e}",
    "ß",
    "ǅ",
    "\u{301}",
    "\r\n",
    "\u{feff}",
    "-",
    "word ",
    "CamelCase",
    "x1y2",
    "\u{1f600}",
    "\u{200b}",
    "\"\"",
    "'",
    "( ",
];

#[test]
fn hostile_queries_are_parsed_or_refused() {
    let mut random = Seeded::new(0x51f7_0001);
    let mut violations = Vec::new();
    for _ in 0..ROUNDS {
        let mut parts = QUERY_PARTS.to_vec();
        parts.extend(VOCABULARY.iter().copied().take(6));
        let text = hostile(&mut random, &parts, 120);
        let sound = match parsed(&text) {
            Ok(query) => {
                let counted = query.wanted.len() + query.prefixes.len();
                counted.max(query.required().iter().copied().flatten().map(Vec::len).sum()) <= MOST_TERMS
                    && !(query.wanted.is_empty() && query.prefixes.is_empty())
            }
            Err(refusal) => !refusal.to_string().is_empty(),
        };
        if !sound {
            violations.push(text);
        }
    }
    assert_eq!(violations, Vec::<String>::new());
}

const FILTER_PARTS: &[&str] = &[
    "(",
    ")",
    "not ",
    "and ",
    "or ",
    "AND ",
    "Or ",
    "=",
    "!=",
    "!",
    "<",
    "<=",
    ">",
    ">=",
    " ",
    "'",
    "\"",
    "year",
    "type",
    "2024",
    "2024-0",
    "*",
    "a*b",
    "\u{0}",
    "ß",
    "\u{202e}",
    "NaN",
    "inf",
    "-0",
    "1e999",
    "-1e999",
    "18446744073709551615",
    "99999999999999999999999999",
    "\t",
    "\r\n",
    "\u{1f600}",
    "not not ",
    "()",
    "\"\"",
    "marked",
    "not marked ",
];

fn leaves(filter: &Filter, held: &str) -> usize {
    match filter {
        Filter::Has(_) | Filter::Marked => 1,
        Filter::Test { op, value, .. } => usize::from(passes(*op, held, value) || !passes(*op, held, value)),
        Filter::All(parts) | Filter::Any(parts) => parts.iter().map(|part| leaves(part, held)).sum(),
        Filter::Not(inner) => leaves(inner, held),
    }
}

#[test]
fn hostile_filters_are_parsed_or_refused() {
    let mut random = Seeded::new(0x51f7_0002);
    let mut violations = Vec::new();
    for _ in 0..ROUNDS {
        let text = hostile(&mut random, FILTER_PARTS, 90);
        let held = hostile(&mut random, FILTER_PARTS, 6);
        let sound = match filter(&text) {
            Ok(read) => leaves(&read, &held) <= 32,
            Err(refusal) => !refusal.0.is_empty(),
        };
        if !sound {
            violations.push(text);
        }
    }
    assert_eq!(violations, Vec::<String>::new());
}

const DOCUMENT_PARTS: &[&str] = &[
    "#",
    "# ",
    "###### ",
    "####### ",
    "\n",
    "\n\n",
    "\r\n",
    "\r",
    "---\n",
    "---",
    "```",
    "```\n",
    "~~~",
    "|",
    "| a | b |\n",
    "|---|---|\n",
    "- ",
    "* ",
    "1. ",
    "   ",
    "\t",
    "> ",
    ":",
    "key: value\n",
    "title: x\n",
    "a: &x [a, a]\n",
    "b: *x\n",
    "{",
    "}",
    ",",
    "&x ",
    "*x",
    "\u{feff}",
    "\u{0}",
    "\u{1}",
    "\u{85}",
    "\u{2028}",
    "ß",
    "\u{1f600}",
    "\u{301}",
    "[",
    "](",
    ")",
    "<",
    ">",
    "**",
    "`",
    "Sentence one. ",
    "Two? ",
    "Three! ",
    "e.g. ",
    "word ",
];

fn cut_is_whole(converted: &Converted, policy: Policy) -> bool {
    let text = converted.text();
    let mut next = 0;
    cut(converted, policy).iter().all(|passage| {
        let (start, end) = (sift_core::num::at(passage.start), sift_core::num::at(passage.end));
        let fits = start == next
            && end > start
            && end.saturating_sub(start) <= MOST_PASSAGE_BYTES
            && text.get(start..end).is_some();
        next = end;
        fits
    }) && (text.is_empty() || next == text.len())
}

#[test]
fn hostile_documents_are_cut_into_passages() {
    let mut random = Seeded::new(0x51f7_0003);
    let mut violations = Vec::new();
    let tight = Policy::new(1, 1);
    let loose = Policy::new(5, 9);
    for _ in 0..DOCUMENT_ROUNDS {
        let mut parts = DOCUMENT_PARTS.to_vec();
        parts.extend(VOCABULARY.iter().copied().take(8));
        let text = hostile(&mut random, &parts, 160);
        let big = format!("{text}{}", "word ".repeat(usize::try_from(random.below(1500)).unwrap_or(0)));
        let converted = [markdown(&text), plain(&text), titled(&text, &big), markdown(&big)];
        let policies = [tight, loose, Some(Policy::STANDARD)];
        let sound = converted.iter().all(|one| policies.iter().flatten().all(|policy| cut_is_whole(one, *policy)));
        let fields = front_matter::read(&text);
        let bounded = fields
            .as_ref()
            .map_or_else(|unreadable| !unreadable.to_string().is_empty(), |found| found.fields.values().len() <= 64);
        if !sound || !bounded {
            violations.push(text);
        }
    }
    assert_eq!(violations, Vec::<String>::new());
}

fn sound_bytes(random: &mut Seeded, bytes: &[u8]) -> bool {
    let mut reader = Reader::new(bytes);
    for _ in 0..12 {
        let sound = match random.below(6) {
            0 => reader.byte().is_ok() || bytes.is_empty() || reader.is_empty(),
            1 => {
                let mut twin = reader;
                let wide = twin.number().ok().and_then(|number| u32::try_from(number).ok());
                reader.small().ok() == wide
            }
            2 => {
                let wanted = usize::try_from(random.below(40)).unwrap_or(0);
                reader.raw(wanted).map_or(true, |taken| taken.len() == wanted)
            }
            3 => reader.long().is_ok() || reader.is_empty() || bytes.len() < 8 || reader.byte().is_ok(),
            4 => reader.bytes().map_or(true, |read| read.len() <= bytes.len()),
            _ => reader.text().map_or(true, |read| read.len() <= bytes.len()),
        };
        if !sound {
            return false;
        }
    }
    RowSet::decode(bytes).map_or(true, |set| RowSet::decode(&set.encode()).is_ok_and(|again| again == set))
}

#[test]
fn hostile_wire_bytes_are_read_or_refused() {
    let mut random = Seeded::new(0x51f7_0004);
    let mut violations = Vec::new();
    for _ in 0..ROUNDS * 4 {
        let length = usize::try_from(random.below(48)).unwrap_or(0);
        let mut bytes = random.bytes(length);
        match random.below(5) {
            0 => bytes.splice(0..0, [0xff; 10]).for_each(drop),
            1 => bytes.splice(0..0, [0x80; 11]).for_each(drop),
            2 => bytes.splice(0..0, [0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x7f]).for_each(drop),
            3 => bytes.splice(0..0, [0xc3, 0x28]).for_each(drop),
            _ => {}
        }
        if !sound_bytes(&mut random, &bytes) {
            violations.push(bytes);
        }
    }
    assert_eq!(violations, Vec::<Vec<u8>>::new());
}

#[test]
fn every_truncation_of_a_row_set_frame_and_every_limit_number_is_read_or_refused() {
    let mut set = RowSet::empty(300);
    (0..300).step_by(7).for_each(|row| set.insert(row));
    let frame = set.encode();
    let readable: Vec<usize> =
        (0..frame.len()).filter(|end| frame.get(..*end).is_some_and(|cut| RowSet::decode(cut).is_ok())).collect();
    assert_eq!(readable, Vec::<usize>::new());
    let limits = [0, 1, 0x7f, 0x80, u64::from(u32::MAX), u64::from(u32::MAX) + 1, u64::MAX - 1, u64::MAX];
    let mut writer = Writer::default();
    for number in limits {
        writer.number(number);
    }
    let bytes = writer.finish();
    let mut reader = Reader::new(&bytes);
    let read: Vec<Option<u64>> = limits.iter().map(|_| reader.number().ok()).collect();
    assert_eq!(read, limits.iter().map(|number| Some(*number)).collect::<Vec<_>>());
}
