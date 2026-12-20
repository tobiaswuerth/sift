use std::collections::HashMap;
use std::error::Error;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use candle_core::{DType, Device, Tensor};
use sift_core::time::{Clock, Deadline};
use sift_infer::loaded::Loaded;
use sift_infer::session::{Choice, Runtime, Session};
use sift_model::package::{Package, Trust};
use sift_model::published::Published;
use sift_store::disk::{Disk, SystemClock};
use sift_testkit::clock::Still;
use sift_testkit::runtime::library;
use sift_testkit::seeded::Seeded;
use sift_testkit::tiny::{Pooled, TinyModel, write};
use tempfile::TempDir;

pub(crate) const WIDTH: usize = 16;

pub(crate) const OPEN_WAIT: Duration = Duration::from_secs(60);
pub(crate) const NEAR: f32 = 1e-5;
pub(crate) const EMBEDDERS: [TinyModel; 6] = [
    TinyModel::Qwen3,
    TinyModel::Qwen3Mha,
    TinyModel::Qwen3Both,
    TinyModel::Qwen3Wide,
    TinyModel::ModernBert,
    TinyModel::Bert,
];
pub(crate) const POOLINGS: [Pooled; 3] = [Pooled::Last, Pooled::First, Pooled::Mean];
pub(crate) const RANK_POOLINGS: [Pooled; 2] = [Pooled::First, Pooled::Mean];

pub(crate) struct Case {
    pub(crate) kind: TinyModel,
    pub(crate) pooled: Pooled,
    pub(crate) width: u32,
    pub(crate) tensor: &'static str,
}

pub(crate) const MISSING: [Case; 4] = [
    Case { kind: TinyModel::Qwen3, pooled: Pooled::Last, width: 16, tensor: "embed_tokens.weight" },
    Case { kind: TinyModel::ModernBert, pooled: Pooled::Mean, width: 16, tensor: "final_norm.weight" },
    Case { kind: TinyModel::Ranker, pooled: Pooled::Mean, width: 1, tensor: "head.dense.weight" },
    Case { kind: TinyModel::Bert, pooled: Pooled::Last, width: 16, tensor: "embeddings.position_embeddings.weight" },
];

pub(crate) struct Packed {
    pub(crate) _source: TempDir,
    pub(crate) _output: TempDir,
    pub(crate) loaded: Loaded,
    pub(crate) package: Package,
    pub(crate) runtime: Runtime,
}

fn opened(folder: &Path) -> Result<Published, Box<dyn Error>> {
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::default());
    let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(30));
    Ok(Published::open(&Disk::new(clock), folder, deadline)?)
}

pub(crate) fn model(kind: TinyModel, pooled: Pooled) -> Result<(TempDir, Published, Loaded), Box<dyn Error>> {
    let folder = tempfile::tempdir()?;
    write(folder.path(), kind, pooled)?;
    let (package, loaded) = load(folder.path())?;
    Ok((folder, package, loaded))
}

pub(crate) fn load(folder: &Path) -> Result<(Published, Loaded), Box<dyn Error>> {
    let package = opened(folder)?;
    let loaded = Loaded::load(&package)?;
    Ok((package, loaded))
}

pub(crate) fn row(seeded: &mut Seeded, words: u64) -> Result<Vec<u32>, std::num::TryFromIntError> {
    let inner = (0..words).map(|_| u32::try_from(seeded.below(30).saturating_add(3)));
    let inner = inner.collect::<Result<Vec<u32>, _>>()?;
    Ok([vec![1], inner, vec![2]].concat())
}

pub(crate) fn apart(left: &[f32], right: &[f32]) -> f32 {
    let spread = left.iter().zip(right).map(|(one, other)| (one - other).abs());
    spread.fold(0.0, |most, gap| if gap.is_nan() { f32::INFINITY } else { most.max(gap) })
}

pub(crate) fn library_path() -> Result<PathBuf, Box<dyn Error>> {
    let Some(path) = library() else {
        return Err("ORT_DYLIB_PATH names no runtime: run `cargo xtask gate tools`".into());
    };
    Ok(path)
}

pub(crate) fn packed_open(folder: &Path) -> Result<Package, Box<dyn Error>> {
    let clock: Arc<Still> = Arc::new(Still::default());
    let shared: Arc<dyn Clock> = Arc::<Still>::clone(&clock);
    let deadline = Deadline::within(clock.as_ref(), OPEN_WAIT);
    Ok(Package::open(&Disk::new(shared), folder, Trust::Contents, deadline)?)
}

pub(crate) fn packed(kind: TinyModel, pooled: Pooled) -> Result<Packed, Box<dyn Error>> {
    let (source, published, loaded) = model(kind, pooled)?;
    let library = library_path()?;
    let output = tempfile::tempdir()?;
    let result = sift_infer::pack::pack(source.path(), output.path(), published.recipe.width, &library)?;
    let package = packed_open(&result.path)?;
    let runtime = Runtime::open(&library)?;
    Ok(Packed { _source: source, _output: output, loaded, package, runtime })
}

pub(crate) fn embedding_rows(seeded: &mut Seeded) -> Result<Vec<Vec<u32>>, Box<dyn Error>> {
    Ok(vec![row(seeded, 4)?, row(seeded, 11)?, row(seeded, 1)?])
}

