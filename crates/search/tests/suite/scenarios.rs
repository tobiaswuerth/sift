use std::sync::Arc;
use std::time::Duration;

use sift_encode::Encoder;
use sift_index::lex::RULES;
use sift_search::answer::{Missing, Refusal};
use sift_store::failure::Failure;
use sift_store::manifest::{Manifest, Segment};
use sift_sync::Report;
use sift_sync::report::Skipped;
use sift_testkit::encoder::{Fake, Manner};
use sift_testkit::kit::{Kit, MFA, RECORDS, VPN, encoded_sync, filled};
use sift_testkit::meaning::meant;

type Tested = Result<(), Box<dyn std::error::Error>>;

fn crash_reason(result: Result<Report, Failure>) -> Option<String> {
    let Err(Failure::Refused { reason, .. }) = result else { return None };
    Some(reason)
}

#[test]
fn a_synced_folder_is_found_by_its_words() -> Tested {
    let kit = filled()?;
    let report = kit.sync()?;
    assert_eq!((report.added, report.changed, report.removed, report.unchanged, report.skipped), (7, 0, 0, 0, 1));
    assert_eq!((report.passages, report.failed.len()), (8, 0));
    assert_eq!(
        report.stages.iter().map(|stage| stage.name).collect::<Vec<_>>(),
        ["list", "diff", "read", "convert", "index", "merge"]
    );
    let units: Vec<u64> = report.stages.iter().map(|stage| stage.tally.units).collect();
    assert_eq!(units.get(..4), Some(&[5, 5, 5, 5][..]));
    assert!(units.get(4).is_some_and(|built| (2..=8).contains(built)));
    assert!(report.elapsed > Duration::ZERO);
    let answer = kit.search("wireguard", 4000)?;
    let hit = answer.hits.first().ok_or("hit")?;
    assert_eq!((hit.at.as_str(), hit.under.as_str()), ("kit/notes/vpn.md:1-7", "VPN access"));
    assert_eq!(hit.text, VPN.trim_end());
    assert_eq!((answer.hits.len(), answer.left_out.len(), answer.more, answer.partial.clone()), (1, 0, 0, None));
    assert_eq!(
        answer.steps.iter().map(|timed| timed.step).collect::<Vec<_>>(),
        ["parse", "words", "encode", "vectors", "rank", "assemble"]
    );
    Ok(())
}

#[test]
fn records_and_text_files_are_found_by_their_words() -> Tested {
    let kit = filled()?;
    kit.sync()?;
    assert_eq!(kit.found("quartz")?, ["kit/data/items.jsonl#R-1:1-3"]);
    assert_eq!(kit.found("moon")?, ["kit/data/items.jsonl#7:1-5"]);
    assert_eq!(kit.found("longest")?, ["kit/data/items.jsonl#4:1-3"]);
    assert_eq!(kit.found("HELPDESK authenticator")?, ["kit/notes/mfa.txt:1-3"]);
    assert_eq!(kit.found("absent")?.len(), 0);
    assert_eq!(kit.read("kit/data/items.jsonl#7", 4000)?.text, "Tides\n\nThe moon pulls.\n\nThe sea follows.");
    Ok(())
}

#[test]
fn a_record_with_a_title_and_no_text_is_found_by_its_title() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("papers.jsonl", "{\"id\": \"p1\", \"title\": \"Basalt columns of the north\", \"abstract\": \"\"}\n");
    let report = kit.sync()?;
    assert_eq!((report.added, report.failed.len()), (1, 0), "{:?}", report.failed);
    assert_eq!(kit.found("basalt columns")?, ["kit/papers.jsonl#p1:1-1"]);
    Ok(())
}

#[test]
fn a_query_longer_than_the_words_searched_says_it_was_searched_by_its_beginning() -> Tested {
    let kit = filled()?;
    kit.sync()?;
    let rest: Vec<String> = (0..80).map(|number| format!("filler{number}")).collect();
    let answer = kit.search(&format!("wireguard tunnel {}", rest.join(" ")), 4_000)?;
    assert_eq!(answer.hits.first().map(|hit| hit.at.as_str()), Some("kit/notes/vpn.md:1-7"));
    let note = answer.partial.unwrap_or_default();
    assert!(note.contains("was searched by words for its first 64; a model, where set, read it whole"), "{note}");
    Ok(())
}

