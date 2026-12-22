use sift_core::filter::{Op, Operand};
use sift_core::wire::Writer;
use sift_index::frequent::Tallied;
use sift_store::failure::Failure;

use crate::columns::{ALL_TAGS, built_file, draft, field, tallied};
use crate::rig::{Rig, Tested};

struct Written {
    kind: u8,
    distinct: u64,
    blocks: u64,
    head: u64,
    value: u64,
    listed: Vec<Tallied>,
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
    writer.number(u64::try_from(entry.listed.len()).unwrap_or(0));
    for counted in &entry.listed {
        writer.text(&counted.value);
        writer.number(counted.count);
    }
}

pub(crate) fn damaged_file(rig: &Rig, path: &str, tag: &str, name: &str, bytes: &[u8]) -> Result<String, Failure> {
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

pub(crate) fn crafted(entries: &[(u8, u64, u64)], heads: u64, values: u64) -> Vec<u8> {
    let mut writer = Writer::default();
    writer.number(u64::try_from(entries.len()).unwrap_or(0));
    for (kind, distinct, blocks) in entries {
        let entry = Written {
            kind: *kind,
            distinct: *distinct,
            blocks: *blocks,
            head: heads,
            value: values,
            listed: Vec::new(),
        };
        written_entry(&mut writer, "a", &entry);
    }
    writer.finish()
}

fn listing(listed: Vec<Tallied>, distinct: u64, heads: u64, values: u64) -> Vec<u8> {
    let mut writer = Writer::default();
    writer.number(1);
    let entry = Written { kind: 0, distinct, blocks: 1, head: heads, value: values, listed };
    written_entry(&mut writer, "a", &entry);
    writer.finish()
}

fn section_length(sections: &[(String, Vec<u8>)], tag: &str) -> u64 {
    u64::try_from(sections.iter().find(|(name, _)| name == tag).map_or(0, |(_, bytes)| bytes.len())).unwrap_or(0)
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
    let (heads, values) = (section_length(&sections, "column-heads"), section_length(&sections, "column-values"));
    let mut bad_range = Writer::default();
    bad_range.number(1);
    let range_entry =
        Written { kind: 0, distinct: 1, blocks: 1, head: heads.saturating_add(1), value: values, listed: Vec::new() };
    written_entry(&mut bad_range, "a", &range_entry);
    let mut repeated = Writer::default();
    repeated.number(2);
    let repeated_entry = Written { kind: 0, distinct: 1, blocks: 1, head: heads, value: values, listed: Vec::new() };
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
fn a_damaged_column_summary_is_refused() -> Tested {
    let rig = Rig::new();
    let (_, _, path) = built_file(&rig, vec![draft(0, &[field("a", "note")])])?;
    let sections = rig.sections(&path, &ALL_TAGS)?;
    let (heads, values) = (section_length(&sections, "column-heads"), section_length(&sections, "column-values"));
    let crowd: Vec<Tallied> = (0..65).map(|number| tallied(&format!("v{number:02}"), 1)).collect();
    let cases = [
        ("unordered-values", listing(vec![tallied("b", 1), tallied("a", 1)], 2, heads, values)),
        ("unordered-counts", listing(vec![tallied("a", 1), tallied("b", 2)], 2, heads, values)),
        ("repeated-value", listing(vec![tallied("a", 1), tallied("a", 1)], 2, heads, values)),
        ("zero-count", listing(vec![tallied("a", 0)], 1, heads, values)),
        ("long-value", listing(vec![tallied(&"x".repeat(257), 1)], 1, heads, values)),
        ("too-many-listed", listing(crowd, 70, heads, values)),
        ("more-listed-than-distinct", listing(vec![tallied("a", 2), tallied("b", 1)], 1, heads, values)),
    ];
    for (name, bytes) in cases {
        let broken = damaged_file(&rig, &path, "columns", name, &bytes)?;
        assert_eq!(rig.opened(&broken).err(), Some(Failure::Damaged(broken.as_str().into())), "{name}");
    }
    let whole = listing(vec![tallied("a", 2), tallied("b", 1)], 2, heads, values);
    let sound = damaged_file(&rig, &path, "columns", "sound", &whole)?;
    let (rows, _) = rig.opened(&sound)?;
    let summary = rows.columns().summary("a").ok_or("a summary")?;
    assert_eq!(summary.listed, [tallied("a", 2), tallied("b", 1)]);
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
