use std::time::Duration;

use sift_core::time::Deadline;
use sift_testkit::kit::Kit;

type Tested = Result<(), Box<dyn std::error::Error>>;

fn copies(count: usize) -> Result<Kit, Box<dyn std::error::Error>> {
    let kit = Kit::new()?;
    for number in 0..count {
        kit.tree.put(&format!("copies/c{number:02}.txt"), "the lighthouse keeper logs a storm");
    }
    kit.sync()?;
    Ok(kit)
}

#[test]
fn a_hit_names_the_first_path_and_at_most_ten_copies_in_path_order() -> Tested {
    let kit = copies(25)?;
    let answer = kit.search("lighthouse", 100_000)?;
    assert_eq!(answer.hits.len(), 1);
    let hit = answer.hits.first().ok_or("a hit")?;
    assert_eq!(hit.at, "kit/copies/c00.txt:1-1");
    let expected: Vec<String> = (1..=10).map(|number| format!("kit/copies/c{number:02}.txt")).collect();
    assert_eq!(hit.copies, expected);
    Ok(())
}

#[test]
fn ten_copies_beside_the_first_are_all_named_and_one_more_is_not() -> Tested {
    let eleven = copies(11)?.search("lighthouse", 100_000)?;
    assert_eq!(eleven.hits.first().map(|hit| hit.copies.len()), Some(10));
    let ten = copies(10)?.search("lighthouse", 100_000)?;
    assert_eq!(ten.hits.first().map(|hit| hit.copies.len()), Some(9));
    let twelve = copies(12)?.search("lighthouse", 100_000)?;
    assert_eq!(twelve.hits.first().map(|hit| hit.copies.len()), Some(10));
    Ok(())
}

#[test]
fn deleted_copies_are_not_named_and_the_first_live_path_leads() -> Tested {
    let kit = copies(14)?;
    kit.tree.remove("copies/c00.txt");
    kit.tree.remove("copies/c03.txt");
    kit.sync()?;
    let answer = kit.search("lighthouse", 100_000)?;
    let hit = answer.hits.first().ok_or("a hit")?;
    assert_eq!(hit.at, "kit/copies/c01.txt:1-1");
    let expected: Vec<String> =
        [2, 4, 5, 6, 7, 8, 9, 10, 11, 12].iter().map(|number| format!("kit/copies/c{number:02}.txt")).collect();
    assert_eq!(hit.copies, expected);
    Ok(())
}

fn io(kit: &Kit) -> sift_store::files::Io<'_> {
    kit.collection.io(Deadline::within(kit.clock.as_ref(), Duration::from_secs(30)))
}

#[test]
fn holders_returns_at_most_the_asked_number_of_live_paths_in_path_order() -> Tested {
    let kit = copies(9)?;
    kit.tree.remove("copies/c00.txt");
    kit.sync()?;
    let snapshot = kit.collection.snapshot();
    let entry = snapshot.catalog().get(io(&kit), "copies/c05.txt")?.ok_or("the entry")?;
    let content = entry.state.content().ok_or("the content")?;
    assert_eq!(
        snapshot.catalog().holders(io(&kit), content, 3)?,
        ["copies/c01.txt", "copies/c02.txt", "copies/c03.txt"]
    );
    assert_eq!(snapshot.catalog().holders(io(&kit), content, 100)?.len(), 8);
    assert_eq!(snapshot.catalog().holders(io(&kit), content, 0)?, Vec::<String>::new());
    Ok(())
}

#[test]
fn an_answer_with_copies_stays_within_its_size() -> Tested {
    let kit = Kit::new()?;
    for number in 0..11 {
        kit.tree.put(&format!("a-rather-long-folder-name-for-copies/copy-number-{number:02}.txt"), "obsidian shard");
    }
    kit.tree.put("other.txt", "obsidian flake");
    kit.sync()?;
    for size in [60, 200, 400, 800] {
        let answer = kit.search("obsidian", size)?;
        let hits: usize = answer
            .hits
            .iter()
            .map(|hit| {
                hit.at.len() + hit.under.len() + hit.text.len() + hit.copies.iter().map(String::len).sum::<usize>()
            })
            .sum();
        let pointers: usize = answer.left_out.iter().map(String::len).sum();
        assert!(hits + pointers <= size, "size {size}: {hits} + {pointers}");
    }
    Ok(())
}
