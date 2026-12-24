use std::sync::Arc;
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_encode::Encoder;
use sift_sync::merge::{Fold, Limits, due, merges};
use sift_testkit::encoder::{Fake, Manner};
use sift_testkit::kit::Kit;
use sift_testkit::meaning::{encode, meant};

use crate::rig::Rig;
use crate::support::{put, rows, segments, sized, tag, vectors, without_room};

type Tested = Result<(), Box<dyn std::error::Error>>;

const EVERY: Duration = Duration::from_secs(60);

fn encoder() -> Arc<dyn Encoder> {
    Arc::new(Fake::with("model", Manner::aliased(&[["boat", "ferry"]])))
}

#[test]
fn eight_segments_of_one_size_become_one_in_the_sync_and_search_finds_every_document() -> Tested {
    let kit = Kit::new()?;
    put(&kit, 0, 24);
    kit.sync()?;
    assert_eq!((segments(&kit), rows(&kit)), (1, 24));
    assert_eq!(kit.search("ferry", 100_000)?.hits.len(), 24);
    assert_eq!(merges(&kit.collection)?, 0);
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
    put(&kit, 0, 21);
    kit.sync()?;
    encode(&kit, &encoder, EVERY)?;
    put(&kit, 21, 3);
    kit.sync()?;
    let crowded = without_room(&kit)?;
    encode(&crowded, &encoder, EVERY)?;
    let kit = kit.again(&Arc::new(crowded.files.faults.restarted()))?;
    assert_eq!((segments(&kit), vectors(&kit)), (8, 24));
    let before = meant(&kit, "boat", 100_000, Some(&encoder))?;
    assert_eq!(before.hits.len(), 24);
    assert_eq!(merges(&kit.collection)?, 1);
    assert_eq!((segments(&kit), vectors(&kit), rows(&kit)), (1, 24, 24));
    let after = meant(&kit, "boat", 100_000, Some(&encoder))?;
    assert_eq!(after.hits, before.hits);
    assert_eq!(after.partial, None);
    Ok(())
}

#[test]
fn eight_unencoded_segments_merge_in_the_sync_without_vectors_and_can_be_encoded_afterwards() -> Tested {
    let kit = Kit::new()?;
    put(&kit, 0, 24);
    kit.sync()?;
    assert_eq!(merges(&kit.collection)?, 0);
    assert_eq!((segments(&kit), vectors(&kit)), (1, 0));
    let encoder = encoder();
    encode(&kit, &encoder, EVERY)?;
    assert_eq!(vectors(&kit), 24);
    assert_eq!(meant(&kit, "boat", 100_000, Some(&encoder))?.hits.len(), 24);
    Ok(())
}

#[test]
fn a_store_encoded_only_in_part_merges_in_the_next_sync_without_losing_a_vector() -> Tested {
    let kit = Kit::new()?;
    let filler = "word ".repeat(60);
    for number in 0..400 {
        kit.tree.put(&format!("docs/d{number:03}.txt"), &format!("ferry {} cargo {filler}", tag(number)));
    }
    kit.sync()?;
    let failing: Arc<dyn Encoder> =
        Arc::new(Fake::with("model", Manner { failing_from: Some(1), ..Manner::default() }));
    let report = encode(&kit, &failing, EVERY)?;
    assert_eq!(report.meaning.as_deref(), Some("the fake encoder was told to fail, at call 1"));
    let held = vectors(&kit);
    assert!(held > 0 && held < 400, "{held}");
    let before = segments(&kit);
    put(&kit, 400, 400);
    kit.sync()?;
    assert!(segments(&kit) < before.saturating_add(130), "the new segments are merged");
    assert_eq!((vectors(&kit), rows(&kit)), (held, 800));
    let working: Arc<dyn Encoder> = Arc::new(Fake::new("model"));
    encode(&kit, &working, EVERY)?;
    assert_eq!(vectors(&kit), 800);
    Ok(())
}

#[test]
fn a_segment_with_more_than_a_fifth_of_its_rows_deleted_is_rewritten_alone_by_the_sync() -> Tested {
    let kit = Kit::new()?;
    put(&kit, 0, 10);
    sized(&kit, 10)?;
    assert_eq!(segments(&kit), 1);
    kit.tree.remove("docs/d000.txt");
    kit.tree.remove("docs/d001.txt");
    sized(&kit, 10)?;
    assert_eq!((rows(&kit), merges(&kit.collection)?), (10, 0), "two of ten is exactly a fifth");
    kit.tree.remove("docs/d002.txt");
    sized(&kit, 10)?;
    assert_eq!((segments(&kit), rows(&kit)), (1, 7));
    assert_eq!(merges(&kit.collection)?, 0);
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
    assert_eq!((rows(&kit), segments(&kit)), (0, 0));
    assert_eq!(kit.search("ferry", 100)?.hits.len(), 0);
    assert_eq!(kit.collection.snapshot().manifest().documents, 0);
    kit.collection.files().sweep()?;
    let left: Vec<String> =
        kit.files.faults.paths().iter().map(|path| path.to_string_lossy().replace('\\', "/")).collect();
    assert_eq!(left.iter().filter(|path| path.contains("/seg/")).count(), 0, "{left:?}");
    Ok(())
}

