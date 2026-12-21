use std::error::Error;
use std::path::Path;

use sift_model::package::Device as PackageDevice;
use sift_testkit::tiny::{Pooled, TinyModel};

use crate::Tested;
use crate::common::packed;
use crate::reader::{Content, inner, messages, numbered, sole, text, unsigned};

const QWEN: TinyModel = TinyModel::Qwen3;
const LAST: Pooled = Pooled::Last;
const NEAR: f32 = 1e-6;
const TURN: f32 = 1.0;
const SLOW_TURN: f32 = 0.01;

struct Table {
    dims: Vec<u64>,
    values: Vec<f32>,
}

fn table(graph: &Path, prefix: &str) -> Result<Table, Box<dyn Error>> {
    let bytes = std::fs::read(graph)?;
    let held = inner(&bytes, 7)?;
    let named: Vec<Vec<u8>> = messages(&held, 5)?
        .into_iter()
        .filter(|tensor| text(tensor, 8).is_ok_and(|name| name.starts_with(prefix)))
        .collect();
    let tensor = named.first().ok_or("the graph holds no such table")?;
    let dims = numbered(tensor, 1)?
        .into_iter()
        .map(|content| -> Result<u64, Box<dyn Error>> {
            match content {
                Content::Varint(value) => Ok(value),
                other @ (Content::Bytes(_) | Content::Fixed32(_)) => {
                    Err(format!("a dimension is not a varint: {other:?}").into())
                }
            }
        })
        .collect::<Result<Vec<u64>, Box<dyn Error>>>()?;
    assert_eq!(unsigned(tensor, 2)?, 1);
    let Content::Bytes(raw) = sole(tensor, 9)? else {
        return Err("the table holds no raw bytes".into());
    };
    let (chunks, _rest) = raw.as_chunks::<4>();
    let values = chunks.iter().map(|chunk| f32::from_le_bytes(*chunk)).collect();
    Ok(Table { dims, values })
}

fn row(table: &Table, place: usize) -> Result<&[f32], Box<dyn Error>> {
    let length = usize::try_from(table.dims.get(1).copied().unwrap_or(0))?;
    table
        .values
        .get(place.saturating_mul(length)..(place.saturating_add(1)).saturating_mul(length))
        .ok_or_else(|| "the table is too short".into())
}

fn close(left: f32, right: f32) -> bool {
    (left - right).abs() < NEAR
}

#[test]
fn the_sin_table_turns_opposite_ways_in_its_two_halves() -> Tested {
    let cache = packed(QWEN, LAST)?;
    let graph = cache.package.files(PackageDevice::Cpu).graph;
    let table = table(&graph, "sin.")?;
    assert_eq!(table.dims.first().copied().map(|most| most >= 2), Some(true));
    assert_eq!(table.dims.get(1).copied(), Some(4));
    let values = row(&table, 1)?;
    let fast = TURN.sin();
    let slow = SLOW_TURN.sin();
    assert!(close(values.first().copied().unwrap_or_default(), -fast), "{values:?}");
    assert!(close(values.get(1).copied().unwrap_or_default(), -slow), "{values:?}");
    assert!(close(values.get(2).copied().unwrap_or_default(), fast), "{values:?}");
    assert!(close(values.get(3).copied().unwrap_or_default(), slow), "{values:?}");
    Ok(())
}

#[test]
fn the_cos_table_repeats_the_same_turns_in_its_two_halves() -> Tested {
    let cache = packed(QWEN, LAST)?;
    let graph = cache.package.files(PackageDevice::Cpu).graph;
    let table = table(&graph, "cos.")?;
    let values = row(&table, 1)?;
    assert_eq!(values.len(), 4);
    assert_eq!(values.first(), values.get(2));
    assert_eq!(values.get(1), values.get(3));
    assert!(close(values.first().copied().unwrap_or_default(), TURN.cos()), "{values:?}");
    assert!(close(values.get(1).copied().unwrap_or_default(), SLOW_TURN.cos()), "{values:?}");
    Ok(())
}
