use std::error::Error;
use std::path::Path;
use std::sync::Arc;

use sift_core::num::wide;
use sift_core::time::{Clock, Deadline};
use sift_model::package::Device as PackageDevice;
use sift_model::weights::Layout;
use sift_store::disk::Disk;
use sift_testkit::clock::Still;
use sift_testkit::tiny::{TinyModel, write};
use tempfile::TempDir;

use crate::Tested;
use crate::rig::{OPEN_WAIT, packed_open, reencoded};
use crate::weights::{Half, read, read_half, save};

const TABLE: &str = "embeddings.tok_embeddings.weight";
const COLUMNS: usize = 16;
const WIDTH: u32 = 16;

struct Widened {
    stored: u16,
    number: u32,
}

const fn widened(stored: u16, number: u32) -> Widened {
    Widened { stored, number }
}

const OF_F16: [Widened; COLUMNS] = [
    widened(0x0000, 0x0000_0000),
    widened(0x8000, 0x8000_0000),
    widened(0x0001, 0x3380_0000),
    widened(0x8001, 0xb380_0000),
    widened(0x0002, 0x3400_0000),
    widened(0x0003, 0x3440_0000),
    widened(0x0200, 0x3800_0000),
    widened(0x0201, 0x3800_4000),
    widened(0x03ff, 0x387f_c000),
    widened(0x83ff, 0xb87f_c000),
    widened(0x0400, 0x3880_0000),
    widened(0x0401, 0x3880_2000),
    widened(0x3c00, 0x3f80_0000),
    widened(0x3555, 0x3eaa_a000),
    widened(0x7bff, 0x477f_e000),
    widened(0xfbff, 0xc77f_e000),
];

const OF_BF16: [Widened; COLUMNS] = [
    widened(0x0000, 0x0000_0000),
    widened(0x8000, 0x8000_0000),
    widened(0x0001, 0x0001_0000),
    widened(0x8001, 0x8001_0000),
    widened(0x007f, 0x007f_0000),
    widened(0x0080, 0x0080_0000),
    widened(0x3380, 0x3380_0000),
    widened(0x3700, 0x3700_0000),
    widened(0x387f, 0x387f_0000),
    widened(0x3880, 0x3880_0000),
    widened(0x3eab, 0x3eab_0000),
    widened(0x3f80, 0x3f80_0000),
    widened(0xbf81, 0xbf81_0000),
    widened(0x40c9, 0x40c9_0000),
    widened(0x477f, 0x477f_0000),
    widened(0xc77f, 0xc77f_0000),
];

fn with_last_row(half: Half, stored: &[u16]) -> Result<TempDir, Box<dyn Error>> {
    let folder = reencoded(TinyModel::ModernBert, half)?;
    let path = folder.path().join("model.safetensors");
    let mut bytes = std::fs::read(&path)?;
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let deadline = Deadline::within(clock.as_ref(), OPEN_WAIT);
    let layout = Layout::read(&Disk::from(clock), &path, deadline)?;
    let last = layout.tensors().iter().map(|tensor| tensor.to).max().ok_or("a tensor")?;
    let start = wide(bytes.len()).checked_sub(last).ok_or("the values")?;
    let end = start.checked_add(layout.tensor(TABLE).ok_or("a table")?.to).ok_or("the end of the table")?;
    let end = usize::try_from(end)?;
    let row = COLUMNS.checked_mul(2).and_then(|row| end.checked_sub(row)).ok_or("the last row")?;
    let written: Vec<u8> = stored.iter().cycle().take(COLUMNS).flat_map(|bits| bits.to_le_bytes()).collect();
    bytes.get_mut(row..end).ok_or("the last row")?.copy_from_slice(&written);
    std::fs::write(&path, bytes)?;
    Ok(folder)
}

fn last_row<T: Copy>(values: &[T]) -> Result<&[T], Box<dyn Error>> {
    Ok(values.last_chunk::<COLUMNS>().ok_or("a last row")?.as_slice())
}

fn refusal(folder: &Path) -> Result<String, Box<dyn Error>> {
    let to = tempfile::tempdir()?;
    let refused = sift_infer::pack::pack(folder, to.path(), WIDTH, sift_testkit::runtime::shared()?).err();
    Ok(refused.ok_or("the model was packed")?.to_string())
}

