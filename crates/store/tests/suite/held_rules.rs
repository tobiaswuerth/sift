use std::collections::{BTreeMap, HashSet};

use sift_core::page::{PageToRead, ReadingCause};
use sift_store::catalog::{Catalog, Entry, Stamp, State};
use sift_store::failure::Failure;
use sift_store::hold_changes::{HoldChanges, HoldsBefore, RowsEntering};
use sift_store::holds::{DrawnAs, HeldPages, HeldPath, ListedPage, NewHold, taken_from};
use sift_store::totals::PageSum;
use sift_testkit::held::{HELD_AT, drawn_pages, held_path};

use crate::layering::{Tested, content};
use crate::rack::{HeldRows, Rack, described, entered, failed, hold_in_one, row, scan};

fn held_after(rows: &[Entry], held: &[(u64, u64)], documents: &[NewHold]) -> Result<Vec<HeldPath>, Failure> {
    let mut rack = Rack::new();
    rack.enter(&HoldChanges::default(), &[row(1, entered(HELD_AT, content(1)))])?;
    rack.hold(&[(1, 2)], &[described(2, &[1])])?;
    rack.enter_with(held, documents, rows)?;
    Ok(rack.rows()?.paths.into_values().collect())
}

#[test]
fn a_row_of_the_catalog_that_settles_a_file_ends_its_hold_whatever_the_row_says() -> Tested {
    let another = Stamp { size: 5, changed: 5 };
    for state in [
        entered(HELD_AT, content(2)),
        entered(another, content(3)),
        entered(HELD_AT, content(1)),
        entered(Stamp::UNSETTLED, content(2)),
        entered(Stamp::UNSETTLED, content(3)),
        State::Gone,
        failed(),
    ] {
        assert_eq!(held_after(&[row(1, state.clone())], &[], &[])?, [], "{state:?}");
    }
    Ok(())
}

#[test]
fn a_row_that_only_repeats_the_older_version_ends_no_hold() -> Tested {
    let repeated = row(1, entered(Stamp::UNSETTLED, content(1)));
    assert_eq!(held_after(&[repeated], &[], &[])?, [held_path(&scan(1), content(2))]);
    Ok(())
}

#[test]
fn a_new_file_that_failed_while_it_changed_is_held_no_more() -> Tested {
    let mut rack = Rack::new();
    rack.hold(&[(1, 2)], &[described(2, &[1])])?;
    rack.enter(&HoldChanges::default(), &[row(1, failed().stamped(Stamp::UNSETTLED))])?;
    assert_eq!(rack.rows()?, HeldRows::default(), "a failure repeats no version");
    Ok(())
}

#[test]
fn a_version_that_is_held_in_the_manifest_that_enters_another_one_stays_held() -> Tested {
    let (newer, enters) = (described(4, &[2]), row(1, entered(HELD_AT, content(2))));
    let kept = held_after(std::slice::from_ref(&enters), &[(1, 4)], std::slice::from_ref(&newer))?;
    assert_eq!(kept, [held_path(&scan(1), content(4))]);
    assert_eq!(held_after(&[enters], &[(1, 2)], &[])?, [], "the version that enters is not held");
    for state in [State::Gone, failed()] {
        assert_eq!(held_after(&[row(1, state)], &[(1, 4)], std::slice::from_ref(&newer))?, []);
    }
    Ok(())
}

#[test]
fn two_files_of_the_same_bytes_are_both_held_and_their_pages_and_blocks_are_kept_once() -> Tested {
    let mut rack = Rack::new();
    rack.hold(&[(1, 5)], &[described(5, &[1, 2, 2])])?;
    let one = rack.shelf.files.faults.paths().len();
    rack.hold(&[(2, 5)], &[])?;
    assert_eq!(rack.manifest.listed, PageSum { documents: 2, pages: 3 });
    assert_eq!(rack.shelf.files.faults.paths().len(), one + 2, "one more layer of each kind");
    let held = rack.rows()?;
    assert_eq!(held.paths.keys().cloned().collect::<Vec<_>>(), [scan(1), scan(2)]);
    assert_eq!(held.documents, BTreeMap::from([(content(5), described(5, &[1, 2, 2]))]));
    rack.enter(&HoldChanges::default(), &[row(1, entered(HELD_AT, content(5)))])?;
    assert_eq!(rack.manifest.listed, PageSum { documents: 1, pages: 3 });
    assert_eq!(rack.rows()?.documents.len(), 1, "the second file still waits for its pages");
    rack.enter(&HoldChanges::default(), &[row(2, entered(HELD_AT, content(5)))])?;
    assert_eq!((rack.manifest.listed, rack.rows()?), (PageSum::default(), HeldRows::default()));
    Ok(())
}

