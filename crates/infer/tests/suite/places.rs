use std::path::Path;

use sift_infer::places::{PlaceHeld, first_free};
use sift_infer::work::held::{HeldModel, ModelShelf, ModelShelved};
use sift_store::failure::Failure;

use crate::Tested;
use crate::line_package::lines_bench;
use sift_infer::line_reader::LinesReader;
use sift_testkit::runtime::shared;

fn named(place: &PlaceHeld) -> Option<String> {
    Some(place.folder().file_name()?.to_string_lossy().into_owned())
}

#[test]
fn workers_at_one_folder_at_once_each_hold_a_place_of_their_own_and_one_that_is_let_go_is_taken_again() -> Tested {
    let folder = tempfile::tempdir()?;
    let (first, second) = (first_free(folder.path())?, first_free(folder.path())?);
    assert_eq!([named(&first), named(&second)], [Some("0".to_owned()), Some("1".to_owned())]);
    drop(first);
    assert_eq!(named(&first_free(folder.path())?), Some("0".to_owned()));
    Ok(())
}

#[test]
fn a_folder_whose_places_are_all_held_is_told_as_taken() -> Tested {
    let folder = tempfile::tempdir()?;
    let held = (0..16).map(|_| first_free(folder.path())).collect::<Result<Vec<_>, _>>()?;
    let refused = first_free(folder.path()).err();
    assert!(matches!(&refused, Some(Failure::Owned(path)) if path == folder.path()), "{refused:?}");
    assert_eq!(held.len(), 16);
    Ok(())
}

fn first_named(folder: &Path) -> Result<Option<String>, Failure> {
    first_free(folder).map(|place| named(&place))
}

#[test]
fn a_model_holds_its_place_until_it_is_put_out() -> Tested {
    let (folder, bench) = (tempfile::tempdir()?, lines_bench()?);
    let held = HeldModel::Lines(LinesReader::of(shared()?, &bench.package)?);
    let mut shelf = ModelShelf::default();
    assert!(shelf.put(1, ModelShelved { held, place: Some(first_free(folder.path())?) }));
    assert_eq!(first_named(folder.path())?, Some("1".to_owned()));
    drop(shelf.take(1));
    assert_eq!(first_named(folder.path())?, Some("0".to_owned()));
    Ok(())
}
