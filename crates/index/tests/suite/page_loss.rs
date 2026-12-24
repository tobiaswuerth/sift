use std::path::{Path, PathBuf};

use sift_core::hash::ContentHash;
use sift_core::page::PageEnd;
use sift_index::collection::{Collection, forsaken};
use sift_store::container::Imprint;
use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_store::manifest::{Layered, Manifest, catalog_name, pages_name};
use sift_store::records::PagedDocument;
use sift_store::totals::{PageSum, PageTotals};
use sift_testkit::memory::spoil_openings;
use sift_testkit::pages::{PageRows, page_read, put_pages};

use crate::opening::published;
use crate::rig::{FOLDER, Rig, Tested};

const TOTALS: PageTotals = PageTotals {
    textless: PageSum { documents: 2, pages: 5 },
    unread: PageSum { documents: 1, pages: 1 },
    waiting: PageSum { documents: 1, pages: 4 },
    read: 1,
    cut: 0,
    refused: 0,
    to_place: PageSum { documents: 0, pages: 0 },
    left_out: PageSum { documents: 0, pages: 0 },
};

fn content(number: u8) -> ContentHash {
    ContentHash::of(&[number])
}

fn paged(number: u8) -> PagedDocument {
    PagedDocument { content: content(number), pages: 5, ..PagedDocument::default() }
}

fn pages_path(id: u64) -> PathBuf {
    Path::new(FOLDER).join(pages_name(id))
}

fn two_layers(rig: &Rig, collection: &Collection) -> Result<[Layered; 2], Failure> {
    let layer = |number: u8| {
        let mut rows = PageRows::default();
        rows.note(paged(number));
        rows.keep(page_read(content(number), 1, PageEnd::Whole), b"text");
        put_pages(rig.files.as_ref(), Path::new(FOLDER), collection.fresh(), &rows, rig.io().deadline)
    };
    Ok([layer(1)?, layer(2)?])
}

fn held(rig: &Rig, collection: &Collection) -> Result<[Option<PagedDocument>; 2], Failure> {
    let snapshot = collection.snapshot();
    let document = |number| snapshot.pages().document(rig.io(), &content(number));
    Ok([document(1)?, document(2)?])
}

pub(crate) fn paging(rig: &Rig) -> Result<(Collection, [Layered; 2]), Box<dyn std::error::Error>> {
    let collection = rig.collection()?;
    let (_, published) = published(&collection)?;
    let layers = two_layers(rig, &collection)?;
    let manifest = Manifest { pages: layers.to_vec(), totals: TOTALS, documents: 3, ..published.manifest().clone() };
    collection.turn().publish(manifest)?;
    Ok((collection, layers))
}

#[test]
fn a_page_layer_that_is_damaged_when_a_store_is_opened_costs_its_rows_alone_wherever_it_lies() -> Tested {
    for (lost, left) in [(1, [Some(paged(1)), None]), (0, [None, Some(paged(2))])] {
        let rig = Rig::new();
        let (collection, layers) = paging(&rig)?;
        let before = collection.snapshot().manifest().clone();
        drop(collection);
        let mut pages = layers.to_vec();
        let gone = pages_path(pages.remove(lost).id);
        rig.files.faults.damage(&gone, 9);
        let opened = rig.collection()?;
        assert_eq!(held(&rig, &opened)?, left, "layer {lost}");
        let now = opened.snapshot();
        let expected = Manifest { pages, totals: PageTotals::default(), lacking: true, ..before };
        assert_eq!((now.manifest(), now.damaged()), (&expected, [Failure::Damaged(gone)].as_slice()), "layer {lost}");
    }
    Ok(())
}

