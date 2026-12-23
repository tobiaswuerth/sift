use sift_sync::report::Skipped;
use sift_testkit::kit::{Kit, filled};

type Tested = Result<(), Box<dyn std::error::Error>>;

#[test]
fn what_cannot_be_read_is_reported_and_what_was_stored_is_kept() -> Tested {
    let kit = filled()?;
    kit.sync()?;
    kit.tree.refuse(&["notes", "data/items.jsonl"]);
    kit.tree.touch("data/items.jsonl");
    kit.tree.put("bad.jsonl", "not json\n[1]\n{\"id\": \"empty\"}\n{\"id\": \"fine\", \"text\": \"a sound record\"}\n");
    let report = kit.sync()?;
    let reasons: Vec<(&str, &str)> =
        report.failed.iter().map(|skipped| (skipped.path.as_str(), skipped.reason.as_str())).collect();
    assert_eq!(reasons.len(), 5);
    assert_eq!(reasons.first(), Some(&("bad.jsonl", "line 1 is not JSON: expected ident at line 1 column 2")));
    assert_eq!(
        reasons.get(1..3),
        Some(&[("bad.jsonl", "line 2 is not a JSON object"), ("bad.jsonl", "line 3 has no text")][..])
    );
    assert_eq!(
        reasons.get(3..),
        Some(
            &[
                (
                    "data/items.jsonl",
                    "data/items.jsonl: access is denied; what an earlier sync read of it is still found"
                ),
                ("notes", "notes: access is denied; what an earlier sync read of it is still found")
            ][..]
        )
    );
    assert_eq!((report.added, report.removed), (1, 0));
    assert_eq!(kit.found("wireguard")?, ["kit/notes/vpn.md:1-7"]);
    assert_eq!(kit.found("quartz")?, ["kit/data/items.jsonl#R-1:1-3"]);
    assert_eq!(kit.found("sound")?, ["kit/bad.jsonl#fine:1-1"]);
    kit.tree.refuse(&[]);
    kit.tree.touch("notes/vpn.md");
    kit.tree.refuse(&["notes/vpn.md", ""]);
    let refused = kit.sync().err().map(|failure| failure.to_string());
    let reason = refused.unwrap_or_default();
    assert!(reason.contains("its folder could not be listed, so nothing was changed"), "{reason}");
    assert_eq!(kit.found("wireguard")?, ["kit/notes/vpn.md:1-7"]);
    kit.tree.refuse(&["notes/vpn.md"]);
    let failed = kit.sync()?.failed;
    let told: Vec<(&str, &str)> =
        failed.iter().map(|skipped| (skipped.path.as_str(), skipped.reason.as_str())).collect();
    let records = "line 1 is not JSON: expected ident at line 1 column 2; 3 refusals in this file";
    let note = "notes/vpn.md: access is denied; what an earlier sync read of it is still found";
    assert_eq!(told, [("bad.jsonl", records), ("notes/vpn.md", note)]);
    assert_eq!(kit.found("wireguard")?, ["kit/notes/vpn.md:1-7"]);
    Ok(())
}

#[test]
fn files_and_lines_past_the_largest_size_are_reported_not_read() -> Tested {
    let kit = Kit::new()?;
    let large = "a".repeat((64 << 20) + 1);
    kit.tree.put("large.txt", &large);
    kit.tree.put("line.jsonl", &large);
    let pad = "p".repeat(90 << 10);
    let records: Vec<String> = (0..70)
        .map(|number| format!("{{\"id\": {number}, \"text\": \"record {number} zebra\", \"pad\": \"{pad}\"}}"))
        .collect();
    kit.tree.put("many.jsonl", &records.join("\n"));
    let report = kit.sync()?;
    let large_file =
        Skipped { path: "large.txt".to_owned(), reason: "is larger than 64 MiB: split the file".to_owned() };
    let line =
        Skipped { path: "line.jsonl".to_owned(), reason: "holds a line longer than 64 MiB: split it".to_owned() };
    assert_eq!(report.failed, [large_file, line]);
    assert_eq!((report.added, report.passages), (70, 70));
    assert_eq!(kit.found("zebra")?.len(), 70);
    assert_eq!(kit.found("69")?, ["kit/many.jsonl#69:1-1"]);
    let again = kit.sync()?;
    assert_eq!((again.unchanged, again.failed, again.added), (70, report.failed, 0));
    Ok(())
}
