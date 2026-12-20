use sift_core::filter::{Op, Operand};
use sift_core::hash::ContentHash;
use sift_core::markup::{markdown, plain};
use sift_core::passages::Policy;
use sift_core::wire::Writer;
use sift_index::segment::Derived;
use sift_store::failure::Failure;
use sift_testkit::kit::drafted;

use crate::columns::{ALL_TAGS, built_file, built_rows, draft, field, holding};
use crate::rig::{Rig, Tested};

#[test]
fn float_and_empty_blocks_are_read_and_skipped() -> Tested {
    let rig = Rig::new();
    let floats = vec![draft(0, &[field("f", "1.5e2")]), draft(1, &[field("f", "2e3")])];
    let (float_rows, _) = built_rows(&rig, floats)?;
    let io = rig.io();
    let columns = float_rows.columns();
    assert_eq!(columns.kind_name("f"), Some("number"));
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
    let mut values = Vec::new();
    sparse_columns.each_value(io, "n", &mut |value| values.push(value.to_owned()))?;
    assert_eq!(values, ["1"]);
    let one = sparse_columns.matching(io, "n", Op::Is, &Operand::Written("1".to_owned()))?;
    assert_eq!(one, Some(holding(sparse_rows.count(), &[0])));
    let empty = drafted(ContentHash::of(b"empty"), markdown(""), &[field("ghost", "1")], Policy::STANDARD);
    let body = drafted(ContentHash::of(b"body"), plain("a passage"), &[], Policy::STANDARD);
    let (empty_rows, _) = built_rows(&rig, vec![empty, body])?;
    let empty_columns = empty_rows.columns();
    assert_eq!(empty_columns.holds("ghost"), Some(false));
    assert_eq!(empty_columns.present(io, "ghost")?, Some(holding(empty_rows.count(), &[])));
    let none = empty_columns.matching(io, "ghost", Op::Is, &Operand::Written("1".to_owned()))?;
    assert_eq!(none, Some(holding(empty_rows.count(), &[])));
    Ok(())
}

struct Written {
    kind: u8,
    distinct: u64,
    blocks: u64,
    head: u64,
    value: u64,
}

fn written_entry(writer: &mut Writer, name: &str, entry: &Written) {
    writer.text(name);
    writer.byte(entry.kind);
    writer.number(entry.distinct);
    writer.number(entry.blocks);
    writer.number(0);
    writer.number(entry.head);
    writer.number(0);
    writer.number(entry.value);
}

fn damaged_file(rig: &Rig, path: &str, tag: &str, name: &str, bytes: &[u8]) -> Result<String, Failure> {
    let sections = rig.sections(path, &ALL_TAGS)?;
    let changed: Vec<(String, Vec<u8>)> = sections
        .into_iter()
        .map(|(held, found)| if held == tag { (held, bytes.to_vec()) } else { (held, found) })
        .collect();
    let newpath = format!("broken-{name}-{path}");
    rig.written(&newpath, &changed)?;
    Ok(newpath)
}

fn altered(bytes: &[u8], place: usize, value: u8) -> Vec<u8> {
    bytes.iter().enumerate().map(|(at, held)| if at == place { value } else { *held }).collect()
}

fn crafted(entries: &[(u8, u64, u64)], heads: u64, values: u64) -> Vec<u8> {
    let mut writer = Writer::default();
    writer.number(u64::try_from(entries.len()).unwrap_or(0));
    for (kind, distinct, blocks) in entries {
        let entry = Written { kind: *kind, distinct: *distinct, blocks: *blocks, head: heads, value: values };
        written_entry(&mut writer, "a", &entry);
    }
    writer.finish()
}

#[test]
fn a_segment_without_columns_is_refused() -> Tested {
    let rig = Rig::new();
    let (_, _, path) = built_file(&rig, vec![draft(0, &[])])?;
    let missing = damaged_file(&rig, &path, "columns", "missing", &[])?;
    assert_eq!(rig.opened(&missing).err(), Some(Failure::Damaged(missing.as_str().into())));
    Ok(())
}

