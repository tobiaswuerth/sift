use sift_testkit::kit::Kit;

use crate::support::{put, rows, segments, sized, tag};

type Tested = Result<(), Box<dyn std::error::Error>>;

#[test]
fn a_content_removed_and_restored_while_its_row_lies_in_a_segment_is_served_from_that_row() -> Tested {
    let kit = Kit::new()?;
    put(&kit, 0, 8);
    sized(&kit, 8)?;
    assert_eq!((segments(&kit), rows(&kit)), (1, 8));
    kit.tree.remove("docs/d003.txt");
    sized(&kit, 8)?;
    assert_eq!(kit.found(&tag(3))?, Vec::<String>::new());
    assert_eq!(kit.collection.snapshot().manifest().documents, 7);
    kit.tree.put("docs/again.txt", &format!("ferry {} cargo", tag(3)));
    let report = sized(&kit, 8)?;
    assert_eq!((report.added, report.passages), (1, 0));
    assert_eq!(kit.found(&tag(3))?, ["kit/docs/again.txt:1-1"]);
    assert_eq!(kit.collection.snapshot().manifest().documents, 8);
    assert_eq!((segments(&kit), rows(&kit)), (1, 8));
    Ok(())
}