#[test]
fn source_weights_of_sixteen_bits_keep_their_numbers_bit_for_bit() -> Tested {
    for (half, values) in [(Half::F16, OF_F16), (Half::Bf16, OF_BF16)] {
        let stored: Vec<u16> = values.iter().map(|value| value.stored).collect();
        let folder = with_last_row(half, &stored)?;
        let to = tempfile::tempdir()?;
        let made = sift_infer::pack::pack(folder.path(), to.path(), WIDTH, sift_testkit::runtime::shared()?)?;
        let package = packed_open(&made.path)?;
        let singles = read(&package.files(PackageDevice::Cpu).weights)?;
        let table = singles.get(TABLE).ok_or("the packed table")?;
        let found: Vec<u32> = last_row(&table.values)?.iter().map(|value| value.to_bits()).collect();
        let wanted: Vec<u32> = values.iter().map(|value| value.number).collect();
        assert_eq!(found, wanted, "{half:?}");
        if matches!(half, Half::F16) {
            let halves = read_half(&package.files(PackageDevice::Gpu).weights)?;
            assert_eq!(last_row(&halves.get(TABLE).ok_or("the halved table")?.values)?, stored);
        }
    }
    Ok(())
}

#[test]
fn infinities_and_values_that_are_no_numbers_are_refused_in_sixteen_bits() -> Tested {
    let of_half = [0x7c00, 0xfc00, 0x7c01, 0x7e00, 0xffff].map(|stored| (Half::F16, stored));
    let of_brain = [0x7f80, 0xff80, 0x7f81, 0x7fc0, 0xffff].map(|stored| (Half::Bf16, stored));
    for (half, stored) in of_half.into_iter().chain(of_brain) {
        let said = refusal(with_last_row(half, &[0x0000, stored])?.path())?;
        let named = format!("the weight `{TABLE}` holds a value that is no finite number: ");
        assert!(said.starts_with(&named), "{half:?} {stored:04x}: {said}");
    }
    Ok(())
}

#[test]
fn a_bias_beside_a_weight_that_the_graph_multiplies_by_is_refused_and_one_beside_nothing_is_not() -> Tested {
    let beside = [
        (TinyModel::Qwen3, "layers.1.self_attn.q_proj"),
        (TinyModel::ModernBert, "layers.0.attn.Wqkv"),
        (TinyModel::ModernBert, "final_norm"),
    ];
    for (kind, part) in beside {
        let folder = with_tensor(kind, &format!("{part}.bias"))?;
        let wanted =
            format!("the weights hold the bias `{part}.bias`, which sift does not write: use a model without biases");
        assert_eq!(refusal(folder.path())?, wanted);
    }
    let folder = with_tensor(TinyModel::ModernBert, "decoder.bias")?;
    let to = tempfile::tempdir()?;
    let made = sift_infer::pack::pack(folder.path(), to.path(), WIDTH, sift_testkit::runtime::shared()?)?;
    assert_eq!(made.verdict, "passed");
    Ok(())
}

#[test]
fn a_weight_that_the_graph_does_not_use_is_refused_by_its_name() -> Tested {
    for (kind, name) in [(TinyModel::Qwen3, "adapter.weight"), (TinyModel::ModernBert, "pooler.dense.weight")] {
        let folder = with_tensor(kind, name)?;
        let wanted = format!(
            "the weights hold `{name}`, which the graph that sift writes for this model does not use: its own code \
             may compute with it, so sift does not pack such a model; use another one"
        );
        assert_eq!(refusal(folder.path())?, wanted);
    }
    Ok(())
}

fn with_tensor(kind: TinyModel, name: &str) -> Result<TempDir, Box<dyn Error>> {
    let folder = tempfile::tempdir()?;
    write(folder.path(), kind)?;
    let path = folder.path().join("model.safetensors");
    let mut held = read(&path)?;
    let added = crate::weights::Tensor { sides: vec![wide(COLUMNS)], values: vec![0.5; COLUMNS] };
    held.insert(name.to_owned(), added);
    save(&path, &held, None)?;
    Ok(folder)
}
