use std::error::Error;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_infer::loaded::Loaded;
use sift_infer::session::Runtime;
use sift_model::formula::Purpose;
use sift_model::libraries::ModelRoute;
use sift_model::package::{Package, Trust};
use sift_model::published::Published;
use sift_proto::message::ModelWork;
use sift_store::clock::SystemClock;
use sift_store::disk::Disk;
use sift_testkit::clock::Still;
use sift_testkit::runtime::library;
use sift_testkit::seeded::Seeded;
use sift_testkit::tiny::{TinyModel, WIDE, write};
use tempfile::TempDir;

use crate::weights::{Half, read, save};

pub(crate) const WIDTH: usize = 16;

pub(crate) const OPEN_WAIT: Duration = Duration::from_secs(60);
pub(crate) const GOLDEN_NEAR: f32 = 1e-4;
pub(crate) const EMBEDDERS: [TinyModel; 4] =
    [TinyModel::Qwen3, TinyModel::Qwen3Mha, TinyModel::Qwen3Wide, TinyModel::ModernBert];

pub(crate) const fn work_of(kind: Purpose) -> ModelWork {
    match kind {
        Purpose::Embedding => ModelWork::Embeds,
        Purpose::Ranking => ModelWork::Ranks,
    }
}

pub(crate) struct Case {
    pub(crate) kind: TinyModel,
    pub(crate) width: u32,
    pub(crate) tensor: &'static str,
}

pub(crate) const MISSING: [Case; 3] = [
    Case { kind: TinyModel::Qwen3, width: 16, tensor: "embed_tokens.weight" },
    Case { kind: TinyModel::ModernBert, width: 16, tensor: "final_norm.weight" },
    Case { kind: TinyModel::Ranker, width: 1, tensor: "head.dense.weight" },
];

pub(crate) struct Packed {
    pub(crate) _source: TempDir,
    pub(crate) output: TempDir,
    pub(crate) loaded: Loaded,
    pub(crate) package: Package,
    pub(crate) runtime: &'static Runtime,
}

fn opened(folder: &Path) -> Result<Published, Box<dyn Error>> {
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::default());
    let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(30));
    Ok(Published::open(&Disk::from(clock), folder, deadline)?)
}

fn kept_width(published: &Published) -> Result<u32, std::num::TryFromIntError> {
    let most = u32::try_from(WIDE / 2)?;
    Ok(if published.recipe.ranks { 1 } else { published.recipe.pooled.min(most) })
}

pub(crate) fn model(kind: TinyModel) -> Result<(TempDir, Package, Loaded), Box<dyn Error>> {
    let folder = tempfile::tempdir()?;
    write(folder.path(), kind)?;
    let (package, loaded) = load(folder.path())?;
    Ok((folder, package, loaded))
}

pub(crate) fn load(folder: &Path) -> Result<(Package, Loaded), Box<dyn Error>> {
    let published = opened(folder)?;
    let runtime = sift_testkit::runtime::shared()?;
    let output = folder.join("packed");
    let result = sift_infer::pack::pack(folder, &output, kept_width(&published)?, runtime)?;
    let package = packed_open(&result.path)?;
    let loaded = Loaded::load(&package, runtime, ModelRoute::Cpu)?;
    Ok((package, loaded))
}

pub(crate) const MUTED: u32 = 7;

