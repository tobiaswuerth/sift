use candle_core::Device;
use sift_infer::loaded::Loaded;
use sift_testkit::seeded::Seeded;
use sift_testkit::tiny::{Pooled, TinyModel, write};

use crate::common::{WIDTH, apart, load, model, row};

use crate::Tested;

fn stripped(kind: TinyModel, tensor: &str) -> Result<tempfile::TempDir, Box<dyn std::error::Error>> {
    let folder = tempfile::tempdir()?;
    write(folder.path(), kind, Pooled::Mean)?;
    let path = folder.path().join("model.safetensors");
    let mut held = candle_core::safetensors::load(&path, &Device::Cpu)?;
    held.remove(tensor).ok_or("the tensor exists in the tiny model")?;
    candle_core::safetensors::save(&held, &path)?;
    Ok(folder)
}

fn without(kind: TinyModel, tensor: &str) -> Result<Option<String>, Box<dyn std::error::Error>> {
    let folder = stripped(kind, tensor)?;
    Ok(load(folder.path()).err().map(|error| error.to_string()))
}
fn even(count: u64) -> Result<Vec<Vec<u32>>, Box<dyn std::error::Error>> {
    let mut seeded = Seeded::new(8);
    (0..count).map(|_| Ok(row(&mut seeded, 6)?)).collect()
}

fn rows(count: u64) -> Result<Vec<Vec<u32>>, Box<dyn std::error::Error>> {
    let mut seeded = Seeded::new(6);
    (0..count).map(|number| Ok(row(&mut seeded, number.saturating_mul(5).saturating_add(2))?)).collect()
}

#[test]
fn a_ranker_scores_one_finite_number_per_row() -> Tested {
    for pooled in [Pooled::First, Pooled::Mean] {
        let (_folder, package, loaded) = model(TinyModel::Ranker, pooled)?;
        assert_eq!((package.recipe.ranks, package.recipe.width), (true, 1));
        let scores = loaded.score(&even(3)?)?;
        assert_eq!(scores.len(), 3);
        assert!(scores.iter().all(|score| score.is_finite()), "{scores:?}");
        assert_eq!(loaded.score(&[])?, Vec::<f32>::new());
    }
    Ok(())
}

#[test]
fn a_rankers_score_is_the_same_alone_and_in_a_batch_with_longer_rows() -> Tested {
    let (_folder, _package, loaded) = model(TinyModel::Ranker, Pooled::Mean)?;
    let rows = rows(4)?;
    let together = loaded.score(&rows)?;
    for (place, alone) in rows.iter().enumerate() {
        let single = loaded.score(std::slice::from_ref(alone))?;
        let inside = together.get(place..=place).ok_or("a score")?;
        let gap = apart(&single, inside);
        assert!(gap < 1e-4, "row {place} of {} tokens differs by {gap}", alone.len());
    }
    Ok(())
}

#[test]
fn a_ranker_scores_different_inputs_differently_and_the_same_input_the_same() -> Tested {
    let (_folder, _package, loaded) = model(TinyModel::Ranker, Pooled::Mean)?;
    let held = rows(2)?;
    let (first, second) = (held.first().ok_or("a row")?, held.get(1).ok_or("a row")?);
    let base = loaded.score(std::slice::from_ref(first))?;
    assert!(apart(&base, &loaded.score(std::slice::from_ref(second))?) > 1e-4);
    assert!(apart(&base, &loaded.score(std::slice::from_ref(first))?) < 1e-6);
    Ok(())
}

#[test]
fn an_embedder_states_its_width_and_cannot_score() -> Tested {
    let (_folder, package, loaded) = model(TinyModel::ModernBert, Pooled::Mean)?;
    assert_eq!((package.recipe.ranks, usize::try_from(package.recipe.width)?), (false, WIDTH));
    let refusal = loaded.score(&rows(1)?).err().map(|error| error.to_string());
    assert_eq!(refusal.as_deref(), Some("this model embeds and does not rank"));
    Ok(())
}

#[test]
fn a_weights_file_lacking_a_tensor_is_an_error_that_names_it() -> Tested {
    let missing = [
        (TinyModel::Qwen3, "embed_tokens.weight"),
        (TinyModel::Qwen3, "layers.1.mlp.up_proj.weight"),
        (TinyModel::Qwen3, "norm.weight"),
        (TinyModel::ModernBert, "layers.2.attn.Wo.weight"),
        (TinyModel::ModernBert, "final_norm.weight"),
        (TinyModel::Ranker, "model.layers.0.attn.Wqkv.weight"),
        (TinyModel::Ranker, "head.dense.weight"),
        (TinyModel::Ranker, "classifier.weight"),
        (TinyModel::Qwen3Wide, "linear.weight"),
        (TinyModel::Qwen3Wide, "model.norm.weight"),
        (TinyModel::Bert, "embeddings.position_embeddings.weight"),
        (TinyModel::Bert, "encoder.layer.1.output.LayerNorm.bias"),
    ];
    for (kind, tensor) in missing {
        let message = without(kind, tensor)?.ok_or("the model loaded without a tensor")?;
        assert!(message.contains(&format!("the weights lack the tensor `{tensor}`")), "{kind:?}: {message}");
    }
    Ok(())
}

#[test]
fn a_ranker_without_a_classifier_bias_still_loads_and_scores() -> Tested {
    let folder = stripped(TinyModel::Ranker, "classifier.bias")?;
    let (_, loaded) = load(folder.path())?;
    let scores = loaded.score(&even(2)?)?;
    assert!(scores.len() == 2 && scores.iter().all(|score| score.is_finite()), "{scores:?}");
    Ok(())
}

#[test]
fn a_missing_weights_file_is_an_error() -> Tested {
    let folder = tempfile::tempdir()?;
    write(folder.path(), TinyModel::Qwen3, Pooled::Last)?;
    let (package, _) = load(folder.path())?;
    std::fs::remove_file(folder.path().join("model.safetensors"))?;
    let error = Loaded::load(&package).err().ok_or("the model loaded without its weights")?.to_string();
    assert!(error.contains("os error 2"), "{error}");
    Ok(())
}
