use std::collections::BTreeMap;
use std::path::Path;

use sift_core::wire::Damaged;
use sift_store::catalog::{Entry, State};
use sift_store::failure::Failure;
use sift_store::hold_changes::HoldChanges;
use sift_store::holds::{NewHold, recounted};
use sift_store::layer_writing::LayerWriting;
use sift_store::manifest::held_name;
use sift_store::totals::PageSum;
use sift_testkit::held::put_holds;
use sift_testkit::memory::{bytes_read, largest_write};
use sift_testkit::pages::unopened;

use crate::layering::{Tested, content};
use crate::page_layers::FOLDER;
use crate::rack::{HeldRows, Rack, described, hold_in_one, row, scan};

fn many(first: u64) -> (Vec<(u64, u64)>, Vec<NewHold>) {
    let numbers = first..first.saturating_add(300);
    (numbers.clone().map(|number| (number, number)).collect(), numbers.map(|number| described(number, &[1])).collect())
}

#[test]
fn a_fold_is_due_from_the_oldest_layer_most_of_whose_files_are_held_no_more() -> Tested {
    let mut rack = Rack::new();
    for first in [0, 300, 600] {
        let (held, documents) = many(first);
        hold_in_one(&mut rack, &held, &documents)?;
    }
    assert_eq!(rack.holds()?.due(), None);
    let gone = |numbers: std::ops::Range<u64>| numbers.map(|number| row(number, State::Gone)).collect::<Vec<Entry>>();
    rack.enter(&HoldChanges::default(), &gone(300..450))?;
    assert_eq!(rack.holds()?.due(), None, "half of a layer is not most of it");
    rack.enter(&HoldChanges::default(), &gone(450..451))?;
    assert_eq!(rack.holds()?.due(), Some(1));
    rack.fold(1)?;
    let standing: Vec<u64> = rack.manifest.holds.iter().map(|held| held.standing).collect();
    assert_eq!((standing, rack.holds()?.due()), (vec![600, 898], None));
    Ok(())
}

#[test]
fn a_fold_of_all_layers_drops_what_was_released_and_a_fold_of_the_newest_keeps_the_release() -> Tested {
    let mut rack = Rack::new();
    hold_in_one(&mut rack, &[(1, 1), (2, 2), (4, 4)], &[described(1, &[1]), described(2, &[2]), described(4, &[4])])?;
    rack.enter(&HoldChanges::default(), &[row(1, State::Gone)])?;
    hold_in_one(&mut rack, &[(3, 3)], &[described(3, &[3])])?;
    rack.fold(1)?;
    let paths = |rows: HeldRows| rows.paths.into_keys().collect::<Vec<String>>();
    assert_eq!(paths(rack.rows()?), [2, 3, 4].map(scan));
    let whole = rack.fold(0)?;
    let mut plain = Rack::new();
    let held = [described(2, &[2]), described(3, &[3]), described(4, &[4])];
    hold_in_one(&mut plain, &[(2, 2), (3, 3), (4, 4)], &held)?;
    let written: Vec<_> = plain.manifest.holds.iter().map(|named| named.layer.imprint).collect();
    assert_eq!(written, [whole.imprint], "a fold of all layers holds the live documents alone");
    Ok(())
}

#[test]
fn a_document_described_anew_is_listed_as_it_was_described_last() -> Tested {
    let mut rack = Rack::new();
    rack.hold(&[(1, 1)], &[described(1, &[1, 2, 3])])?;
    rack.hold(&[], &[described(1, &[4])])?;
    assert_eq!(rack.manifest.listed, PageSum { documents: 1, pages: 1 });
    assert_eq!(rack.holds()?.pages(rack.shelf.io(), &content(1))?, Some(described(1, &[4]).pages));
    rack.fold(0)?;
    assert_eq!(rack.rows()?.documents, BTreeMap::from([(content(1), described(1, &[4]))]));
    Ok(())
}

#[test]
fn a_file_whose_description_was_lost_with_an_older_layer_is_held_no_more() -> Tested {
    let mut rack = Rack::new();
    for number in 1..=3 {
        hold_in_one(&mut rack, &[(number, number)], &[described(number, &[number, 9])])?;
    }
    rack.hold(&[(4, 1), (5, 3)], &[])?;
    let mut left = Vec::new();
    for _ in 0..4 {
        rack.manifest.holds.remove(0);
        recounted(rack.shelf.io(), rack.holds()?)?.note(&mut rack.manifest);
        let standing: Vec<u64> = rack.manifest.holds.iter().map(|held| held.standing).collect();
        left.push((rack.rows()?.paths.into_keys().collect::<Vec<String>>(), rack.manifest.listed.pages, standing));
    }
    let expected = [
        (vec![scan(2), scan(3), scan(5)], 4, vec![2, 2, 1]),
        (vec![scan(3), scan(5)], 2, vec![2, 1]),
        (Vec::new(), 0, vec![0]),
        (Vec::new(), 0, Vec::new()),
    ];
    assert_eq!(left, expected);
    Ok(())
}

