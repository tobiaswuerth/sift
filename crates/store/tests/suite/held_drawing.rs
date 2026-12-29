use std::collections::BTreeMap;

use sift_store::failure::Failure;
use sift_store::hold_changes::HoldChanges;
use sift_store::holds::{Holds, NewHold, holders, holds_inside, lists, recounted};
use sift_store::manifest::Layered;
use sift_store::pages::{PageNeeds, readings_of};
use sift_store::readings::ReadingStep;
use sift_store::totals::PageSum;
use sift_testkit::held::{held_path, pages_drawn, to_draw};
use sift_testkit::memory::bytes_read;
use sift_testkit::pages::{PageRows, asked, read_step};

use crate::layering::{Tested, content};
use crate::picture_readings::folded_with;
use crate::rack::{Rack, described, draw, entered, hold_in_one, paths_held, picture, row, scan};

const CONVERTED: usize = 20_000;

fn converted(version: u64, pictures: &[u64]) -> NewHold {
    NewHold { converted: vec![7; CONVERTED], ..described(version, pictures) }
}

fn drawn_later(rack: &mut Rack, version: u64, pictures: &[u64]) -> Tested {
    hold_in_one(rack, &[(version, version)], &[to_draw(converted(version, pictures))])?;
    draw(rack, &described(version, pictures))?;
    Ok(())
}

#[test]
fn a_document_is_held_before_its_pages_are_drawn_and_lists_its_pictures_in_a_row_of_its_own_later() -> Tested {
    let mut rack = Rack::new();
    let held = to_draw(converted(1, &[1, 2]));
    hold_in_one(&mut rack, &[(1, 1)], std::slice::from_ref(&held))?;
    let counted = PageSum { documents: 1, pages: 2 };
    assert_eq!((rack.manifest.listed, rack.rows()?.documents), (counted, BTreeMap::from([(content(1), held)])));
    assert!(!lists(rack.shelf.io(), &rack.holds()?, &picture(1))?, "no picture is known yet");
    let whole = rack.manifest.holds.first().map(|layer| layer.layer.imprint.length);
    draw(&mut rack, &described(1, &[1, 2]))?;
    let own = rack.manifest.holds.last().map(|layer| layer.layer.imprint.length);
    assert!(own.zip(whole).is_some_and(|(own, whole)| own * 4 < whole), "{own:?} beside {whole:?} bytes");
    assert_eq!((rack.manifest.listed, rack.manifest.holds.len()), (counted, 2));
    assert_eq!(rack.rows()?.documents, BTreeMap::from([(content(1), converted(1, &[1, 2]))]));
    assert!(lists(rack.shelf.io(), &rack.holds()?, &picture(1))?);
    Ok(())
}

#[test]
fn a_fold_of_the_newer_layers_leaves_what_was_converted_where_it_lies() -> Tested {
    let mut rack = Rack::new();
    drawn_later(&mut rack, 1, &[1])?;
    drawn_later(&mut rack, 2, &[2])?;
    let before = bytes_read(&rack.shelf.files.faults);
    rack.fold(3)?;
    assert!(bytes_read(&rack.shelf.files.faults) - before < wide(CONVERTED), "the fold reads no converted text");
    let expected = BTreeMap::from([1, 2].map(|version| (content(version), converted(version, &[version]))));
    assert_eq!((rack.manifest.holds.len(), rack.rows()?.documents), (4, expected.clone()));
    rack.fold(1)?;
    assert_eq!((rack.manifest.holds.len(), rack.rows()?.documents), (2, expected.clone()));
    rack.fold(0)?;
    assert_eq!((rack.manifest.holds.len(), rack.rows()?.documents), (1, expected));
    Ok(())
}

fn wide(bytes: usize) -> u64 {
    u64::try_from(bytes).unwrap_or(u64::MAX)
}

#[test]
fn a_document_whose_converted_text_was_lost_with_its_layer_is_held_no_more() -> Tested {
    let mut rack = Rack::new();
    drawn_later(&mut rack, 1, &[1])?;
    rack.hold(&[(3, 1)], &[])?;
    rack.manifest.holds.remove(0);
    assert_eq!((rack.rows()?.paths.len(), rack.holds()?.pages(rack.shelf.io(), &content(1))?), (0, None));
    Ok(())
}

