use std::collections::BTreeSet;
use std::sync::Arc;

use sift_core::fields::{FieldValue, term as field_term};
use sift_core::filter::{Op, Operand, passes};
use sift_core::hash::ContentHash;
use sift_core::markup::{markdown, plain};
use sift_core::passages::Policy;
use sift_core::rows::RowSet;
use sift_core::words::folded;
use sift_index::columns::Columns;
use sift_index::frequent::Tallied;
use sift_index::lex::RULES;
use sift_index::merge::{Target, merged};
use sift_index::rows::Rows;
use sift_index::segment::{Derived, built};
use sift_index::snapshot::Part;
use sift_index::words::Words;
use sift_store::failure::Failure;
use sift_store::files::Io;
use sift_store::manifest::Manifest;
use sift_testkit::kit::drafted;
use sift_testkit::seeded::Seeded;

use crate::rig::{Rig, Tested, lex_path};

const OPS: [Op; 5] = [Op::Is, Op::Below, Op::AtMost, Op::Above, Op::AtLeast];
pub(crate) const ALL_TAGS: [&str; 13] = [
    "rows",
    "hits",
    "heads",
    "terms",
    "term-heads",
    "row-heads",
    "counts",
    "by-key",
    "key-heads",
    "key-sieve",
    "column-values",
    "column-heads",
    "columns",
];

pub(crate) fn field(name: &str, value: &str) -> FieldValue {
    FieldValue { name: name.to_owned(), value: value.to_owned() }
}

pub(crate) fn tallied(value: &str, count: u64) -> Tallied {
    Tallied { value: value.to_owned(), count }
}

pub(crate) fn holding(rows: u32, listed: &[u32]) -> RowSet {
    let mut found = RowSet::empty(rows);
    for row in listed {
        found.insert(*row);
    }
    found
}

pub(crate) fn draft(number: usize, fields: &[FieldValue]) -> Derived {
    let text = format!("passage {number} of the column fixture");
    drafted(ContentHash::of(text.as_bytes()), markdown(&text), fields, Policy::STANDARD)
}

pub(crate) fn built_file(rig: &Rig, drafts: Vec<Derived>) -> Result<(Rows, Words, String), Box<dyn std::error::Error>> {
    let collection = rig.collection()?;
    let segment = built(&collection, collection.fresh(), drafts)?;
    let path = lex_path(segment.id).to_string_lossy().into_owned();
    let (rows, words) = rig.opened(&path)?;
    Ok((rows, words, path))
}

pub(crate) fn built_rows(rig: &Rig, drafts: Vec<Derived>) -> Result<(Rows, Words), Box<dyn std::error::Error>> {
    let (rows, words, _) = built_file(rig, drafts)?;
    Ok((rows, words))
}

struct TermTest<'a> {
    name: &'a str,
    op: Op,
    wanted: &'a Operand,
}

fn term_rows(io: Io<'_>, words: &Words, test: &TermTest<'_>, rows: u32) -> Result<RowSet, Failure> {
    let field_prefix = field_term(test.name, "");
    let mut chosen = Vec::new();
    words.starting(io, &field_prefix, &mut |term| {
        if term.text.strip_prefix(&field_prefix).is_some_and(|held| passes(test.op, held, test.wanted)) {
            chosen.push(term.clone());
        }
        true
    })?;
    let mut found = RowSet::empty(rows);
    for term in chosen {
        if let Some(list) = words.list(io, &term.text)? {
            list.rows().for_each(|row| found.insert(row));
        }
    }
    Ok(found)
}

fn term_has(io: Io<'_>, words: &Words, name: &str, rows: u32) -> Result<RowSet, Failure> {
    let field_prefix = field_term(name, "");
    let mut chosen = Vec::new();
    words.starting(io, &field_prefix, &mut |term| {
        chosen.push(term.clone());
        true
    })?;
    let mut found = RowSet::empty(rows);
    for term in chosen {
        if let Some(list) = words.list(io, &term.text)? {
            list.rows().for_each(|row| found.insert(row));
        }
    }
    Ok(found)
}

fn kind_of(columns: &Columns, name: &str) -> Option<&'static str> {
    columns.summary(name).map(|summary| summary.kind.name())
}

