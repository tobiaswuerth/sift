use std::error::Error;
use std::path::Path;

use sift_model::package::Device as PackageDevice;
use sift_testkit::seeded::Seeded;
use sift_testkit::tiny::TinyModel;

use crate::Tested;
use crate::reader::{Content, inner, messages, numbered, sole, text, unsigned};
use crate::rig::packed;

const QWEN: TinyModel = TinyModel::Qwen3;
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
    let cache = packed(QWEN)?;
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
    let cache = packed(QWEN)?;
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

#[test]
fn a_number_of_64_bits_becomes_the_nearest_of_32_and_the_even_one_between_two() {
    let known = [
        (0x0000_0000_0000_0000, 0x0000_0000),
        (0x8000_0000_0000_0000, 0x8000_0000),
        (0x3ff0_0000_0000_0000, 0x3f80_0000),
        (0xbff0_0000_0000_0000, 0xbf80_0000),
        (0x3ff0_0000_0fff_ffff, 0x3f80_0000),
        (0x3ff0_0000_1000_0000, 0x3f80_0000),
        (0x3ff0_0000_1000_0001, 0x3f80_0001),
        (0x3ff0_0000_3000_0000, 0x3f80_0002),
        (0x3fef_ffff_efff_ffff, 0x3f7f_ffff),
        (0x3fef_ffff_f000_0000, 0x3f80_0000),
        (0x3810_0000_0000_0000, 0x0080_0000),
        (0x380f_ffff_ffff_ffff, 0x0080_0000),
        (0x380f_ffff_c000_0000, 0x0000_0000),
        (0xb800_0000_0000_0000, 0x8000_0000),
        (0x0000_0000_0000_0001, 0x0000_0000),
        (0x47ef_ffff_e000_0000, 0x7f7f_ffff),
        (0x47ef_ffff_f000_0000, 0x7f80_0000),
        (0xc800_0000_0000_0000, 0xff80_0000),
        (0x7ff0_0000_0000_0000, 0x7f80_0000),
        (0x7ff8_0000_0000_0000, 0x7f80_0000),
    ];
    for (given, wanted) in known {
        let found = sift_infer::pack::narrowed(f64::from_bits(given)).to_bits();
        assert_eq!(found, wanted, "{given:016x} became {found:08x}");
    }
}

#[test]
fn numbers_of_64_bits_are_narrowed_as_the_standard_library_reads_them() -> Tested {
    let mut seeded = Seeded::new(64);
    for _ in 0..2000 {
        let turn = f64::from(u32::try_from(seeded.below(1 << 32))?).sin();
        let wanted = format!("{turn:.80}").parse::<f32>()?;
        assert_eq!(sift_infer::pack::narrowed(turn).to_bits(), wanted.to_bits(), "{turn}");
    }
    Ok(())
}