#[test]
fn quoted_text_that_no_passage_holds_is_named_absent() -> Tested {
    let kit = filled()?;
    kit.sync()?;
    let answer = kit.search("\"wireguard client service\" \"tunnel service\"", 4_000)?;
    assert!(answer.hits.is_empty(), "{:?}", answer.hits);
    assert_eq!(answer.absent, [Missing { word: "\"wireguard client service\"".to_owned(), nearest: None }]);
    let found = kit.search("\"tunnel service\"", 4_000)?;
    assert_eq!((found.hits.len(), found.absent.len()), (1, 0));
    let both = kit.search("\"wireguard client service\" zebrafish", 4_000)?;
    let named: Vec<&str> = both.absent.iter().map(|missing| missing.word.as_str()).collect();
    assert_eq!(named, ["zebrafish", "\"wireguard client service\""]);
    Ok(())
}

#[test]
fn a_second_sync_of_an_unchanged_folder_reads_nothing() -> Tested {
    let kit = filled()?;
    kit.sync()?;
    let (reads, number) = (kit.tree.reads(), kit.collection.snapshot().manifest().number);
    let report = kit.sync()?;
    assert_eq!((report.added, report.changed, report.removed, report.unchanged, report.passages), (0, 0, 0, 7, 0));
    assert_eq!((kit.tree.reads(), kit.collection.snapshot().manifest().number), (reads, number));
    assert_eq!(kit.found("quartz")?, ["kit/data/items.jsonl#R-1:1-3"]);
    Ok(())
}

#[test]
fn changed_moved_copied_and_deleted_files_are_followed() -> Tested {
    let kit = filled()?;
    kit.sync()?;
    kit.tree.put("notes/vpn.md", "# VPN access\n\nConnect with the openvpn client.\n");
    kit.tree.touch("data/items.jsonl");
    kit.tree.remove("notes/mfa.txt");
    kit.tree.put("moved/mfa.txt", MFA);
    let report = kit.sync()?;
    assert_eq!((report.added, report.changed, report.removed, report.unchanged, report.passages), (1, 1, 1, 5, 1));
    assert_eq!(kit.found("wireguard")?.len(), 0);
    assert_eq!(kit.found("openvpn")?, ["kit/notes/vpn.md:1-3"]);
    assert_eq!(kit.found("helpdesk")?, ["kit/moved/mfa.txt:1-3"]);
    assert_eq!(kit.read("kit/notes/mfa.txt:1-1", 100).err(), Some(Refusal::Unknown("kit/notes/mfa.txt".to_owned())));
    kit.tree.put("copy/mfa.txt", MFA);
    kit.tree.touch("notes/vpn.md");
    let copied = kit.sync()?;
    assert_eq!((copied.added, copied.changed, copied.removed, copied.passages), (1, 0, 0, 0));
    let answer = kit.search("helpdesk", 4000)?;
    let hit = answer.hits.first().ok_or("hit")?;
    assert_eq!((hit.at.as_str(), hit.copies.clone()), ("kit/copy/mfa.txt:1-3", vec!["kit/moved/mfa.txt".to_owned()]));
    kit.tree.remove("copy/mfa.txt");
    kit.tree.remove("moved/mfa.txt");
    assert_eq!(kit.sync()?.removed, 2);
    assert_eq!(kit.found("helpdesk")?.len(), 0);
    kit.tree.put("back/mfa.txt", MFA);
    let restored = kit.sync()?;
    assert_eq!(restored.added, 1);
    assert_eq!(kit.found("helpdesk")?, ["kit/back/mfa.txt:1-3"]);
    Ok(())
}

#[test]
fn changed_added_and_removed_records_are_followed() -> Tested {
    let kit = filled()?;
    kit.sync()?;
    let changed = RECORDS.replace("A quartz crystal keeps time.", "A caesium atom keeps time.").replace(
        "{\"headline\": \"No id\", \"note\": \"the longest string is the text here\"}\n",
        "{\"id\": \"new\", \"text\": \"a fresh record\"}",
    );
    kit.tree.put("data/items.jsonl", &changed);
    let report = kit.sync()?;
    assert_eq!((report.added, report.changed, report.removed, report.unchanged, report.passages), (1, 1, 1, 5, 2));
    assert_eq!(kit.found("crystal")?.len(), 0);
    assert_eq!(kit.found("caesium")?, ["kit/data/items.jsonl#R-1:1-3"]);
    assert_eq!(kit.found("fresh")?, ["kit/data/items.jsonl#new:1-1"]);
    assert_eq!(kit.found("longest")?.len(), 0);
    assert_eq!(kit.found("moon")?, ["kit/data/items.jsonl#7:1-5"]);
    kit.tree.remove("data/items.jsonl");
    assert_eq!(kit.sync()?.removed, 3);
    assert_eq!(kit.found("moon")?.len(), 0);
    Ok(())
}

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
        Some(&[("data/items.jsonl", "data/items.jsonl: access is denied"), ("notes", "notes: access is denied")][..])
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
    let read = kit.sync()?;
    assert_eq!(
        read.failed,
        [Skipped { path: "notes/vpn.md".to_owned(), reason: "notes/vpn.md: access is denied".to_owned() }]
    );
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
    assert_eq!((again.unchanged, again.failed.len(), again.added), (70, 1, 0));
    Ok(())
}