#[test]
fn a_layer_that_was_written_before_is_named_as_it_is_and_counts_the_documents_that_are_held() -> Tested {
    let mut rack = Rack::new();
    let one = rack.write(&[to_draw(described(1, &[1])), described(3, &[4, 5])])?;
    let two = rack.write(&[described(2, &[2, 3])])?;
    let mut held = paths_held(&[(1, 1), (4, 1)]);
    held.adopt(one.clone());
    held.adopt(two);
    rack.enter(&held, &[])?;
    let named: Vec<_> = rack.manifest.holds.iter().map(|named| named.standing).collect();
    assert_eq!(rack.manifest.holds.first().map(|only| only.layer), Some(one.layer));
    assert_eq!(named, [1, 2], "nobody holds the second and the third, and the second layer is not named");
    assert_eq!(rack.manifest.listed, PageSum { documents: 2, pages: 1 });
    assert_eq!(rack.rows()?.documents.len(), 1);
    let recounted = {
        let mut walked = rack.manifest.clone();
        recounted(rack.shelf.io(), rack.holds()?)?.note(&mut walked);
        walked
    };
    assert_eq!(recounted, rack.manifest);
    Ok(())
}

#[test]
fn the_holders_of_a_document_are_the_files_that_hold_it_now_and_those_inside_a_file_are_found_by_it() -> Tested {
    let mut rack = Rack::new();
    rack.hold(&[(1, 1), (2, 1), (3, 2)], &[described(1, &[1]), described(2, &[2])])?;
    rack.hold(&[(2, 2), (4, 1)], &[])?;
    let mut inside = HoldChanges::default();
    for path in ["a.eml#one.pdf", "a.eml.old#two.pdf"] {
        inside.hold_path(held_path(path, content(1)));
    }
    rack.enter(&inside, &[])?;
    let (holds, io) = (rack.holds()?, rack.shelf.io());
    let paths = |version| holders(io, &holds, &content(version));
    let named: Vec<String> = paths(1)?.into_iter().map(|held| held.path).collect();
    assert_eq!(named, ["a.eml#one.pdf".to_owned(), "a.eml.old#two.pdf".to_owned(), scan(1), scan(4)]);
    assert_eq!(paths(2)?, [held_path(&scan(2), content(2)), held_path(&scan(3), content(2))]);
    let found = |file: &str, wanted: &str| holds_inside(io, &holds, file, &mut |path| path == wanted);
    assert_eq!((found("a.eml", "a.eml#one.pdf")?, found("a.eml", "a.eml#three.pdf")?), (true, false));
    assert_eq!((found("a", "a.eml#one.pdf")?, found("b.eml", "b.eml#one.pdf")?), (false, false));
    Ok(())
}

#[test]
fn a_document_that_enters_now_lets_the_holds_of_its_rows_go_though_a_row_only_repeats_what_is_known() -> Tested {
    let mut rack = Rack::new();
    let repeated = || [row(1, entered(sift_store::catalog::Stamp::UNSETTLED, content(1)))];
    rack.enter(&HoldChanges::default(), &repeated())?;
    rack.hold(&[(1, 1)], &[described(1, &[1])])?;
    rack.enter(&HoldChanges::default(), &repeated())?;
    assert_eq!(rack.rows()?.paths.len(), 1, "the row repeats a version and nothing entered");
    rack.whole = [content(1)].into();
    rack.enter(&HoldChanges::default(), &repeated())?;
    assert_eq!(rack.rows()?.paths.len(), 0);
    Ok(())
}

fn kept_beside(rack: &Rack, named: Layered, holds: &Holds, id: u64) -> Result<Vec<u64>, Failure> {
    let (shelf, io) = (&rack.shelf, rack.shelf.io());
    let mut needs = PageNeeds { carried: &mut |_| Ok(false), holds };
    let folded = folded_with(shelf, &shelf.open(&[named])?, 0, id, &mut needs)?;
    let left = shelf.open(&[folded])?;
    let stands = |number: &u64| readings_of(&left, io, &asked(picture(*number))).is_ok_and(|one| one.len() == 1);
    Ok([1, 2].into_iter().filter(stands).collect())
}

#[test]
fn a_fold_drops_no_reading_while_a_held_document_does_not_know_its_pictures_yet() -> Tested {
    let (mut rack, mut read) = (Rack::new(), PageRows::default());
    for number in [1, 2] {
        read.read(read_step(asked(picture(number)), ReadingStep::Outline, b"read"));
    }
    let pages = rack.shelf.put(50, &read)?;
    rack.hold(&[(1, 1)], &[to_draw(described(1, &[2]))])?;
    assert_eq!(kept_beside(&rack, pages, &rack.holds()?, 51)?, [1, 2], "any picture may be one of its pages");
    draw(&mut rack, &described(1, &[2]))?;
    assert_eq!(kept_beside(&rack, pages, &rack.holds()?, 52)?, [2]);
    assert_eq!(kept_beside(&rack, pages, &Holds::default(), 53)?, Vec::<u64>::new());
    Ok(())
}

