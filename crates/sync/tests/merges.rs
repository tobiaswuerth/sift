use std::sync::Arc;
use std::time::Duration;

use sift_core::passages::Policy;
use sift_encode::Encoder;
use sift_sync::merge::merges;
use sift_sync::{Plan, sync};
use sift_testkit::encoder::Fake;
use sift_testkit::kit::Kit;
use sift_testkit::meaning::{encode, meant};

type Tested = Result<(), Box<dyn std::error::Error>>;

const EVERY: Duration = Duration::from_secs(60);

fn put(kit: &Kit, from: usize, count: usize) {
    for number in from..from + count {
        kit.tree.put(&format!("docs/d{number:03}.txt"), &format!("ferry {} cargo", tag(number)));
    }
}

fn segments(kit: &Kit) -> usize {
    kit.collection.snapshot().parts().len()
}

fn rows(kit: &Kit) -> u32 {
    kit.collection.snapshot().parts().iter().map(|part| part.opened.lexicon.rows()).sum()
}

fn vectors(kit: &Kit) -> u32 {
    kit.collection.snapshot().parts().iter().map(|part| sift_index::scan::covered(&part.vectors)).sum()
}

fn encoder() -> Arc<dyn Encoder> {
    Arc::new(Fake::new("model").aliased("boat", "ferry"))
}

fn sized(kit: &Kit, rows: usize) -> Result<(), Box<dyn std::error::Error>> {
    let plan = Plan {
        policy: Policy::STANDARD,
        segment_rows: rows,
        every: EVERY,
        rooms: [2, 1, 1, 1, 1],
        source: "tree".to_owned(),
    };
    sync(&kit.pool, &kit.collection, kit.tree.clone(), plan)?;
    Ok(())
}

#[test]
fn eight_segments_of_one_size_become_one_and_search_is_unchanged() -> Tested {
    let kit = Kit::new()?;
    put(&kit, 0, 24);
    kit.sync()?;
    assert_eq!(segments(&kit), 8);
    let before = kit.search("ferry", 100_000)?.hits;
    assert_eq!(before.len(), 24);
    assert_eq!(merges(&kit.collection)?, 8);
    assert_eq!(segments(&kit), 1);
    assert_eq!(rows(&kit), 24);
    assert_eq!(kit.search("ferry", 100_000)?.hits, before);
    assert_eq!(kit.collection.snapshot().manifest().documents, 24);
    assert_eq!(kit.found(&tag(17))?, ["kit/docs/d017.txt:1-1"]);
    Ok(())
}

#[test]
fn seven_segments_do_not_merge() -> Tested {
    let kit = Kit::new()?;
    put(&kit, 0, 21);
    kit.sync()?;
    assert_eq!(segments(&kit), 7);
    assert_eq!(merges(&kit.collection)?, 0);
    assert_eq!(segments(&kit), 7);
    Ok(())
}

#[test]
fn merging_twice_does_nothing_the_second_time() -> Tested {
    let kit = Kit::new()?;
    put(&kit, 0, 24);
    kit.sync()?;
    merges(&kit.collection)?;
    let number = kit.collection.snapshot().manifest().number;
    assert_eq!(merges(&kit.collection)?, 0);
    assert_eq!(kit.collection.snapshot().manifest().number, number);
    Ok(())
}

#[test]
fn seven_unencoded_segments_and_one_encoded_of_the_same_size_do_not_merge() -> Tested {
    let kit = Kit::new()?;
    let encoder = encoder();
    put(&kit, 0, 3);
    kit.sync()?;
    encode(&kit, &encoder, EVERY)?;
    put(&kit, 3, 21);
    kit.sync()?;
    assert_eq!(segments(&kit), 8);
    assert_eq!(vectors(&kit), 3);
    assert_eq!(merges(&kit.collection)?, 0);
    assert_eq!((segments(&kit), vectors(&kit)), (8, 3));
    Ok(())
}

#[test]
fn eight_encoded_segments_merge_and_keep_their_vectors_and_meaning_hits() -> Tested {
    let kit = Kit::new()?;
    let encoder = encoder();
    put(&kit, 0, 24);
    kit.sync()?;
    encode(&kit, &encoder, EVERY)?;
    assert_eq!(vectors(&kit), 24);
    let before = meant(&kit, "boat", 100_000, Some(&encoder))?;
    assert_eq!(before.hits.len(), 24);
    assert_eq!(merges(&kit.collection)?, 8);
    assert_eq!((segments(&kit), vectors(&kit), rows(&kit)), (1, 24, 24));
    let after = meant(&kit, "boat", 100_000, Some(&encoder))?;
    assert_eq!(after.hits, before.hits);
    assert_eq!(after.partial, None);
    Ok(())
}

