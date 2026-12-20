use std::fmt::Write;

use sift_testkit::kit::Kit;
use sift_testkit::seeded::Seeded;

type Tested = Result<(), Box<dyn std::error::Error>>;

#[test]
fn record_ids_with_colon_hash_and_percent_read_back_from_their_addresses() -> Tested {
    let kit = Kit::new()?;
    let ids = ["a:12", "x:y", "a#b", "a%b"];
    let mut lines = String::new();
    for (number, id) in ids.iter().enumerate() {
        writeln!(lines, "{{\"id\": \"{id}\", \"text\": \"marker{number} alpha\"}}")?;
    }
    kit.tree.put("records.jsonl", &lines);
    kit.sync()?;
    let escaped = ["a%3A12", "x%3Ay", "a%23b", "a%25b"];
    for (number, id) in escaped.iter().enumerate() {
        let answer = kit.search(&format!("marker{number}"), 4_000)?;
        let hit = answer.hits.first().ok_or("a record hit")?;
        assert_eq!(hit.at, format!("kit/records.jsonl#{id}:1-1"));
        let read = kit.read(&hit.at, 4_000)?;
        let body = format!("marker{number} alpha");
        assert_eq!((read.at.as_str(), read.text.as_str()), (hit.at.as_str(), body.as_str()));
        let bare = kit.read(&format!("kit/records.jsonl#{id}"), 4_000)?;
        assert_eq!(bare.at, format!("kit/records.jsonl#{id}:1-1"));
    }
    Ok(())
}

fn json_text(text: &str) -> String {
    let mut quoted = String::new();
    for letter in text.chars() {
        match letter {
            '"' => quoted.push_str("\\\""),
            letter if letter == char::from(92) => {
                quoted.push(letter);
                quoted.push(letter);
            }
            _ => quoted.push(letter),
        }
    }
    quoted
}

fn printable(seeded: &mut Seeded) -> String {
    let first = seeded.below(94).saturating_add(33);
    let rest = seeded.below(12);
    let tail: String =
        (0..rest).map(|_| char::from(u8::try_from(seeded.below(95).saturating_add(32)).unwrap_or(b'x'))).collect();
    char::from(u8::try_from(first).unwrap_or(b'x')).to_string() + &tail
}

#[test]
fn an_address_of_any_printable_record_id_reads_back_the_same_record() -> Tested {
    let kit = Kit::new()?;
    let mut seeded = Seeded::new(0x6d36_0301);
    let mut ids = Vec::new();
    for number in 0..24 {
        let id = printable(&mut seeded);
        let line = format!("{{\"id\": \"{}\", \"text\": \"marker{number} beta\"}}\n", json_text(&id));
        kit.tree.put(&format!("rows/r{number}.jsonl"), &line);
        ids.push(id);
    }
    kit.sync()?;
    for (number, id) in ids.iter().enumerate() {
        let answer = kit.search(&format!("marker{number}"), 4_000)?;
        let hit = answer.hits.first().ok_or("a record hit")?;
        let read = kit.read(&hit.at, 4_000)?;
        assert_eq!(read.text, format!("marker{number} beta"), "id {id:?}");
        assert_eq!(read.at, hit.at, "id {id:?}");
        let (bare, _) = hit.at.rsplit_once(':').ok_or("a record address holds its lines")?;
        let read_bare = kit.read(bare, 4_000)?;
        assert_eq!(read_bare.text, format!("marker{number} beta"), "id {id:?}");
        assert_eq!(read_bare.at, hit.at, "id {id:?}");
    }
    Ok(())
}