fn drawn_in_part(version: u64, pictures: &[u64], known: &[usize]) -> NewHold {
    let mut held = described(version, pictures);
    for (place, listed) in held.pages.listed.iter_mut().enumerate() {
        listed.drawn = listed.drawn.take().filter(|_| known.contains(&place));
    }
    held
}

#[test]
fn pages_are_listed_as_they_are_drawn_and_each_step_writes_only_its_own() -> Tested {
    let mut rack = Rack::new();
    let pictures: Vec<u64> = (1..=2_000).collect();
    hold_in_one(&mut rack, &[(1, 1)], &[to_draw(described(1, &pictures))])?;
    draw(&mut rack, &drawn_in_part(1, &pictures, &[4]))?;
    draw(&mut rack, &drawn_in_part(1, &pictures, &[0, 7]))?;
    let bytes: Vec<u64> = rack.manifest.holds.iter().map(|layer| layer.layer.imprint.length).collect();
    assert!(matches!(bytes.as_slice(), [whole, one, two] if one * 20 < *whole && two * 20 < *whole), "{bytes:?}");
    let expected = drawn_in_part(1, &pictures, &[0, 4, 7]);
    for from in [2, 1, 0] {
        let holds = rack.holds()?;
        assert_eq!(holds.pages(rack.shelf.io(), &content(1))?, Some(expected.pages.clone()), "folded from {from}");
        let listed = [1, 5, 8, 2].map(|shown| lists(rack.shelf.io(), &holds, &picture(shown)));
        assert_eq!(listed, [Ok(true), Ok(true), Ok(true), Ok(false)]);
        assert_eq!(rack.manifest.listed, PageSum { documents: 1, pages: 2_000 });
        rack.fold(from)?;
    }
    Ok(())
}

#[test]
fn a_page_drawn_by_an_older_drawing_is_to_be_drawn_again_once_one_is_drawn_by_the_newer() -> Tested {
    let mut rack = Rack::new();
    rack.hold(&[(1, 1)], &[described(1, &[1, 2])])?;
    let mut newer = drawn_in_part(1, &[1, 3], &[1]);
    let drawn = newer.pages.drawn.as_mut().ok_or("a drawing")?;
    drawn.drawing += 1;
    draw(&mut rack, &newer)?;
    for folded in [false, true] {
        let holds = rack.holds()?;
        assert_eq!(holds.pages(rack.shelf.io(), &content(1))?, Some(newer.pages.clone()), "folded: {folded}");
        let listed = [1, 2, 3].map(|shown| lists(rack.shelf.io(), &holds, &picture(shown)));
        assert_eq!(listed, [Ok(false), Ok(false), Ok(true)], "folded: {folded}");
        rack.fold(0)?;
    }
    Ok(())
}

#[test]
fn a_count_that_fell_behind_heals_with_the_fold_it_brings_about() -> Tested {
    let mut rack = Rack::new();
    hold_in_one(&mut rack, &[(1, 1), (2, 2)], &[described(1, &[1]), described(2, &[2])])?;
    let sound = rack.manifest.holds.first().map(|held| held.standing);
    rack.manifest.holds.iter_mut().for_each(|held| held.standing = 0);
    assert_eq!(rack.holds()?.due(), Some(0));
    rack.fold(0)?;
    assert_eq!((rack.holds()?.due(), rack.manifest.holds.first().map(|held| held.standing)), (None, sound));
    Ok(())
}

#[test]
fn of_two_steps_of_one_turn_that_draw_otherwise_only_the_pages_of_the_later_are_listed() -> Tested {
    let mut rack = Rack::new();
    hold_in_one(&mut rack, &[(1, 1)], &[to_draw(converted(1, &[1, 2]))])?;
    let mut newer = drawn_in_part(1, &[1, 3], &[1]);
    newer.pages.drawn.as_mut().ok_or("a drawing")?.drawing += 1;
    let mut changes = HoldChanges::default();
    let steps = [drawn_in_part(1, &[1, 2], &[0]), newer.clone()];
    steps.iter().filter_map(pages_drawn).for_each(|step| changes.draw(step));
    rack.enter(&changes, &[])?;
    let holds = rack.holds()?;
    assert_eq!(holds.pages(rack.shelf.io(), &content(1))?, Some(newer.pages));
    assert!(!lists(rack.shelf.io(), &holds, &picture(1))?, "the page of the older drawing is drawn again");
    Ok(())
}