#[test]
fn eight_unencoded_segments_merge_without_vectors_and_can_be_encoded_afterwards() -> Tested {
    let kit = Kit::new()?;
    put(&kit, 0, 24);
    kit.sync()?;
    assert_eq!(merges(&kit.collection)?, 8);
    assert_eq!((segments(&kit), vectors(&kit)), (1, 0));
    let encoder = encoder();
    encode(&kit, &encoder, EVERY)?;
    assert_eq!(vectors(&kit), 24);
    assert_eq!(meant(&kit, "boat", 100_000, Some(&encoder))?.hits.len(), 24);
    Ok(())
}

#[test]
fn a_store_encoded_only_in_part_merges_without_losing_a_vector() -> Tested {
    let kit = Kit::new()?;
    put(&kit, 0, 400);
    kit.sync()?;
    let failing: Arc<dyn Encoder> = Arc::new(Fake::new("model").failing_from(1));
    let meaning = encode(&kit, &failing, EVERY)?;
    assert!(meaning.failed.is_some(), "the encoder was told to fail");
    let held = vectors(&kit);
    assert!(held > 0 && held < 400, "{held}");
    let before = segments(&kit);
    assert!(merges(&kit.collection)? > 0, "the segments without vectors are merged");
    assert!(segments(&kit) < before);
    assert_eq!((vectors(&kit), rows(&kit)), (held, 400));
    let working: Arc<dyn Encoder> = Arc::new(Fake::new("model"));
    encode(&kit, &working, EVERY)?;
    assert_eq!(vectors(&kit), 400);
    Ok(())
}

#[test]
fn a_segment_with_more_than_a_fifth_of_its_rows_deleted_is_rewritten_alone() -> Tested {
    let kit = Kit::new()?;
    put(&kit, 0, 10);
    sized(&kit, 10)?;
    assert_eq!(segments(&kit), 1);
    kit.tree.remove("docs/d000.txt");
    kit.tree.remove("docs/d001.txt");
    sized(&kit, 10)?;
    assert_eq!(merges(&kit.collection)?, 0, "two of ten is exactly a fifth");
    kit.tree.remove("docs/d002.txt");
    sized(&kit, 10)?;
    assert_eq!(merges(&kit.collection)?, 1);
    assert_eq!((segments(&kit), rows(&kit)), (1, 7));
    assert_eq!(kit.search("ferry", 100_000)?.hits.len(), 7);
    assert_eq!(kit.found(&tag(0))?, Vec::<String>::new());
    assert_eq!(kit.collection.snapshot().manifest().documents, 7);
    Ok(())
}

#[test]
fn a_segment_of_only_dead_rows_leaves_no_rows_behind() -> Tested {
    let kit = Kit::new()?;
    put(&kit, 0, 3);
    kit.sync()?;
    for number in 0..3 {
        kit.tree.remove(&format!("docs/d{number:03}.txt"));
    }
    kit.sync()?;
    merges(&kit.collection)?;
    assert_eq!(rows(&kit), 0);
    assert_eq!(kit.search("ferry", 100)?.hits.len(), 0);
    assert_eq!(kit.collection.snapshot().manifest().documents, 0);
    Ok(())
}

/// A word made of letters only, so that no tokenizer splits it, and different for every number.
fn tag(number: usize) -> String {
    let letters: String = number
        .to_string()
        .chars()
        .filter_map(|digit| digit.to_digit(10))
        .filter_map(|digit| char::from_digit(digit + 10, 36))
        .collect();
    format!("q{letters}")
}

#[test]
fn a_document_without_passages_is_still_read_after_its_segment_is_merged() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("docs/blank.txt", "   \n");
    put(&kit, 0, 23);
    kit.sync()?;
    let before = kit.read("kit/docs/blank.txt", 100)?;
    assert_eq!(merges(&kit.collection)?, 8);
    assert_eq!(kit.read("kit/docs/blank.txt", 100)?, before);
    Ok(())
}
