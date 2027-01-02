use std::path::{Path, PathBuf};

use sift_infer::places::{PlaceHeld, first_free};
use sift_infer::work::held::{HeldModel, ModelShelf, ModelShelved};
use sift_store::failure::Failure;

use crate::Tested;
use crate::line_package::lines_bench;
use sift_infer::line_reader::LinesReader;
use sift_testkit::runtime::shared;

fn asked(folder: &Path) -> PathBuf {
    folder.join("0")
}

fn named(place: &PlaceHeld) -> Option<String> {
    Some(place.folder().file_name()?.to_string_lossy().into_owned())
}

#[test]
fn workers_at_one_folder_at_once_each_hold_a_place_of_their_own_and_one_that_is_let_go_is_taken_again() -> Tested {
    let folder = tempfile::tempdir()?;
    let (first, second) = (first_free(&asked(folder.path()))?, first_free(&asked(folder.path()))?);
    assert_eq!([named(&first), named(&second)], [Some("0".to_owned()), Some("1".to_owned())]);
    drop(first);
    assert_eq!(named(&first_free(&asked(folder.path()))?), Some("0".to_owned()));
    Ok(())
}

#[test]
fn a_worker_gets_the_place_it_asks_for_and_another_one_only_while_that_is_held() -> Tested {
    let folder = tempfile::tempdir()?;
    let third = folder.path().join("3");
    let held = first_free(&third)?;
    assert_eq!(held.folder(), third);
    assert_eq!(named(&first_free(&third)?), Some("0".to_owned()));
    drop(held);
    assert_eq!(first_free(&third)?.folder(), third);
    assert!(folder.path().join("3.lock").exists());
    Ok(())
}

#[test]
fn a_folder_whose_places_are_all_held_is_told_as_taken() -> Tested {
    let folder = tempfile::tempdir()?;
    let held = (0..16).map(|_| first_free(&asked(folder.path()))).collect::<Result<Vec<_>, _>>()?;
    let refused = first_free(&asked(folder.path())).err();
    assert!(matches!(&refused, Some(Failure::Owned(path)) if *path == asked(folder.path())), "{refused:?}");
    assert_eq!(held.len(), 16);
    Ok(())
}

fn first_named(folder: &Path) -> Result<Option<String>, Failure> {
    first_free(&asked(folder)).map(|place| named(&place))
}

#[test]
fn a_model_holds_its_place_until_it_is_put_out() -> Tested {
    let (folder, bench) = (tempfile::tempdir()?, lines_bench()?);
    let held = HeldModel::Lines(LinesReader::of(shared()?, &bench.package)?);
    let mut shelf = ModelShelf::default();
    assert!(shelf.put(1, ModelShelved { held, place: Some(first_free(&asked(folder.path()))?) }));
    assert_eq!(first_named(folder.path())?, Some("1".to_owned()));
    drop(shelf.take(1));
    assert_eq!(first_named(folder.path())?, Some("0".to_owned()));
    Ok(())
}
