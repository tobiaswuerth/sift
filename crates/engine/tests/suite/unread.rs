use std::error::Error;

use sift_engine::call::Wait;
use sift_engine::reply::{Detail, UnreadDocument, UnreadPages};

use crate::rig::{Rig, Tested, status, sync};

const TORN: &str = "---\npages: 5\npages_unread: 2\nunread_cause: the page is torn\n---\n\nSome text.\n";
const SCANNED_AND_TORN: &str =
    "---\npages: 7\npages_without_text: 4\npages_unread: 3\nunread_cause: it is damp\n---\n\nMore text.\n";
const UNEXPLAINED: &str = "---\npages: 1\npages_unread: 6\n---\n";

fn seen(files: &[(&str, &str)]) -> Result<Detail, Box<dyn Error>> {
    let rig = Rig::new()?;
    let folder = rig.folder("notes", files)?;
    rig.add("notes", &folder)?;
    let engine = rig.engine()?;
    sync(&engine, &[], Wait::Words)?;
    let mut detail = status(&engine)?.collections.into_iter().next().ok_or("the collection is shown")?;
    detail.unread.named.sort_by(|one, other| one.path.cmp(&other.path));
    Ok(detail)
}

fn document(path: &str, pages: u64, unread: u64, cause: &str) -> UnreadDocument {
    UnreadDocument { path: path.to_owned(), pages, unread, cause: cause.to_owned() }
}

#[test]
fn a_document_with_pages_that_could_not_be_read_is_named_with_their_number_and_the_cause() -> Tested {
    let detail = seen(&[
        ("torn.md", TORN),
        ("both.md", SCANNED_AND_TORN),
        ("bare.md", UNEXPLAINED),
        ("one.md", "---\npages_unread: 1\n---\n"),
        ("scanned.md", "---\npages: 3\npages_without_text: 3\n---\n"),
        ("zero.md", "---\npages: 3\npages_unread: 0\nunread_cause: none\n---\n\nzero\n"),
        ("plain.md", "amber\n"),
    ])?;
    let named = vec![
        document("bare.md", 6, 6, ""),
        document("both.md", 7, 3, "it is damp"),
        document("one.md", 1, 1, ""),
        document("torn.md", 5, 2, "the page is torn"),
    ];
    assert_eq!(detail.unread, UnreadPages { documents: 4, pages: 12, named, whole: true, fault: None });
    assert_eq!((detail.textless.documents, detail.textless.pages), (2, 7));
    Ok(())
}

#[test]
fn a_collection_whose_pages_were_all_read_names_none() -> Tested {
    let detail = seen(&[("plain.md", "amber\n")])?;
    assert_eq!(detail.unread, UnreadPages { whole: true, ..UnreadPages::default() });
    Ok(())
}