pub(crate) fn muted() -> Result<(TempDir, Package, Loaded), Box<dyn Error>> {
    let folder = tempfile::tempdir()?;
    write(folder.path(), TinyModel::Qwen3)?;
    let path = folder.path().join("model.safetensors");
    let mut held = read(&path)?;
    let table = held.iter_mut().find(|(name, _)| name.ends_with("embed_tokens.weight")).map(|(_, table)| table);
    let table = table.ok_or("a token table")?;
    let columns = usize::try_from(*table.sides.get(1).ok_or("two sides")?)?;
    let start = usize::try_from(MUTED)?.checked_mul(columns).ok_or("a row")?;
    let end = start.checked_add(columns).ok_or("a row")?;
    table.values.get_mut(start..end).ok_or("a row")?.fill(0.0);
    save(&path, &held, None)?;
    let (package, loaded) = load(folder.path())?;
    Ok((folder, package, loaded))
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

pub(crate) fn runtime_folder() -> Result<PathBuf, Box<dyn Error>> {
    let library = library_path()?;
    Ok(library.parent().map_or_else(|| PathBuf::from("."), Path::to_path_buf))
}

pub(crate) fn model_folder(root: &TempDir, package: &Package) -> PathBuf {
    root.path().join("packed").join(package.name().to_string())
}

fn opened_with(folder: &Path, trust: Trust) -> Result<Package, Box<dyn Error>> {
    let clock: Arc<Still> = Arc::new(Still::default());
    let shared: Arc<dyn Clock> = Arc::<Still>::clone(&clock);
    let deadline = Deadline::within(clock.as_ref(), OPEN_WAIT);
    Ok(Package::open(&Disk::from(shared), folder, trust, deadline)?)
}

pub(crate) fn packed_open(folder: &Path) -> Result<Package, Box<dyn Error>> {
    opened_with(folder, Trust::Contents)
}

pub(crate) fn packed_by_name(folder: &Path) -> Result<Package, Box<dyn Error>> {
    opened_with(folder, Trust::Name)
}

pub(crate) fn packed(kind: TinyModel) -> Result<Packed, Box<dyn Error>> {
    let source = tempfile::tempdir()?;
    write(source.path(), kind)?;
    let published = opened(source.path())?;
    let runtime = sift_testkit::runtime::shared()?;
    let output = tempfile::tempdir()?;
    let result = sift_infer::pack::pack(source.path(), output.path(), kept_width(&published)?, runtime)?;
    let package = packed_open(&result.path)?;
    let loaded = Loaded::load(&package, runtime, ModelRoute::Cpu)?;
    Ok(Packed { _source: source, output, loaded, package, runtime })
}

pub(crate) fn embedding_rows(seeded: &mut Seeded) -> Result<Vec<Vec<u32>>, Box<dyn Error>> {
    Ok(vec![row(seeded, 4)?, row(seeded, 11)?, row(seeded, 1)?])
}

pub(crate) fn stripped(kind: TinyModel, tensor: &str) -> Result<TempDir, Box<dyn Error>> {
    let folder = tempfile::tempdir()?;
    write(folder.path(), kind)?;
    let path = folder.path().join("model.safetensors");
    let mut held = read(&path)?;
    held.remove(tensor).ok_or("the tensor exists in the tiny model")?;
    save(&path, &held, None)?;
    Ok(folder)
}

pub(crate) fn reencoded(kind: TinyModel, half: Half) -> Result<TempDir, Box<dyn Error>> {
    let folder = tempfile::tempdir()?;
    write(folder.path(), kind)?;
    let path = folder.path().join("model.safetensors");
    let held = read(&path)?;
    save(&path, &held, Some(half))?;
    Ok(folder)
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

pub(crate) fn with_unused_row(folder: &Path, edges: &[f32], half: Option<Half>) -> Result<(), Box<dyn Error>> {
    let path = folder.join("model.safetensors");
    let mut held = read(&path)?;
    let places = held.get_mut("embeddings.tok_embeddings.weight").ok_or("words")?;
    let [rows, columns] = places.sides.as_slice() else { return Err("two sides".into()) };
    let (rows, columns) = (usize::try_from(*rows)?, usize::try_from(*columns)?);
    let last_start = rows.checked_sub(1).and_then(|last| last.checked_mul(columns)).ok_or("a last row")?;
    let end = last_start.checked_add(columns).ok_or("a last row")?;
    let last = places.values.get_mut(last_start..end).ok_or("a last row")?;
    for (slot, value) in last.iter_mut().zip(edges.iter().cycle()) {
        *slot = *value;
    }
    save(&path, &held, half)?;
    Ok(())
}

pub(crate) fn width_refusal(kind: TinyModel, width: u32) -> Result<String, Box<dyn Error>> {
    let runtime = sift_testkit::runtime::shared()?;
    let folder = tempfile::tempdir()?;
    write(folder.path(), kind)?;
    let to = tempfile::tempdir()?;
    match sift_infer::pack::pack(folder.path(), to.path(), width, runtime) {
        Ok(_) => Err("the width was accepted".into()),
        Err(fault) => Ok(fault.to_string()),
    }
}