#[test]
fn a_file_is_not_held_without_what_was_read_of_it() -> Tested {
    let mut rack = Rack::new();
    let reason = "is held without what was read of it: sync again".to_owned();
    let refused = Failure::Refused { path: scan(1).into(), reason };
    assert_eq!(rack.hold(&[(1, 5)], &[]), Err(refused.clone()));
    rack.hold(&[(2, 5)], &[described(5, &[1])])?;
    rack.enter(&HoldChanges::default(), &[row(2, State::Gone)])?;
    assert_eq!(rack.hold(&[(1, 5)], &[]), Err(refused), "what nobody holds any more is no description");
    Ok(())
}

#[test]
fn a_hold_is_given_with_its_pages_and_one_that_is_not_there_is_refused() -> Tested {
    let mut rack = Rack::new();
    rack.hold(&[(1, 5)], &[described(5, &[1, 2])])?;
    let (io, holds) = (rack.shelf.io(), rack.holds()?);
    let (taken, held) = (taken_from(io, &holds, &content(5))?, described(5, &[1, 2]));
    assert_eq!((taken.document, taken.pages), (held.document, held.pages));
    let reason = "is held without what was read of it: sync again".to_owned();
    let refused = Failure::Refused { path: content(6).to_string().into(), reason };
    assert_eq!(taken_from(io, &holds, &content(6)).err(), Some(refused));
    Ok(())
}

#[test]
fn a_document_that_nobody_holds_is_not_written() -> Tested {
    let mut rack = Rack::new();
    rack.enter_with(&[], &[described(1, &[1])], &[row(4, State::Gone)])?;
    assert_eq!((rack.manifest.holds.len(), rack.manifest.listed), (0, PageSum::default()));
    Ok(())
}

#[test]
fn a_document_none_of_whose_pages_could_be_drawn_is_held_with_its_pages() -> Tested {
    let mut rack = Rack::new();
    let drawn = DrawnAs::Nothing { reason: "ended the convert worker".to_owned() };
    let page = ListedPage { page: PageToRead::whole(1, ReadingCause::Unseen), drawn: Some(drawn) };
    let held = NewHold { pages: drawn_pages(vec![page]), ..described(1, &[1]) };
    rack.hold(&[(1, 1)], std::slice::from_ref(&held))?;
    assert_eq!(rack.manifest.listed, PageSum { documents: 1, pages: 1 });
    assert_eq!(rack.rows()?.documents, BTreeMap::from([(content(1), held)]));
    Ok(())
}

#[test]
fn once_no_document_is_held_the_manifest_names_no_layer_of_them() -> Tested {
    let mut rack = Rack::new();
    hold_in_one(&mut rack, &[(1, 1), (2, 2)], &[described(1, &[1]), described(2, &[2])])?;
    rack.enter(&HoldChanges::default(), &[row(1, State::Gone)])?;
    assert_eq!(rack.manifest.holds.len(), 2);
    rack.enter(&HoldChanges::default(), &[row(2, entered(HELD_AT, content(2)))])?;
    assert_eq!((rack.manifest.holds.as_slice(), rack.manifest.listed), (&[][..], PageSum::default()));
    Ok(())
}

#[test]
fn pages_that_do_not_ascend_are_refused_as_they_are_written() {
    for pages in [[2, 1], [1, 1]] {
        let to_read = pages.map(|page| PageToRead::whole(page, ReadingCause::Unseen)).to_vec();
        let held = NewHold { pages: HeldPages::to_draw(to_read), ..described(1, &[]) };
        let refused = Rack::new().hold(&[(1, 1)], &[held]);
        assert!(matches!(&refused, Err(Failure::Refused { reason, .. }) if reason.contains("order")), "{refused:?}");
    }
}

#[test]
fn rows_of_files_that_nobody_holds_give_the_held_documents_nothing_to_write() -> Tested {
    let mut rack = Rack::new();
    rack.hold(&[(1, 1)], &[described(1, &[1])])?;
    let (holds, none) = (rack.holds()?, HoldChanges::default());
    let before = HoldsBefore { io: rack.shelf.io(), catalog: &Catalog::default(), holds: &holds };
    let idle = |rows: &[Entry]| {
        Ok::<bool, Failure>(none.beside(&before, RowsEntering { rows, contents: &HashSet::new() })?.is_empty())
    };
    let told = (idle(&[])?, idle(&[row(2, State::Gone), row(3, entered(HELD_AT, content(1)))])?);
    assert_eq!((told, idle(&[row(1, State::Gone)])?), ((true, true), false));
    Ok(())
}