#[test]
fn a_document_without_passages_is_still_read_after_its_segment_is_merged() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("docs/blank.txt", "   \n");
    put(&kit, 0, 2);
    kit.sync()?;
    assert_eq!(segments(&kit), 1);
    let told = |from: &Kit| from.read("kit/docs/blank.txt", 100).err().map(|refusal| refusal.to_string());
    let empty = Some("`kit/docs/blank.txt` is empty: it holds no text to read".to_owned());
    assert_eq!(told(&kit), empty);
    put(&kit, 2, 21);
    kit.sync()?;
    assert_eq!(segments(&kit), 1);
    assert_eq!(told(&kit), empty);
    Ok(())
}

fn blank(number: usize) -> String {
    format!("{}\n", " ".repeat(number.saturating_add(1)))
}

#[test]
fn eight_segments_of_blank_documents_merge_and_keep_their_text() -> Tested {
    let rig = Rig::new()?;
    for number in 0..8 {
        rig.tree.put(&format!("docs/b{number}.txt"), &blank(number));
        rig.sync(1)?;
    }
    let snapshot = rig.collection.snapshot();
    assert_eq!((snapshot.parts().len(), snapshot.manifest().documents), (1, 8));
    for number in 0..8 {
        let content = ContentHash::of(blank(number).as_bytes());
        assert_eq!(snapshot.places(rig.collection.working(), &content)?.len(), 1, "document {number}");
    }
    Ok(())
}

#[test]
fn a_merge_gives_back_the_texts_without_a_passage_that_no_document_holds_any_more() -> Tested {
    let rig = Rig::new()?;
    for number in 0..7 {
        rig.tree.put(&format!("docs/b{number}.txt"), &blank(number));
        rig.sync(1)?;
    }
    for number in 0..6 {
        rig.tree.remove(&format!("docs/b{number}.txt"));
    }
    rig.tree.put("docs/b7.txt", &blank(7));
    let report = rig.sync(1)?;
    assert_eq!((report.added, report.removed), (1, 6));
    let snapshot = rig.collection.snapshot();
    let held: Vec<u32> = snapshot.parts().iter().map(|part| part.opened.texts.hashes().count()).collect();
    assert_eq!(held, [2]);
    Ok(())
}

#[test]
fn a_merge_does_not_open_segments_at_the_row_limit() -> Tested {
    let rig = Rig::new()?;
    let texts: Vec<String> = (0..4).map(|number| format!("ferry {number}")).collect();
    for _ in 0..8 {
        rig.craft(&texts)?;
    }
    assert_eq!(Limits::default().rows, 1 << 24);
    let snapshot = rig.collection.snapshot();
    let exact = Limits { rows: 4, ..Limits::default() };
    assert_eq!(due(&snapshot, &|_| false, exact), None);
    let over = Limits { rows: 5, ..Limits::default() };
    let fold = due(&snapshot, &|_| false, over);
    assert_eq!(fold.map(|fold| fold.segments().len()), Some(8));
    Ok(())
}

#[test]
fn a_merge_takes_the_smallest_segments_of_the_class_that_costs_least() -> Tested {
    let rig = Rig::new()?;
    for rows in [60, 59, 7, 5, 4, 3, 2] {
        let texts: Vec<String> = (0..rows).map(|number| format!("ferry {number}")).collect();
        rig.craft(&texts)?;
    }
    let snapshot = rig.collection.snapshot();
    let ids: Vec<u64> = snapshot.manifest().segments.iter().map(|segment| segment.id).collect();
    let [_, _, _, five, four, three, two] = ids.as_slice() else { return Err("seven segments".into()) };
    let pairs = Limits { fan: 2, ..Limits::default() };
    assert_eq!(due(&snapshot, &|_| false, pairs), Some(Fold::Merge(vec![*two, *three])));
    let smallest_taken = |id: u64| id == *two || id == *three;
    assert_eq!(due(&snapshot, &smallest_taken, pairs), Some(Fold::Merge(vec![*four, *five])));
    assert_eq!(due(&snapshot, &|_| false, Limits::default()), None);
    Ok(())
}