#[test]
fn a_damaged_column_directory_is_refused() -> Tested {
    let rig = Rig::new();
    let (_, _, path) = built_file(&rig, vec![draft(0, &[field("a", "note")])])?;
    let sections = rig.sections(&path, &ALL_TAGS)?;
    let length = |tag: &str| -> u64 {
        u64::try_from(sections.iter().find(|(name, _)| name == tag).map_or(0, |(_, bytes)| bytes.len())).unwrap_or(0)
    };
    let (heads, values) = (length("column-heads"), length("column-values"));
    let mut bad_range = Writer::default();
    bad_range.number(1);
    let range_entry = Written { kind: 0, distinct: 1, blocks: 1, head: heads.saturating_add(1), value: values };
    written_entry(&mut bad_range, "a", &range_entry);
    let mut repeated = Writer::default();
    repeated.number(2);
    let repeated_entry = Written { kind: 0, distinct: 1, blocks: 1, head: heads, value: values };
    written_entry(&mut repeated, "a", &repeated_entry);
    written_entry(&mut repeated, "a", &repeated_entry);
    let mut trailing = crafted(&[(0, 1, 1)], heads, values);
    trailing.push(0);
    let cases = [
        ("bad-kind", crafted(&[(9, 1, 1)], heads, values)),
        ("bad-blocks", crafted(&[(0, 1, 2)], heads, values)),
        ("too-many", crafted(&[(0, 10_001, 1)], heads, values)),
        ("bad-range", bad_range.finish()),
        ("repeated-name", repeated.finish()),
        ("trailing", trailing),
    ];
    for (name, bytes) in cases {
        let broken = damaged_file(&rig, &path, "columns", name, &bytes)?;
        assert_eq!(rig.opened(&broken).err(), Some(Failure::Damaged(broken.as_str().into())), "{name}");
    }
    let orphan = damaged_file(&rig, &path, "columns", "orphan", &[])?;
    assert_eq!(rig.opened(&orphan).err(), Some(Failure::Damaged(orphan.as_str().into())));
    Ok(())
}

#[test]
fn a_damaged_column_counts_or_value_section_is_refused() -> Tested {
    let rig = Rig::new();
    let (_, _, path) = built_file(&rig, vec![draft(0, &[field("a", "note")])])?;
    let bad_counts = damaged_file(&rig, &path, "counts", "bad-counts", &[0xff; 12])?;
    assert_eq!(rig.opened(&bad_counts).err(), Some(Failure::Damaged(bad_counts.as_str().into())));
    let sections = rig.sections(&path, &ALL_TAGS)?;
    let values =
        sections.iter().find(|(name, _)| name == "column-values").map(|(_, bytes)| bytes.clone()).ok_or("values")?;
    let broken_values = damaged_file(&rig, &path, "column-values", "bad-values", &altered(&values, 0, 2))?;
    let (rows, _) = rig.opened(&broken_values)?;
    let read = rows.columns().matching(rig.io(), "a", Op::Is, &Operand::Written("note".to_owned()));
    assert_eq!(read.err(), Some(Failure::Damaged(broken_values.as_str().into())));
    Ok(())
}

#[test]
fn a_damaged_column_block_is_refused() -> Tested {
    let rig = Rig::new();
    let (_, _, path) = built_file(&rig, vec![draft(0, &[field("a", "note")])])?;
    let sections = rig.sections(&path, &ALL_TAGS)?;
    let heads =
        sections.iter().find(|(name, _)| name == "column-heads").map(|(_, bytes)| bytes.clone()).ok_or("heads")?;
    let cases = [
        ("zero-rows", altered(&heads, 0, 0)),
        ("bad-class", altered(&heads, 1, 9)),
        ("bad-offset", altered(&heads, 2, 1)),
        ("short-total", altered(&heads, 0, 2)),
    ];
    for (name, bytes) in cases {
        let broken = damaged_file(&rig, &path, "column-heads", name, &bytes)?;
        let (rows, _) = rig.opened(&broken)?;
        let read = rows.columns().present(rig.io(), "a");
        assert_eq!(read.err(), Some(Failure::Damaged(broken.as_str().into())), "{name}");
    }
    Ok(())
}
