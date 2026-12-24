use std::collections::BTreeSet;
use std::sync::Arc;

use sift_core::fields::{FieldValue, term};
use sift_core::filter::{Op, Operand};
use sift_core::hash::ContentHash;
use sift_core::markup::markdown;
use sift_core::num::{far, wide};
use sift_core::passages::Policy;
use sift_core::rows::RowSet;
use sift_core::wire::Writer;
use sift_index::collection::Collection;
use sift_index::merge::{Target, merged};
use sift_index::segment::{Derived, built};
use sift_index::snapshot::Part;
use sift_store::manifest::Manifest;
use sift_testkit::kit::drafted;
use sift_testkit::seeded::Seeded;

use crate::columns::{ALL_TAGS, built_rows, draft, field, holding, tallied};
use crate::rig::{Rig, Tested, lex_path};

const FIELDS: usize = 60;
const RECORDS: usize = 500;
const HELD_BYTES: u64 = 100;
const SPREAD: usize = 128;
const BLOCKS: usize = 10;
const ODDS: [u64; 5] = [1, 2, 30, 150, 400];
const VALUES: u64 = 5;

fn named_apart(from: usize, to: usize) -> Vec<Derived> {
    let fields = |record: usize| (0..FIELDS).map(move |nth| field(&format!("f{record}x{nth}"), "7"));
    (from..to).map(|record| draft(record, &fields(record).collect::<Vec<FieldValue>>())).collect()
}

fn column_bytes(rig: &Rig, segment: u64) -> Result<u64, Box<dyn std::error::Error>> {
    let sections = rig.sections(&lex_path(segment).to_string_lossy(), &ALL_TAGS)?;
    Ok(sections.iter().filter(|(name, _)| name.starts_with("column")).map(|(_, bytes)| wide(bytes.len())).sum())
}

fn joined(collection: &Collection, lots: Vec<Vec<Derived>>) -> Result<u64, Box<dyn std::error::Error>> {
    let segments =
        lots.into_iter().map(|drafts| built(collection, collection.fresh(), drafts)).collect::<Result<_, _>>()?;
    let published = collection.turn().publish(Manifest { segments, ..Manifest::default() })?;
    let parts: Vec<&Part> = published.parts().iter().collect();
    let target = Target { segment: collection.fresh(), vectors: collection.fresh() };
    Ok(merged(collection, &parts, target, &BTreeSet::new())?.segment.id)
}

#[test]
fn columns_of_records_whose_fields_have_names_of_their_own_take_room_for_the_values_held_alone() -> Tested {
    let rig = Rig::new();
    let collection = rig.collection()?;
    let most = wide(RECORDS.saturating_mul(FIELDS)).saturating_mul(HELD_BYTES);
    let built = built(&collection, collection.fresh(), named_apart(0, RECORDS))?;
    let whole = column_bytes(&rig, built.id)?;
    assert!(whole < most, "a built segment holds {whole} bytes of columns, more than {most}");
    let merged = joined(&collection, vec![named_apart(0, 200), named_apart(200, RECORDS)])?;
    assert_eq!(column_bytes(&rig, merged)?, whole);
    Ok(())
}

fn scattered(random: &mut Seeded, rows: usize) -> Vec<Vec<FieldValue>> {
    let mut held = |odds: u64| (random.below(odds) == 0).then(|| random.below(VALUES).to_string());
    let mut fields = || ODDS.iter().filter_map(|odds| Some(field(&format!("one-in-{odds}"), &held(*odds)?))).collect();
    (0..rows).map(|_| fields()).collect()
}

fn drafts(records: &[Vec<FieldValue>], from: usize) -> Vec<Derived> {
    (from..).zip(records).map(|(number, fields)| draft(number, fields)).collect()
}

fn rows_with(records: &[Vec<FieldValue>], name: &str, passes: &dyn Fn(&str) -> bool) -> Vec<u32> {
    let holds = |fields: &[FieldValue]| fields.iter().any(|held| held.name == name && passes(&held.value));
    (0_u32..).zip(records).filter(|(_, fields)| holds(fields)).map(|(row, _)| row).collect()
}

#[test]
fn fields_held_by_all_some_or_hardly_any_rows_are_found_in_a_built_segment_and_in_a_join() -> Tested {
    let mut random = Seeded::new(556);
    for round in 0..6 {
        let rig = Rig::new();
        let collection = rig.collection()?;
        let records = scattered(&mut random, 700);
        let (first, second) = records.split_at(far(random.below(700)));
        let whole = built(&collection, collection.fresh(), drafts(&records, 0))?.id;
        let merged = joined(&collection, vec![drafts(first, 0), drafts(second, first.len())])?;
        for segment in [whole, merged] {
            let (rows, _) = rig.opened(&lex_path(segment).to_string_lossy())?;
            let columns = rows.columns();
            let found = |set: Option<RowSet>| set.unwrap_or_else(|| RowSet::empty(rows.count()));
            for odds in ODDS {
                let name = format!("one-in-{odds}");
                let held = rows_with(&records, &name, &|_| true);
                assert_eq!(found(columns.present(rig.io(), &name)?), holding(rows.count(), &held), "{round} {name}");
                let above = columns.matching(rig.io(), &name, Op::Above, &Operand::Written("2".to_owned()))?;
                let greater = rows_with(&records, &name, &|value| value > "2");
                assert_eq!(found(above), holding(rows.count(), &greater), "{round} {name}");
            }
        }
    }
    Ok(())
}