#[test]
fn a_page_layer_that_reads_wrong_twice_as_a_store_opens_costs_nothing() -> Tested {
    let rig = Rig::new();
    let (collection, [one, _]) = paging(&rig)?;
    drop(collection);
    spoil_openings(&rig.files.faults, &pages_name(one.id), 2);
    let opened = rig.collection()?;
    assert_eq!(held(&rig, &opened)?, [Some(paged(1)), Some(paged(2))]);
    assert_eq!((opened.snapshot().damaged(), opened.snapshot().manifest().lacking), ([].as_slice(), false));
    Ok(())
}

#[test]
fn a_page_layer_found_damaged_or_missing_later_is_forsaken_alone() -> Tested {
    let rig = Rig::new();
    let (collection, [one, two]) = paging(&rig)?;
    let before = collection.snapshot().manifest().clone();
    let accused = Failure::Damaged(pages_path(one.id));
    assert!(!forsaken(&collection, &accused, rig.io().deadline), "a whole layer is kept");
    rig.files.faults.damage(&pages_path(one.id), 9);
    assert!(forsaken(&collection, &accused, rig.io().deadline));
    assert_eq!(held(&rig, &collection)?, [None, Some(paged(2))]);
    let expected = Manifest { pages: vec![two], totals: PageTotals::default(), lacking: true, ..before };
    assert_eq!(*collection.snapshot().manifest(), expected);
    rig.files.remove(&pages_path(two.id))?;
    assert!(forsaken(&collection, &Failure::Missing(pages_path(two.id)), rig.io().deadline));
    assert_eq!(held(&rig, &collection)?, [None, None]);
    assert_eq!(collection.snapshot().parts().len(), 1);
    Ok(())
}

#[test]
fn a_lost_catalog_keeps_the_pages_and_counts_none_of_them() -> Tested {
    let rig = Rig::new();
    let (collection, layers) = paging(&rig)?;
    let catalog = collection.snapshot().manifest().catalogs.first().map(|layer| layer.id).ok_or("a layer")?;
    drop(collection);
    rig.files.faults.damage(&Path::new(FOLDER).join(catalog_name(catalog)), 8);
    let opened = rig.collection()?;
    let snapshot = opened.snapshot();
    assert_eq!(held(&rig, &opened)?, [Some(paged(1)), Some(paged(2))]);
    let manifest = snapshot.manifest();
    assert_eq!(
        (manifest.pages.as_slice(), manifest.totals, manifest.documents),
        (&layers[..], PageTotals::default(), 0)
    );
    Ok(())
}

#[test]
fn page_layers_that_no_state_names_are_removed_when_a_store_is_opened_and_when_it_is_swept() -> Tested {
    let rig = Rig::new();
    let (collection, [one, two]) = paging(&rig)?;
    let listed = || rig.files.list(&Path::new(FOLDER).join("pages"));
    let manifest = collection.snapshot().manifest().clone();
    let reader = collection.snapshot();
    collection.turn().publish(Manifest { pages: vec![two], ..manifest })?;
    collection.files().sweep()?;
    assert_eq!(listed()?.len(), 2, "a reader still holds the state that names both");
    drop(reader);
    collection.files().sweep()?;
    assert_eq!(listed()?, [two.id.to_string()]);
    drop(collection);
    put_pages(rig.files.as_ref(), Path::new(FOLDER), one.id, &PageRows::default(), rig.io().deadline)?;
    let opened = rig.collection()?;
    assert_eq!(listed()?, [two.id.to_string()]);
    assert_eq!(held(&rig, &opened)?, [None, Some(paged(2))]);
    Ok(())
}

#[test]
fn a_page_layer_of_another_imprint_than_the_manifest_names_is_damaged() -> Tested {
    let rig = Rig::new();
    let (collection, [one, two]) = paging(&rig)?;
    let manifest = collection.snapshot().manifest().clone();
    let swapped = Layered { imprint: Imprint { identity: 1, ..two.imprint }, ..two };
    let refused = collection.turn().publish(Manifest { pages: vec![one, swapped], ..manifest }).err();
    assert_eq!(refused, Some(Failure::Damaged(pages_path(two.id))));
    Ok(())
}