#[test]
fn a_long_sync_publishes_as_it_goes() -> Tested {
    let kit = Kit::new()?;
    for number in 0..12 {
        kit.tree.put(&format!("{number}.md"), &format!("note {number} holds marker{number}"));
        kit.tree.put(&format!("copy{number}.md"), &format!("note {number} holds marker{number}"));
    }
    kit.tree.stall(Duration::from_millis(15));
    let report = kit.synced(Duration::from_millis(5))?;
    assert_eq!((report.added, report.passages), (24, 12));
    assert!(kit.collection.snapshot().manifest().number > 1);
    let answer = kit.search("marker7", 4000)?;
    let hit = answer.hits.first().ok_or("hit")?;
    assert_eq!((hit.at.as_str(), hit.copies.clone()), ("kit/7.md:1-1", vec!["kit/copy7.md".to_owned()]));
    Ok(())
}

#[test]
fn a_sync_killed_at_any_write_leaves_a_state_the_next_sync_completes() -> Tested {
    let kit = filled()?;
    kit.sync()?;
    kit.tree.put("notes/vpn.md", "# VPN access\n\nConnect with the openvpn client.\n");
    kit.tree.remove("notes/mfa.txt");
    kit.tree.put("new.txt", "a brand new note");
    let mut crash = 0;
    loop {
        let files = Arc::new(kit.files.faults.restarted());
        let dying = kit.again(&files)?;
        files.faults.crash_at(files.faults.changes().saturating_add(crash));
        let ended = dying.sync();
        if !files.faults.crashed() {
            assert_eq!(ended.map(|report| report.added), Ok(1), "the sync that met no crash is whole");
            break;
        }
        assert_eq!(crash_reason(ended).as_deref(), Some("the process crashed"), "crash {crash}");
        drop(dying);
        let after = kit.again(&Arc::new(files.faults.restarted()))?;
        assert_old_or_new(&after, crash)?;
        after.sync()?;
        assert_eq!(after.found("openvpn")?, ["kit/notes/vpn.md:1-3"], "crash {crash}");
        assert_eq!(after.found("brand")?, ["kit/new.txt:1-1"], "crash {crash}");
        assert!(after.found("wireguard helpdesk")?.is_empty(), "crash {crash}");
        assert_eq!(after.found("quartz")?, ["kit/data/items.jsonl#R-1:1-3"], "crash {crash}");
        crash += 1;
    }
    assert!(crash > 15, "only {crash} writes were killed");
    Ok(())
}

#[test]
fn a_sync_with_an_encoder_killed_at_any_write_leaves_a_state_the_next_sync_completes() -> Tested {
    assert_killed_writes(0, 2)
}

#[test]
fn a_sync_with_an_encoder_killed_at_the_other_writes_leaves_a_state_the_next_sync_completes() -> Tested {
    assert_killed_writes(1, 2)
}

fn assert_old_or_new(after: &Kit, crash: u64) -> Tested {
    let old = after.found("wireguard")? == ["kit/notes/vpn.md:1-7"] && after.found("openvpn")?.is_empty();
    let new = after.found("openvpn")? == ["kit/notes/vpn.md:1-3"] && after.found("wireguard")?.is_empty();
    let kept = after.found("helpdesk")? == ["kit/notes/mfa.txt:1-3"];
    let removed = new && after.found("helpdesk")?.is_empty();
    assert!((old || new) && (kept || removed), "crash {crash}");
    Ok(())
}