fn palette() -> Vec<(&'static str, Vec<&'static str>)> {
    vec![
        ("num", vec!["10", "-2.5", "1.5e2", "0.25", "-10", "007"]),
        ("day", vec!["2024-05-17", "2025-01-02", "2024-05-18", "2023-12-31"]),
        ("word", vec!["note", "alpha", "memo", "beta"]),
        ("mixed", vec!["10", "9", "2024-05-17", "2024-05-17t10", "1.5e2", "note", "alpha", "2024-5-7"]),
        ("tags", vec!["red", "blue"]),
    ]
}

fn property_drafts(rows: usize) -> Vec<Derived> {
    let palette = palette();
    (0..rows)
        .map(|number| {
            let mut fields = Vec::new();
            for (place, (name, values)) in palette.iter().enumerate() {
                if number.saturating_add(place).is_multiple_of(9) {
                    continue;
                }
                let slot = number.checked_rem(values.len().max(1)).unwrap_or(0);
                let chosen = values.get(slot).copied().unwrap_or("note");
                fields.push(field(name, chosen));
                if *name == "tags" && number.is_multiple_of(2) {
                    let next = number.checked_add(1).and_then(|next| next.checked_rem(values.len())).unwrap_or(0);
                    fields.push(field(name, values.get(next).copied().unwrap_or("blue")));
                }
            }
            draft(number, &fields)
        })
        .collect()
}

#[test]
fn every_comparison_gives_the_same_rows_from_columns_as_from_the_terms() -> Tested {
    let rig = Rig::new();
    let drafts = property_drafts(160);
    let (rows, words) = built_rows(&rig, drafts)?;
    let io = rig.io();
    let count = rows.count();
    let columns = rows.columns();
    let mut operands = Vec::new();
    for (_, values) in palette() {
        for held in values {
            operands.push(Operand::Written(folded(held)));
            operands.push(Operand::Quoted(folded(held)));
        }
    }
    operands.push(Operand::Written("999".to_owned()));
    operands.push(Operand::Written("z*".to_owned()));
    operands.push(Operand::Quoted("2024-05".to_owned()));
    for (name, _) in palette() {
        assert_eq!(columns.present(io, name)?, Some(term_has(io, &words, name, count)?), "{name}");
        for wanted in &operands {
            for op in OPS {
                let found = columns.matching(io, name, op, wanted)?;
                let test = TermTest { name, op, wanted };
                let expected = term_rows(io, &words, &test, count)?;
                assert_eq!(found, Some(expected), "{name} {op:?} {wanted:?}");
            }
        }
    }
    let first = operands.first().ok_or("an operand")?;
    assert_eq!(columns.matching(io, "absent", Op::Is, first)?, None);
    assert_eq!(columns.present(io, "absent")?, None);
    Ok(())
}

#[test]
fn values_at_the_128_row_borders_are_found_from_columns() -> Tested {
    let rig = Rig::new();
    let drafts: Vec<Derived> = (0..300).map(|number| draft(number, &[field("n", &number.to_string())])).collect();
    let (rows, _) = built_rows(&rig, drafts)?;
    assert_eq!(rows.count(), 300);
    let io = rig.io();
    let columns = rows.columns();
    let held = |op: Op, wanted: &str| -> Result<Vec<u32>, Failure> {
        let found = columns.matching(io, "n", op, &Operand::Written(wanted.to_owned()))?;
        Ok(found.map_or_else(Vec::new, |set| (0..300).filter(|row| set.contains(*row)).collect()))
    };
    assert_eq!(held(Op::Is, "127")?, [127]);
    assert_eq!(held(Op::Is, "128")?, [128]);
    assert_eq!(held(Op::Is, "255")?, [255]);
    assert_eq!(held(Op::Is, "256")?, [256]);
    assert_eq!(held(Op::Below, "128")?, (0..128).collect::<Vec<_>>());
    assert_eq!(held(Op::AtLeast, "128")?, (128..300).collect::<Vec<_>>());
    assert_eq!(held(Op::AtMost, "255")?, (0..=255).collect::<Vec<_>>());
    assert_eq!(held(Op::Above, "255")?, (256..300).collect::<Vec<_>>());
    Ok(())
}

