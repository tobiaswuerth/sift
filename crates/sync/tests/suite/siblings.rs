use sift_testkit::kit::Kit;

use crate::nested::{Tested, skipped};

const FILE: &str = "a.jsonl";
const SIBLING: &str = "a.jsonl#b.jsonl";
const UNREAD: &str = "a.jsonl#x";

fn begun() -> Result<Kit, Box<dyn std::error::Error>> {
    let kit = Kit::new()?;
    kit.tree.put(FILE, "{\"id\": \"one\", \"text\": \"granite sound\"}\n{\"id\": \"x/y\", \"text\": \"slate roof\"}\n");
    Ok(kit)
}

#[test]
fn the_records_of_a_deleted_file_are_gone_though_its_name_begins_like_another_files() -> Tested {
    let kit = begun()?;
    kit.tree.put(SIBLING, "{\"id\": \"two\", \"text\": \"basalt cliff\"}\n");
    assert_eq!(kit.sync()?.added, 3);
    assert_eq!(kit.sync()?.unchanged, 3);
    kit.tree.remove(SIBLING);
    let report = kit.sync()?;
    assert_eq!((report.removed, report.unchanged), (1, 2));
    assert_eq!(kit.found("basalt")?, Vec::<String>::new());
    assert_eq!(kit.found("granite")?.len(), 1);
    Ok(())
}

#[test]
fn a_bad_line_is_told_of_its_own_file_and_not_of_one_whose_name_it_begins_with() -> Tested {
    let kit = begun()?;
    kit.tree.put(SIBLING, "not json\n");
    let first = kit.sync()?;
    let second = kit.sync()?;
    let named: Vec<&str> = second.failed.iter().map(|told| told.path.as_str()).collect();
    assert_eq!((first.failures, second.failures, named), (1, 1, vec![SIBLING]));
    Ok(())
}

#[test]
fn a_file_that_cannot_be_read_does_not_claim_the_records_of_a_file_whose_name_begins_with_its_own() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put(SIBLING, "{\"id\": \"two\", \"text\": \"basalt cliff\"}\n");
    kit.sync()?;
    kit.tree.put(FILE, "{\"id\": \"one\", \"text\": \"granite sound\"}\n");
    kit.tree.refuse(&[FILE]);
    let report = kit.sync()?;
    assert_eq!((report.unchanged, report.removed), (1, 0));
    assert_eq!(report.failed, [skipped(FILE, "a.jsonl: access is denied")]);
    Ok(())
}

#[test]
fn a_folder_that_cannot_be_listed_claims_no_text_if_none_lies_below_it_whatever_lies_behind_it() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("bare/rows.jsonl", "\n");
    kit.tree.put("later/note.txt", "granite sound");
    kit.sync()?;
    kit.tree.refuse(&["bare"]);
    assert_eq!(kit.sync()?.failed, [skipped("bare", "bare: access is denied")]);
    Ok(())
}

#[test]
fn a_folder_that_cannot_be_listed_neither_keeps_nor_claims_a_record_whose_address_lies_below_its_name() -> Tested {
    let kit = begun()?;
    kit.sync()?;
    kit.tree.put(FILE, "{\"id\": \"one\", \"text\": \"granite sound\"}\n");
    kit.tree.put("a.jsonl#x/note.txt", "chalk note");
    kit.tree.refuse(&[UNREAD]);
    let report = kit.sync()?;
    assert_eq!((report.unchanged, report.removed), (1, 1));
    assert_eq!(report.failed, [skipped(UNREAD, "a.jsonl#x: access is denied")]);
    assert_eq!(kit.found("slate")?, Vec::<String>::new());
    Ok(())
}
