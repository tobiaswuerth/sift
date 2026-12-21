use sift_testkit::kit::Kit;

type Tested = Result<(), Box<dyn std::error::Error>>;

#[test]
fn a_record_address_escapes_colon_hash_and_percent_in_its_id() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put(
        "rows.jsonl",
        "{\"id\": \"a:b#c%d\", \"text\": \"first granite\"}
",
    );
    let report = kit.sync()?;
    assert_eq!((report.added, report.failures), (1, 0));
    let path = "rows.jsonl#a%3Ab%23c%25d";
    let entry = kit.collection.snapshot().catalog().get(kit.collection.working(), path)?;
    assert_eq!(entry.map(|entry| entry.path), Some(path.to_owned()));
    Ok(())
}