#[test]
fn fields_missing_in_some_rows_and_mixed_kinds_keep_their_comparisons() -> Tested {
    let rig = Rig::new();
    let drafts = vec![
        draft(0, &[field("v", "9"), field("flag", "yes")]),
        draft(1, &[field("v", "10")]),
        draft(2, &[field("v", "note"), field("flag", "no")]),
        draft(3, &[field("v", "2024-05-17")]),
        draft(4, &[field("v", "1.5e2"), field("flag", "yes")]),
        draft(5, &[field("flag", "no")]),
    ];
    let (rows, _words) = built_rows(&rig, drafts)?;
    let io = rig.io();
    let columns = rows.columns();
    assert_eq!(columns.names(), ["flag", "v"]);
    let present = columns.present(io, "flag")?.map(|set| set.count());
    assert_eq!(present, Some(4));
    assert_eq!(columns.present(io, "flag")?, Some(holding(rows.count(), &[0, 2, 4, 5])));
    assert_eq!(columns.present(io, "v")?, Some(holding(rows.count(), &[0, 1, 2, 3, 4])));
    let queries = [
        (Op::Is, "9"),
        (Op::Is, "10"),
        (Op::Below, "10"),
        (Op::Above, "9"),
        (Op::Is, "note"),
        (Op::AtLeast, "2024-05"),
        (Op::Above, "1e2"),
    ];
    let stored = [Some("9"), Some("10"), Some("note"), Some("2024-05-17"), Some("1.5e2"), None];
    for (op, wanted) in queries {
        let operand = Operand::Written(wanted.to_owned());
        let mut expected = RowSet::empty(rows.count());
        for (row, held) in stored.iter().enumerate() {
            if held.is_some_and(|text| passes(op, text, &operand)) {
                expected.insert(u32::try_from(row)?);
            }
        }
        assert_eq!(columns.matching(io, "v", op, &operand)?, Some(expected), "{op:?} {wanted}");
    }
    assert_eq!(kind_of(columns, "flag"), Some("text"));
    assert_eq!(kind_of(columns, "v"), Some("text"));
    assert_eq!(kind_of(columns, "absent"), None);
    Ok(())
}

#[test]
fn unique_values_live_in_the_column_and_shared_values_stay_terms() -> Tested {
    let rig = Rig::new();
    let drafts = vec![
        draft(0, &[field("kind", "note"), field("young", "1")]),
        draft(1, &[field("kind", "note"), field("young", "2")]),
        draft(2, &[field("kind", "memo"), field("young", "3")]),
    ];
    let (rows, words) = built_rows(&rig, drafts)?;
    let io = rig.io();
    let shared = sift_core::fields::term("kind", "note");
    let unique = sift_core::fields::term("kind", "memo");
    assert_eq!(words.held(io, &shared)?, 2);
    assert_eq!(words.held(io, &unique)?, 0);
    assert_eq!(words.held(io, &sift_core::fields::term("young", "1"))?, 0);
    let columns = rows.columns();
    assert_eq!(kind_of(columns, "kind"), Some("text"));
    assert_eq!(kind_of(columns, "young"), Some("number"));
    assert!(columns.holds("kind"), "every row has a kind");
    assert!(columns.holds("young"), "every row has the field");
    assert!(!columns.holds("absent"), "no row has the field");
    let memo = columns.matching(io, "kind", Op::Is, &Operand::Quoted("memo".to_owned()))?;
    assert_eq!(memo.map(|set| set.count()), Some(1));
    Ok(())
}

#[test]
fn a_value_that_every_passage_of_one_content_carries_is_shared_with_no_other_content() -> Tested {
    let rig = Rig::new();
    let long = "A paragraph of a long note about ferries.\n\n".repeat(400);
    let several = drafted(ContentHash::of(long.as_bytes()), markdown(&long), &[field("tag", "x")], Policy::STANDARD);
    let (rows, words) = built_rows(&rig, vec![several, draft(1, &[field("tag", "y")])])?;
    assert_eq!(rows.count(), 17);
    assert_eq!(words.held(rig.io(), &sift_core::fields::term("tag", "x"))?, 0);
    let found = rows.columns().matching(rig.io(), "tag", Op::Is, &Operand::Quoted("x".to_owned()))?;
    assert_eq!(found.map(|set| set.count()), Some(16));
    Ok(())
}

