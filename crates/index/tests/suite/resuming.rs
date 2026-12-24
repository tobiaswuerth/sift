use std::path::{Path, PathBuf};
use std::sync::Arc;

use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_store::manifest::{Manifest, name};

use crate::opening::{listed, published};
use crate::page_loss::paging;
use crate::rig::{FOLDER, Rig, Tested};

fn manifests(rig: &Rig) -> Result<Vec<String>, Failure> {
    let mut names = rig.files.list(Path::new(FOLDER))?;
    names.retain(|listed| listed.starts_with("MANIFEST-"));
    Ok(names)
}

fn left_with_one_manifest(rig: &Rig) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let collection = rig.collection()?;
    published(&collection)?;
    collection.turn().publish(collection.snapshot().manifest().clone())?;
    collection.files().sweep()?;
    assert_eq!((manifests(rig)?, listed(rig, "seg")?.len()), (vec![name(2)], 2));
    Ok(Path::new(FOLDER).join(name(2)))
}

#[test]
fn a_store_whose_only_manifest_is_damaged_opens_as_one_that_lost_everything_and_names_the_manifest() -> Tested {
    let rig = Rig::new();
    let path = left_with_one_manifest(&rig)?;
    rig.files.faults.damage(&path, 3);
    let reopened = rig.collection()?;
    let snapshot = reopened.snapshot();
    let state = snapshot.manifest();
    assert_eq!((state.number, state.lacking, state.segments.len(), state.documents), (2, true, 0, 0));
    assert_eq!(snapshot.damaged(), [Failure::Damaged(path)]);
    assert_eq!((manifests(&rig)?, listed(&rig, "seg")?.len()), (vec![name(2)], 2));
    let free = reopened.fresh();
    let named = [listed(&rig, "seg")?, listed(&rig, "catalog")?].concat();
    assert!(named.iter().all(|name| !name.contains(&free.to_string())), "{free} is a new number beside {named:?}");
    let next = reopened.turn().publish(Manifest { lacking: false, ..state.clone() })?;
    drop(snapshot);
    reopened.files().sweep()?;
    assert_eq!((next.manifest().number, next.damaged().len(), manifests(&rig)?), (3, 0, vec![name(3)]));
    assert_eq!(listed(&rig, "seg")?, Vec::<String>::new(), "it goes once another state stands");
    drop((next, reopened));
    assert!(!rig.collection()?.snapshot().manifest().lacking, "the state after it is whole");
    Ok(())
}

#[test]
fn a_store_whose_manifest_is_whole_again_at_the_next_opening_lost_nothing() -> Tested {
    let rig = Rig::new();
    let path = left_with_one_manifest(&rig)?;
    let before = rig.collection()?.snapshot().manifest().clone();
    rig.files.faults.damage(&path, 3);
    let meanwhile = rig.collection()?;
    assert!(meanwhile.snapshot().manifest().lacking);
    meanwhile.files().clear()?;
    assert_eq!(listed(&rig, "seg")?.len(), 2, "a sync that published nothing ends with a clearing");
    drop(meanwhile);
    rig.files.faults.damage(&path, 3);
    let after = rig.collection()?.snapshot();
    assert_eq!((after.manifest(), after.damaged()), (&before, &[][..]));
    Ok(())
}

#[test]
fn a_store_whose_manifest_is_gone_lacks_what_its_files_held_and_a_new_one_lacks_nothing() -> Tested {
    let rig = Rig::new();
    let path = left_with_one_manifest(&rig)?;
    rig.files.remove(&path)?;
    let snapshot = rig.collection()?.snapshot();
    assert_eq!((snapshot.manifest().number, snapshot.manifest().lacking), (0, true));
    assert_eq!((snapshot.damaged().len(), listed(&rig, "seg")?.len()), (0, 2));
    for left in ["seg/4.text", "catalog/5", "pages/6"] {
        let cut = Rig::new();
        cut.files.write(&Path::new(FOLDER).join(left), b"written, and named by nothing")?;
        assert!(cut.collection()?.snapshot().manifest().lacking, "{left}");
    }
    let new = Rig::new();
    new.files.write(&Path::new(FOLDER).join("tmp/seg-4.text"), b"a draft")?;
    let empty = new.collection()?.snapshot();
    assert_eq!(empty.manifest(), &Manifest::default());
    Ok(())
}

#[test]
fn a_store_that_lacks_a_part_and_still_names_one_is_swept_and_one_that_names_none_is_not() -> Tested {
    let rig = Rig::new();
    let (collection, _) = paging(&rig)?;
    let whole = Manifest { lacking: true, ..collection.snapshot().manifest().clone() };
    let bare = || Manifest { segments: Vec::new(), catalogs: Vec::new(), pages: Vec::new(), ..whole.clone() };
    let states = [
        (Manifest { segments: whole.segments.clone(), ..bare() }, false),
        (Manifest { catalogs: whole.catalogs.clone(), ..bare() }, false),
        (Manifest { pages: whole.pages.clone(), ..bare() }, false),
        (bare(), true),
        (Manifest { lacking: false, ..bare() }, false),
    ];
    for (number, (state, kept)) in states.into_iter().enumerate() {
        let one = Rig::over(Arc::new(rig.files.faults.restarted()));
        let reopened = one.collection()?;
        let unnamed = Path::new(FOLDER).join("seg/977.text");
        one.files.write(&unnamed, b"named by nothing")?;
        reopened.turn().publish(state)?;
        reopened.files().sweep()?;
        assert_eq!(one.files.length(&unnamed).is_ok(), kept, "state {number}");
        drop(reopened);
        one.collection()?;
        assert_eq!(one.files.length(&unnamed).is_ok(), kept, "state {number} opened anew");
    }
    Ok(())
}
