use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use sift_core::num::{far, wide};
use sift_store::catalog::Stamp;
use sift_store::failure::Failure;
use sift_sync::records::record;
use sift_sync::source::{Extract, Listed, Listing, Source};
use sift_sync::sync;
use sift_testkit::kit::Kit;
use sift_testkit::seeded::Seeded;

use crate::support::plan;

const ROUNDS: u64 = 40;
const MOST_LINES: u64 = 30;
const MOST_NAMES: u64 = 4;
const RECORDS: &str = "hostile.jsonl";

const NAME_PARTS: &[&str] = &[
    "con",
    "nul",
    "aux",
    "com1",
    "lpt9",
    "\u{1}",
    "\u{7f}",
    "\n",
    "\t",
    " ",
    ".",
    "..",
    "a b",
    "\u{e4}",
    "\u{202e}",
    "\u{feff}",
    "\u{1f600}",
    "-",
    "~",
    "x",
];

struct Bytes {
    files: BTreeMap<String, Vec<u8>>,
}

impl Source for Bytes {
    fn list(&self, folder: &str) -> Result<Listing, Failure> {
        let listed =
            |(name, bytes): (&String, &Vec<u8>)| Listed { name: name.clone(), size: wide(bytes.len()), changed: 1 };
        let files = if folder.is_empty() { self.files.iter().map(listed).collect() } else { Vec::new() };
        Ok(Listing { files, ..Listing::default() })
    }

    fn read(&self, path: &str, from: u64, most: u64) -> Result<Extract, Failure> {
        let bytes = self.files.get(path).ok_or_else(|| Failure::Missing(path.into()))?;
        let stamp = Stamp { size: wide(bytes.len()), changed: 1 };
        Ok(Extract { bytes: bytes.iter().skip(far(from)).take(far(most)).copied().collect(), stamp })
    }
}

fn pick<'a>(random: &mut Seeded, parts: &[&'a str]) -> &'a str {
    parts.get(far(random.below(wide(parts.len())))).copied().unwrap_or("")
}

fn line(random: &mut Seeded) -> Vec<u8> {
    let depth = far(random.below(400).saturating_add(1));
    let count = random.below(20).saturating_add(1);
    let words = random.words(count);
    let ident = random.below(5);
    let broken = format!(r#"{{"id": "k{ident}", "text": "{words}"}}"#);
    let cut = far(random.below(wide(broken.len())));
    let invalid = [b"{\"id\": \"k".as_slice(), &[0xff, 0xc0, 0x80], b"\", \"text\": \"t\"}"].concat();
    let text = match random.below(14) {
        0..=2 => broken,
        3 => format!(r#"{{"text": "{words}", "year": {ident}}}"#),
        4 => broken.get(..cut).unwrap_or_default().to_owned(),
        5 => format!(r#"{{"text": "x", "deep": {}{}}}"#, "[".repeat(depth), "]".repeat(depth)),
        6 => "[".repeat(depth),
        7 => format!(
            r#"{{"id": {}, "text": "{words}"}}"#,
            pick(random, &["1e999", "-1e999", "123456789012345678901234567890"])
        ),
        8 => return invalid,
        9 => pick(random, &["", " ", "\t", "\r", "\u{feff}"]).to_owned(),
        10 => pick(
            random,
            &["[]", "\"text\"", "12", "null", "true", "{}", r#"{"id": "k1"}"#, r#"{"text": [], "body": [1]}"#],
        )
        .to_owned(),
        11 => format!("\u{feff}{broken}"),
        12 => format!(r#"{{"id": "k{ident}", "text": "{}"}}"#, words.repeat(far(random.below(2000).saturating_add(1)))),
        _ => format!("{{\"id\": \"a\\u0000{ident}\", \"text\": \"\u{1}\u{7f}{words}\"}}"),
    };
    text.into_bytes()
}

struct Expected {
    added: u64,
    failed: BTreeSet<String>,
}

fn expected(lines: &[Vec<u8>]) -> Expected {
    let mut expected = Expected { added: 0, failed: BTreeSet::new() };
    let mut ids = BTreeSet::new();
    for (index, bytes) in lines.iter().enumerate() {
        let number = wide(index).saturating_add(1);
        if bytes.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        match record(bytes, number) {
            Err(unread) => drop(expected.failed.insert(format!("line {number} {unread}"))),
            Ok(read) if ids.insert(read.id.clone()) => expected.added = expected.added.saturating_add(1),
            Ok(read) => {
                let id = read.id;
                let reason = format!(
                    "line {number}: another record of this file has the id `{id}` too: give each record its own id"
                );
                expected.failed.insert(reason);
            }
        }
    }
    expected
}

fn name(random: &mut Seeded, number: u64) -> String {
    let mut name = String::new();
    for _ in 0..=random.below(5) {
        name.push_str(pick(random, NAME_PARTS));
    }
    if random.below(4) == 0 {
        name.push_str(&"n".repeat(far(random.below(900).saturating_add(200))));
    }
    format!("{name}{number}.txt")
}

#[test]
fn hostile_records_are_read_or_named() -> Result<(), Box<dyn std::error::Error>> {
    let mut random = Seeded::new(0x51f7_5a11);
    for round in 0..ROUNDS {
        let lines: Vec<Vec<u8>> = (0..=random.below(MOST_LINES)).map(|_| line(&mut random)).collect();
        let mut files = BTreeMap::from([(RECORDS.to_owned(), lines.join(&b'\n'))]);
        let names = random.below(MOST_NAMES).saturating_add(1);
        for number in 0..names {
            files.insert(name(&mut random, number), format!("note {round} {number} {}", random.words(5)).into_bytes());
        }
        let kit = Kit::new()?;
        let report =
            sync(&kit.pool, &kit.collection, std::sync::Arc::new(Bytes { files }), plan(3, Duration::from_secs(60)))?;
        let wanted = expected(&lines);
        let failed: BTreeSet<String> = report
            .failed
            .iter()
            .map(|skipped| {
                assert_eq!(skipped.path, RECORDS);
                skipped.reason.clone()
            })
            .collect();
        assert_eq!(failed, wanted.failed, "round {round}");
        assert_eq!(
            (report.added, report.failures),
            (wanted.added.saturating_add(names), wide(wanted.failed.len())),
            "round {round}"
        );
    }
    Ok(())
}