#[test]
fn merged_columns_follow_live_rows_and_missing_fields() -> Tested {
    let rig = Rig::new();
    let collection = rig.collection()?;
    let drafts: Vec<Derived> = (0..5)
        .map(|number| {
            let fields = if number < 3 {
                vec![field("kind", if number % 2 == 0 { "note" } else { "memo" }), field("year", &number.to_string())]
            } else {
                vec![field("year", &number.to_string())]
            };
            draft(number, &fields)
        })
        .collect();
    let segment = built(&collection, collection.fresh(), drafts)?;
    let published = collection.turn().publish(Manifest { segments: vec![segment], ..Manifest::default() })?;
    let parts = published.parts().to_vec();
    let first = parts.first().ok_or("first part")?;
    let mut dead = RowSet::empty(first.opened.rows.count());
    dead.insert(0);
    let thinned = Part { dead: Arc::new(dead), ..first.clone() };
    let rest: Vec<&Part> = parts.iter().skip(1).collect();
    let mut joined: Vec<&Part> = vec![&thinned];
    joined.extend(rest);
    let target = Target { segment: collection.fresh(), vectors: collection.fresh() };
    let done = merged(&collection, &joined, target, &BTreeSet::new())?;
    assert_eq!(done.segment.rows, 4);
    assert_eq!(done.segment.rules, RULES);
    let (rows, _words) = rig.opened(&lex_path(done.segment.id).to_string_lossy())?;
    let io = rig.io();
    let columns = rows.columns();
    assert_eq!(columns.names(), ["kind", "year"]);
    let years = columns.present(io, "year")?;
    assert_eq!(years, Some(holding(rows.count(), &[0, 1, 2, 3])));
    assert_eq!(columns.present(io, "kind")?, Some(holding(rows.count(), &[0, 1])));
    let year = columns.summary("year").ok_or("year")?;
    assert_eq!(year.listed, ["1", "2", "3", "4"].map(|value| tallied(value, 1)));
    let kind = columns.summary("kind").ok_or("kind")?;
    assert_eq!(kind.listed, ["memo", "note"].map(|value| tallied(value, 1)));
    Ok(())
}

#[test]
fn blocks_of_floats_are_read_and_a_field_that_no_passage_holds_has_no_column() -> Tested {
    let rig = Rig::new();
    let floats = vec![draft(0, &[field("f", "1.5e2")]), draft(1, &[field("f", "2e3")])];
    let (float_rows, _) = built_rows(&rig, floats)?;
    let io = rig.io();
    let columns = float_rows.columns();
    assert_eq!(kind_of(columns, "f"), Some("number"));
    let found = |op: Op, wanted: &str| -> Result<Option<u32>, Failure> {
        let set = columns.matching(io, "f", op, &Operand::Written(wanted.to_owned()))?;
        Ok(set.map(|set| set.count()))
    };
    assert_eq!(found(Op::Is, "2e3")?, Some(1));
    assert_eq!(found(Op::Above, "100")?, Some(2));
    assert_eq!(found(Op::Below, "200")?, Some(1));
    let sparse: Vec<Derived> = (0..130)
        .map(|number| {
            let fields = if number == 0 { vec![field("n", "1")] } else { Vec::new() };
            draft(number, &fields)
        })
        .collect();
    let (sparse_rows, _) = built_rows(&rig, sparse)?;
    let sparse_columns = sparse_rows.columns();
    assert_eq!(sparse_columns.present(io, "n")?, Some(holding(sparse_rows.count(), &[0])));
    assert_eq!(sparse_columns.summary("n").map(|summary| summary.listed.to_vec()), Some(vec![tallied("1", 1)]));
    let one = sparse_columns.matching(io, "n", Op::Is, &Operand::Written("1".to_owned()))?;
    assert_eq!(one, Some(holding(sparse_rows.count(), &[0])));
    let empty = drafted(ContentHash::of(b"empty"), markdown(""), &[field("ghost", "1")], Policy::STANDARD);
    let body = drafted(ContentHash::of(b"body"), plain("a passage"), &[], Policy::STANDARD);
    let (empty_rows, _) = built_rows(&rig, vec![empty, body])?;
    let empty_columns = empty_rows.columns();
    assert!(!empty_columns.holds("ghost"), "the only document with the field has no passage");
    assert_eq!(empty_columns.present(io, "ghost")?, None);
    assert_eq!(empty_columns.matching(io, "ghost", Op::Is, &Operand::Written("1".to_owned()))?, None);
    Ok(())
}

#[test]
fn columns_of_generated_records_open_with_all_of_their_blocks() -> Tested {
    let rig = Rig::new();
    let mut random = Seeded::new(17);
    for round in 0..4 {
        let rows = usize::try_from(1 + random.below(300))?;
        let drafts = property_drafts(rows);
        let (table, _) = built_rows(&rig, drafts)?;
        let io = rig.io();
        let columns = table.columns();
        for name in columns.names() {
            let found = columns.present(io, &name)?;
            assert!(found.is_some_and(|set| set.count() > 0) && columns.holds(&name), "round {round}, {name}");
        }
    }
    Ok(())
}
