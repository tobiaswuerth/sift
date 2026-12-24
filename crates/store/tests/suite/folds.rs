use std::collections::BTreeMap;
use std::ops::Range;
use std::path::PathBuf;

use sift_core::num::wide;
use sift_store::catalog::{Catalog, Entry, State};
use sift_store::failure::Failure;
use sift_store::manifest::Layered;
use sift_testkit::seeded::Seeded;

use crate::layering::{CONTENTS, Desk, Tested, content, held, path_of, random_layer, reference, sorted};

const PATHS: u64 = 600;

fn newest_rows(layers: &[Vec<Entry>], from: usize) -> Vec<Entry> {
    let mut merged = BTreeMap::new();
    for entry in layers.get(from..).unwrap_or_default().iter().flatten() {
        merged.insert(entry.path.clone(), entry.clone());
    }
    merged.into_values().collect()
}

fn live_rows(layers: &[Vec<Entry>]) -> Vec<Entry> {
    newest_rows(layers, 0).into_iter().filter(|entry| entry.state != State::Gone).collect()
}

fn assert_agrees_with_the_model(desk: &Desk, catalog: &Catalog, layers: &[Vec<Entry>], case: &str) -> Tested {
    let live = live_rows(layers);
    let by_path: BTreeMap<&str, &Entry> = live.iter().map(|entry| (entry.path.as_str(), entry)).collect();
    for number in 0..PATHS {
        let path = path_of(number);
        let expected = by_path.get(path.as_str()).copied();
        assert_eq!(catalog.get(desk.io(), &path)?.as_ref(), expected, "{case}: get {path}");
    }
    for from in ["", "akten/straße/datei-00400", "notes/", "写真/東京/datei-00002.md", "zzz"] {
        let expected: Vec<Entry> = live.iter().filter(|entry| entry.path.as_str() >= from).cloned().collect();
        assert_eq!(desk.scanned(catalog, from)?, expected, "{case}: scan from {from:?}");
    }
    for number in 0..CONTENTS + 2 {
        let holding = live.iter().filter(|entry| entry.state.content() == Some(&content(number)));
        let expected: Vec<String> = holding.map(|entry| entry.path.clone()).collect();
        assert_eq!(catalog.holders(desk.io(), &content(number), usize::MAX)?, expected, "{case}: holders {number}");
    }
    Ok(())
}

fn assert_each_row_stands_where_it_was_written(desk: &Desk, catalog: &Catalog, layers: &[Vec<Entry>]) -> Tested {
    let mut written = BTreeMap::new();
    for (layer, rows) in layers.iter().enumerate() {
        for (row, entry) in (0_u64..).zip(rows) {
            written.insert(entry.path.clone(), (entry.state != State::Gone).then_some((layer, row)));
        }
    }
    let live: BTreeMap<String, (usize, u64)> =
        written.into_iter().filter_map(|(path, place)| Some((path, place?))).collect();
    let mut walked = BTreeMap::new();
    catalog.walk(desk.io(), "", &mut |placed| {
        walked.insert(placed.entry.path, (placed.layer, placed.row));
        true
    })?;
    assert_eq!(walked, live);
    for (path, place) in &live {
        let located = catalog.locate(desk.io(), path)?.map(|placed| (placed.layer, placed.row));
        assert_eq!(located.as_ref(), Some(place), "{path}");
    }
    Ok(())
}

fn random_layers(seeded: &mut Seeded) -> Vec<Vec<Entry>> {
    let mut layers = vec![random_layer(seeded, PATHS, 85)];
    for _ in 0..seeded.below(4).saturating_add(3) {
        let share = seeded.below(45).saturating_add(5);
        layers.push(random_layer(seeded, PATHS, share));
    }
    layers
}

fn assert_each_fold_agrees_with_the_model(seeds: Range<u64>) -> Tested {
    for seed in seeds {
        let (desk, mut seeded) = (Desk::new(), Seeded::new(seed));
        let layers = random_layers(&mut seeded);
        let mut named = Vec::new();
        for (id, rows) in (1_u64..).zip(&layers) {
            named.push(desk.put(id, rows)?);
        }
        let catalog = desk.open(&named)?;
        assert_each_row_stands_where_it_was_written(&desk, &catalog, &layers)?;
        for (id, from) in (100_u64..).zip(0..layers.len()) {
            let most = usize::try_from(seeded.below(700))?;
            let case = format!("seed {seed}, folded from {from}, {most} held at once");
            let folded = desk.fold(&catalog, from, id, most)?;
            let expected = if from == 0 { live_rows(&layers) } else { newest_rows(&layers, from) };
            assert!(desk.stored(id)? == reference(&expected)?.bytes, "{case}: the folded layer");
            let after: Vec<Layered> = named.iter().take(from).copied().chain([folded]).collect();
            let opened = desk.open(&after)?;
            assert_eq!(opened.layers().last().map(|layer| layer.rows()), Some(wide(expected.len())), "{case}");
            assert_agrees_with_the_model(&desk, &opened, &layers, &case)?;
        }
    }
    Ok(())
}

#[test]
fn a_fold_of_all_layers_drops_what_is_gone_and_a_fold_of_the_newest_keeps_it() -> Tested {
    assert_each_fold_agrees_with_the_model(0..2)
}

#[test]
fn folds_of_other_layers_drop_and_keep_what_is_gone_in_the_same_way() -> Tested {
    assert_each_fold_agrees_with_the_model(2..4)
}

#[test]
fn a_fold_whose_taker_fails_ends_there_with_that_failure() -> Tested {
    let desk = Desk::new();
    let older = sorted((0..300).map(|number| held(number, number)).collect());
    let newer = sorted((300..600).map(|number| held(number, number)).collect());
    let catalog = desk.open(&[desk.put(1, &older)?, desk.put(2, &newer)?])?;
    let refusal = Failure::Refused { path: PathBuf::from("taker"), reason: "the taker is full".to_owned() };
    for from in [0, 1] {
        let mut taken = 0_u64;
        let ended = catalog.fold(desk.io(), from, &mut |_| {
            taken += 1;
            if taken == 130 { Err(refusal.clone()) } else { Ok(()) }
        });
        assert_eq!((ended, taken), (Err(refusal.clone()), 130), "from {from}");
    }
    Ok(())
}