pub(crate) fn assert_compared_embedding(cache: &Packed) -> Result<(), Box<dyn Error>> {
    let mut session: Session = cache.runtime.session(&cache.package, Choice::Cpu)?;
    let mut seeded = Seeded::new(21);
    let rows = embedding_rows(&mut seeded)?;
    let found: Vec<f32> = session.embed(&rows)?.into_iter().flatten().collect();
    let wanted = cache.loaded.embed(&rows)?;
    assert_eq!(found.len(), wanted.len());
    let gap = apart(&found, &wanted);
    assert!(gap < NEAR, "differing by {gap}");
    let even = [row(&mut seeded, 6)?, row(&mut seeded, 6)?];
    let found_even: Vec<f32> = session.embed(&even)?.into_iter().flatten().collect();
    let wanted_even = cache.loaded.embed(&even)?;
    assert_eq!(found_even.len(), wanted_even.len());
    let gap_even = apart(&found_even, &wanted_even);
    assert!(gap_even < NEAR, "even rows differing by {gap_even}");
    Ok(())
}

pub(crate) fn stripped(kind: TinyModel, pooled: Pooled, tensor: &str) -> Result<TempDir, Box<dyn Error>> {
    let folder = tempfile::tempdir()?;
    write(folder.path(), kind, pooled)?;
    let path = folder.path().join("model.safetensors");
    let mut held = candle_core::safetensors::load(&path, &Device::Cpu)?;
    held.remove(tensor).ok_or("the tensor exists in the tiny model")?;
    candle_core::safetensors::save(&held, &path)?;
    Ok(folder)
}

pub(crate) fn reencoded(kind: TinyModel, pooled: Pooled, dtype: DType) -> Result<TempDir, Box<dyn Error>> {
    let folder = tempfile::tempdir()?;
    write(folder.path(), kind, pooled)?;
    let path = folder.path().join("model.safetensors");
    let held = candle_core::safetensors::load(&path, &Device::Cpu)?;
    let converted: Result<HashMap<String, Tensor>, candle_core::Error> =
        held.into_iter().map(|(name, tensor)| Ok((name, tensor.to_dtype(dtype)?))).collect();
    candle_core::safetensors::save(&converted?, &path)?;
    Ok(folder)
}

pub(crate) fn assert_matches_loaded(
    folder: &Path,
    width: u32,
    rows: &[Vec<u32>],
    loaded: &Loaded,
) -> Result<(), Box<dyn Error>> {
    let library = library_path()?;
    let output = tempfile::tempdir()?;
    let result = sift_infer::pack::pack(folder, output.path(), width, &library)?;
    let package = packed_open(&result.path)?;
    let runtime = Runtime::open(&library)?;
    let mut session = runtime.session(&package, Choice::Cpu)?;
    let found: Vec<f32> = session.embed(rows)?.into_iter().flatten().collect();
    let wanted = loaded.embed(rows)?;
    assert_eq!(found.len(), wanted.len());
    let gap = apart(&found, &wanted);
    assert!(gap < NEAR, "differing by {gap}");
    Ok(())
}

pub(crate) fn retyped(folder: &Path, from: &[u8], to: &[u8]) -> Result<(), Box<dyn Error>> {
    let path = folder.join("model.safetensors");
    let mut bytes = std::fs::read(&path)?;
    let Some(prefix) = bytes.get(..8) else { return Err("a length prefix".into()) };
    let length = u64::from_le_bytes(prefix.try_into().map_err(|error| format!("{error}"))?);
    let header = usize::try_from(length)?.checked_add(8).ok_or("a header end")?;
    let spaced = from.len().saturating_sub(1);
    for place in 0..header.saturating_sub(spaced) {
        let end = place.saturating_add(from.len());
        if bytes.get(place..end) == Some(from) {
            let Some(span) = bytes.get_mut(place..end) else { continue };
            span.copy_from_slice(to);
        }
    }
    std::fs::write(&path, bytes)?;
    Ok(())
}

pub(crate) fn with_edge_halves(folder: &Path) -> Result<(), Box<dyn Error>> {
    let path = folder.join("model.safetensors");
    let mut held = candle_core::safetensors::load(&path, &Device::Cpu)?;
    let Some(places) = held.get("embeddings.position_embeddings.weight") else { return Err("positions".into()) };
    let (rows, columns) = places.dims2()?;
    let mut values = places.to_vec2::<f32>()?;
    let Some(last) = rows.checked_sub(1).and_then(|last| values.get_mut(last)) else {
        return Err("a last row".into());
    };
    let edges = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 1.0e-8, 2.5e-6, 0.0, -0.0];
    *last = edges.into_iter().chain(std::iter::repeat(0.0)).take(columns).collect();
    let flat: Vec<f32> = values.into_iter().flatten().collect();
    let changed = Tensor::from_vec(flat, (rows, columns), &Device::Cpu)?;
    held.insert("embeddings.position_embeddings.weight".to_owned(), changed);
    let converted: Result<HashMap<String, Tensor>, candle_core::Error> =
        held.into_iter().map(|(name, tensor)| Ok((name, tensor.to_dtype(DType::F16)?))).collect();
    candle_core::safetensors::save(&converted?, &path)?;
    Ok(())
}

pub(crate) fn width_refusal(kind: TinyModel, pooled: Pooled, width: u32) -> Result<String, Box<dyn Error>> {
    let library = library_path()?;
    let folder = tempfile::tempdir()?;
    write(folder.path(), kind, pooled)?;
    let to = tempfile::tempdir()?;
    match sift_infer::pack::pack(folder.path(), to.path(), width, &library) {
        Ok(_) => Err("the width was accepted".into()),
        Err(fault) => Ok(fault.to_string()),
    }
}