#[test]
fn a_field_that_every_row_holds_stores_a_count_and_the_values_of_each_row_and_nothing_else() -> Tested {
    let rig = Rig::new();
    let collection = rig.collection()?;
    let value = |row: usize| format!("value {row}");
    let drafts = (0..300).map(|row| draft(row, &[field("held", &value(row))])).collect();
    let segment = built(&collection, collection.fresh(), drafts)?;
    let mut plain = Writer::default();
    for row in 0..300 {
        plain.number(1);
        plain.text(&value(row));
    }
    let sections = rig.sections(&lex_path(segment.id).to_string_lossy(), &["column-values"])?;
    assert_eq!(sections, [("column-values".to_owned(), plain.finish())]);
    Ok(())
}

#[test]
fn a_filter_on_a_field_that_few_rows_hold_reads_their_block_and_no_other() -> Tested {
    let rig = Rig::new();
    let collection = rig.collection()?;
    let long = "x".repeat(200);
    let fields = |row: usize| {
        let mut held = vec![field("every", &format!("{row}{long}"))];
        held.extend(row.is_multiple_of(SPREAD).then(|| field("few", &row.to_string())));
        held
    };
    let drafts = (0..SPREAD * BLOCKS).map(|row| draft(row, &fields(row))).collect();
    let segment = built(&collection, collection.fresh(), drafts)?;
    let (rows, _) = rig.opened(&lex_path(segment.id).to_string_lossy())?;
    let few: Vec<u32> = (0..rows.count()).step_by(SPREAD).collect();
    let before = rig.files.faults.reads();
    assert_eq!(rows.columns().present(rig.io(), "few")?, Some(holding(rows.count(), &few)));
    assert_eq!(rig.files.faults.reads() - before, 2, "the heads of the column and its one block");
    Ok(())
}

#[test]
fn a_value_that_a_document_states_twice_counts_once_and_is_shared_with_no_other() -> Tested {
    let rig = Rig::new();
    let twice = draft(0, &[field("tag", "x"), field("tag", "y"), field("tag", "x")]);
    let (rows, words) = built_rows(&rig, vec![twice, draft(1, &[field("tag", "z")])])?;
    let summary = rows.columns().summary("tag").ok_or("a summary")?;
    assert_eq!(summary.listed, ["x", "y", "z"].map(|value| tallied(value, 1)));
    assert_eq!(words.held(rig.io(), &term("tag", "x"))?, 0);
    Ok(())
}

#[test]
fn the_fields_of_a_document_without_a_passage_are_given_to_no_passage_of_another() -> Tested {
    let rig = Rig::new();
    let empty = drafted(ContentHash::of(b"empty"), markdown(""), &[field("tag", "x")], Policy::STANDARD);
    let (rows, words) = built_rows(&rig, vec![empty, draft(0, &[field("tag", "y")]), draft(1, &[field("tag", "x")])])?;
    let found = rows.columns().matching(rig.io(), "tag", Op::Is, &Operand::Written("x".to_owned()))?;
    assert_eq!(found, Some(holding(rows.count(), &[1])));
    assert_eq!(words.held(rig.io(), &term("tag", "x"))?, 0);
    Ok(())
}

#[test]
fn a_join_has_no_column_for_a_field_that_only_deleted_rows_held() -> Tested {
    let rig = Rig::new();
    let collection = rig.collection()?;
    let drafts = vec![draft(0, &[field("gone", "1"), field("kept", "1")]), draft(1, &[field("kept", "2")])];
    let segments = vec![built(&collection, collection.fresh(), drafts)?];
    let published = collection.turn().publish(Manifest { segments, ..Manifest::default() })?;
    let whole = published.parts().first().ok_or("a part")?;
    let thinned = Part { dead: Arc::new(holding(2, &[0])), ..whole.clone() };
    let target = Target { segment: collection.fresh(), vectors: collection.fresh() };
    let merged = merged(&collection, &[&thinned], target, &BTreeSet::new())?.segment.id;
    let (rows, _) = rig.opened(&lex_path(merged).to_string_lossy())?;
    assert_eq!(rows.columns().names(), ["kept"]);
    Ok(())
}
