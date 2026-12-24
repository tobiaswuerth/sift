use sift_store::container::{Imprint, Packed};
use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_store::manifest::Manifest;

use crate::rig::{Rig, Tested, segment, text_path};

#[test]
fn a_failed_place_releases_its_pending_name_so_a_sweep_removes_the_orphan() -> Tested {
    let rig = Rig::new();
    let collection = rig.collection()?;
    let name = "seg/orphan";
    let orphan = collection.folder().join(name);
    rig.files.write(&orphan, b"orphan")?;
    let draft = collection.folder().join("tmp").join("seg-orphan");
    let expected = Failure::Refused { path: draft, reason: "the fake files refused this write".to_owned() };
    let packed = Packed { bytes: vec![1], imprint: Imprint::default() };
    let next = rig.files.faults.changes();
    rig.files.faults.refuse_at(next);
    assert_eq!(collection.files().place(name, &packed).err(), Some(expected));
    rig.files.faults.refuse_at(u64::MAX);
    collection.files().sweep()?;
    assert_eq!(rig.files.length(&orphan), Err(Failure::Missing(orphan)));
    Ok(())
}

#[test]
fn a_sweep_spares_a_published_file_while_a_state_names_it_and_a_placed_one_until_it_is_published() -> Tested {
    let rig = Rig::new();
    let collection = rig.collection()?;
    let (one, other) = (segment(&collection, &["alpha"])?, segment(&collection, &["beta"])?);
    let texts = [text_path(one.id), text_path(other.id)];
    let left = || texts.each_ref().map(|text| rig.files.length(text).is_ok());
    drop(collection.turn().publish(Manifest { segments: vec![one], ..Manifest::default() })?);
    collection.files().sweep()?;
    assert_eq!(left(), [true, true]);
    drop(collection.turn().publish(Manifest { segments: vec![other], ..Manifest::default() })?);
    collection.files().sweep()?;
    assert_eq!(left(), [false, true]);
    drop(collection.turn().publish(Manifest::default())?);
    collection.files().sweep()?;
    assert_eq!(left(), [false, false]);
    Ok(())
}