fn assert_killed_writes(offset: u64, stride: u64) -> Tested {
    let kit = filled()?;
    kit.sync()?;
    let encoder: Arc<dyn Encoder> = Arc::new(Fake::with("model", Manner::aliased(&[["boat", "wireguard"]])));
    let every = Duration::from_millis(1);
    encoded_sync(&kit, &encoder, every)?;
    kit.tree.put("notes/vpn.md", "# VPN access\n\nConnect with the openvpn client.\n");
    kit.tree.remove("notes/mfa.txt");
    kit.tree.put("new.txt", "a brand new note");
    let mut crash = offset;
    let mut killed = 0_u64;
    loop {
        let files = Arc::new(kit.files.faults.restarted());
        let dying = kit.again(&files)?;
        files.faults.crash_at(files.faults.changes().saturating_add(crash));
        let ended = encoded_sync(&dying, &encoder, every);
        if !files.faults.crashed() {
            let report = ended?;
            assert_eq!((report.added, report.meaning.is_none()), (1, true), "the sync that met no crash is whole");
            break;
        }
        assert_eq!(crash_reason(ended).as_deref(), Some("the process crashed"), "crash {crash}");
        drop(dying);
        let after = kit.again(&Arc::new(files.faults.restarted()))?;
        assert_old_or_new(&after, crash)?;
        let report = encoded_sync(&after, &encoder, every)?;
        assert_eq!(report.meaning, None, "crash {crash}");
        assert_eq!(after.found("openvpn")?, ["kit/notes/vpn.md:1-3"], "crash {crash}");
        assert_eq!(after.found("brand")?, ["kit/new.txt:1-1"], "crash {crash}");
        assert!(after.found("wireguard helpdesk")?.is_empty(), "crash {crash}");
        assert_eq!(after.found("quartz")?, ["kit/data/items.jsonl#R-1:1-3"], "crash {crash}");
        let answer = meant(&after, "boat", 100_000, Some(&encoder))?;
        assert_eq!(answer.partial, None, "crash {crash}");
        crash = crash.saturating_add(stride);
        killed = killed.saturating_add(1);
    }
    assert!(killed > 10, "only {killed} writes were killed");
    Ok(())
}

#[test]
fn a_record_whose_id_another_record_of_its_file_has_is_reported_and_the_other_kept() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("rows.jsonl", "{\"id\": \"2\", \"text\": \"first granite\"}\n{\"text\": \"second granite\"}\n");
    let report = kit.sync()?;
    assert_eq!(report.failures, 1, "{report:?}");
    let Skipped { path, reason } = report.failed.first().ok_or("one failure")?;
    assert_eq!(path, "rows.jsonl");
    assert!(reason.starts_with("line 2: another record of this file has the id `2` too"), "{reason}");
    assert_eq!(kit.found("granite")?, ["kit/rows.jsonl#2:1-1"]);
    assert_eq!(kit.read("kit/rows.jsonl#2", 4000)?.text, "first granite");
    Ok(())
}

#[test]
fn a_sync_whose_source_unwinds_fails_with_why_and_the_next_sync_runs() -> Tested {
    let kit = filled()?;
    kit.tree.put("broken.md", "never indexed");
    kit.tree.breaks(&["broken.md"]);
    let failed = kit.sync().err().map_or_else(String::new, |failure| failure.to_string());
    assert!(failed.ends_with("the sync stopped on an internal error: the source broke reading broken.md"), "{failed}");
    kit.tree.breaks(&[]);
    let report = kit.sync()?;
    assert_eq!(report.failed, Vec::new());
    assert!(kit.search("indexed", 4_000)?.hits.iter().any(|hit| hit.at.starts_with("kit/broken.md")));
    Ok(())
}

#[test]
fn a_word_written_with_eszett_is_found_by_its_swiss_spelling_and_the_other_way() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("de.md", "Die Straße ist gesperrt.");
    kit.tree.put("ch.md", "Die Strasse bleibt offen.");
    kit.sync()?;
    let mut by_eszett = kit.found("Straße")?;
    by_eszett.sort();
    let mut by_ss = kit.found("strasse")?;
    by_ss.sort();
    assert_eq!(by_eszett, ["kit/ch.md:1-1", "kit/de.md:1-1"]);
    assert_eq!(by_ss, by_eszett);
    Ok(())
}

#[test]
fn a_store_indexed_by_older_word_rules_is_rederived_by_the_next_sync() -> Tested {
    let kit = filled()?;
    kit.sync()?;
    let found = kit.found("wireguard")?;
    assert_ne!(found, Vec::<String>::new());
    let current = kit.collection.snapshot().manifest().clone();
    let aged: Vec<Segment> = current.segments.iter().map(|segment| Segment { rules: 0, ..segment.clone() }).collect();
    let older = Manifest { number: current.number.saturating_add(1), segments: aged, ..current };
    sift_store::publish::publish(kit.files.as_ref(), kit.collection.folder(), &older)?.settle()?;
    let reopened = kit.again(&kit.files)?;
    reopened.sync()?;
    let rules: Vec<u64> =
        reopened.collection.snapshot().manifest().segments.iter().map(|segment| segment.rules).collect();
    assert_eq!(rules, vec![RULES; rules.len()]);
    assert_eq!(reopened.found("wireguard")?, found);
    Ok(())
}