#[test]
fn one_held_document_is_found_without_reading_what_the_others_hold() -> Tested {
    let mut rack = Rack::new();
    let numbers = 0..400;
    let documents: Vec<NewHold> =
        numbers.clone().map(|number| NewHold { converted: vec![7; 20_000], ..described(number, &[number]) }).collect();
    rack.hold(&numbers.map(|number| (number, number)).collect::<Vec<_>>(), &documents)?;
    let (holds, faults) = (rack.holds()?, &rack.shelf.files.faults);
    let before = bytes_read(faults);
    assert_eq!(holds.pages(rack.shelf.io(), &content(200))?.map(|pages| pages.listed.len()), Some(1));
    assert_eq!(holds.converted(rack.shelf.io(), &content(200), unopened)?.map(|held| held.len()), Some(20_000));
    let read = bytes_read(faults).saturating_sub(before);
    assert!(read < 160 << 10, "some rows, the filter and one document: {read} bytes");
    assert!(largest_write(faults) <= 64 << 10, "a layer is written in pieces");
    Ok(())
}

#[test]
fn a_path_that_is_not_held_is_told_from_the_filter_without_reading_the_rows() -> Tested {
    let mut rack = Rack::new();
    let (held, documents) = many(0);
    rack.hold(&held, &documents)?;
    let (holds, faults) = (rack.holds()?, &rack.shelf.files.faults);
    assert_eq!(holds.get(rack.shelf.io(), &scan(1_000))?, None);
    let before = faults.reads();
    for number in 1_001..1_201 {
        assert_eq!(holds.get(rack.shelf.io(), &scan(number))?, None);
    }
    let read = faults.reads().saturating_sub(before);
    assert!(read < 20, "the filter lets few of 200 paths by: {read} reads");
    Ok(())
}

#[test]
fn a_layer_that_is_not_the_one_the_manifest_names_is_refused_by_the_name_of_its_file() -> Tested {
    let mut rack = Rack::new();
    rack.hold(&[(1, 1)], &[described(1, &[1])])?;
    let id = rack.manifest.holds.first().map(|held| held.layer.id).ok_or("a layer")?;
    for held in &mut rack.manifest.holds {
        held.layer.imprint.identity ^= 1;
    }
    let mistaken = Failure::Damaged(Path::new(FOLDER).join(held_name(id)));
    assert_eq!(rack.holds().err(), Some(mistaken));
    Ok(())
}

#[test]
fn a_document_that_cannot_be_unpacked_names_the_layer_that_describes_it() -> Tested {
    let mut rack = Rack::new();
    rack.hold(&[(1, 1)], &[described(1, &[1])])?;
    let id = rack.manifest.holds.first().map(|held| held.layer.id).ok_or("a layer")?;
    let refused = rack.holds()?.converted(rack.shelf.io(), &content(1), |_| Err::<(), Damaged>(Damaged));
    assert_eq!(refused, Err(Failure::Damaged(Path::new(FOLDER).join(held_name(id)))));
    Ok(())
}

#[test]
fn a_fold_drops_the_files_whose_description_was_lost_so_that_none_is_due_again() -> Tested {
    let mut rack = Rack::new();
    rack.hold(&[(1, 1)], &[described(1, &[1])])?;
    rack.hold(&[(2, 1), (3, 1), (4, 4), (5, 1)], &[described(4, &[4])])?;
    rack.manifest.holds.remove(0);
    recounted(rack.shelf.io(), rack.holds()?)?.note(&mut rack.manifest);
    assert_eq!(rack.holds()?.due(), Some(0));
    rack.fold(0)?;
    assert_eq!(rack.holds()?.due(), None);
    assert_eq!(rack.rows()?.paths.into_keys().collect::<Vec<String>>(), [scan(4)]);
    Ok(())
}

#[test]
fn a_layer_counts_each_file_and_each_description_that_was_entered() -> Tested {
    let mut rack = Rack::new();
    rack.hold(&[(1, 1), (2, 1)], &[described(1, &[1, 2])])?;
    let (holds, shelf, mut counts) = (rack.holds()?, &rack.shelf, Vec::new());
    put_holds(&shelf.files, Path::new(FOLDER), 9, shelf.deadline, |writer| {
        counts.push(writer.entered());
        holds.fold(shelf.io(), 0, writer)?;
        counts.push(writer.entered());
        Ok(())
    })?;
    assert_eq!(counts, [0, 3]);
    Ok(())
}
