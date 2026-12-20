use sift_infer::loaded::Loaded;
use sift_testkit::seeded::Seeded;
use sift_testkit::tiny::{Pooled, TinyModel, WIDE};

use crate::Tested;
use crate::common::{WIDTH, apart, load, model, row};

const EMBEDDERS: [TinyModel; 6] = [
    TinyModel::Qwen3,
    TinyModel::Qwen3Mha,
    TinyModel::Qwen3Both,
    TinyModel::Qwen3Wide,
    TinyModel::ModernBert,
    TinyModel::Bert,
];
const BOTH_WAYS: [TinyModel; 2] = [TinyModel::Qwen3Both, TinyModel::Qwen3Wide];
const POOLINGS: [Pooled; 3] = [Pooled::Last, Pooled::First, Pooled::Mean];

fn each(kinds: &[TinyModel], check: impl Fn(&Loaded, TinyModel, Pooled) -> Tested) -> Tested {
    for kind in kinds {
        for pooled in POOLINGS {
            let (_folder, _package, loaded) = model(*kind, pooled)?;
            check(&loaded, *kind, pooled).map_err(|error| format!("{kind:?} {pooled:?}: {error}"))?;
        }
    }
    Ok(())
}

const fn causal(kind: TinyModel) -> bool {
    matches!(kind, TinyModel::Qwen3 | TinyModel::Qwen3Mha)
}

fn width_of(kind: TinyModel) -> usize {
    if kind == TinyModel::Qwen3Wide { WIDE / 2 } else { WIDTH }
}

fn finite_unit_rows(vectors: &[f32], width: usize) {
    for vector in vectors.chunks(width) {
        let size = vector.iter().map(|value| value * value).sum::<f32>().sqrt();
        assert!((size - 1.0).abs() < 1e-4, "length {size}");
    }
}

fn assert_batch_matches_alone(loaded: &Loaded, width: usize) -> Tested {
    let mut seeded = Seeded::new(2);
    let rows = [row(&mut seeded, 4)?, row(&mut seeded, 17)?, row(&mut seeded, 1)?, row(&mut seeded, 30)?];
    let together = loaded.embed(&rows)?;
    finite_unit_rows(&together, width);
    for (place, alone) in rows.iter().enumerate() {
        let single = loaded.embed(std::slice::from_ref(alone))?;
        let start = place.saturating_mul(width);
        let end = place.saturating_add(1).saturating_mul(width);
        let inside = together.get(start..end).ok_or("a row")?;
        let gap = apart(&single, inside);
        assert!(gap < 1e-4, "row {place} of {} tokens differs by {gap}", alone.len());
    }
    Ok(())
}

#[test]
fn every_embedding_row_has_length_one_and_the_stated_width() -> Tested {
    each(&EMBEDDERS, |loaded, kind, _| {
        let mut seeded = Seeded::new(1);
        let rows = [row(&mut seeded, 6)?, row(&mut seeded, 6)?, row(&mut seeded, 6)?];
        let vectors = loaded.embed(&rows)?;
        assert_eq!(vectors.len(), rows.len() * width_of(kind));
        finite_unit_rows(&vectors, width_of(kind));
        Ok(())
    })
}

#[test]
fn a_qwen3_rows_vector_is_the_same_alone_and_in_a_batch_with_longer_rows() -> Tested {
    each(&[TinyModel::Qwen3, TinyModel::Qwen3Mha], |loaded, _, _| assert_batch_matches_alone(loaded, WIDTH))
}

#[test]
fn a_both_ways_rows_vector_is_the_same_alone_and_in_a_batch_with_longer_and_shorter_rows() -> Tested {
    each(&BOTH_WAYS, |loaded, kind, _| assert_batch_matches_alone(loaded, width_of(kind)))
}

#[test]
fn a_both_ways_model_gives_the_width_its_package_states() -> Tested {
    for (kind, width) in [(TinyModel::Qwen3Both, WIDTH), (TinyModel::Qwen3Wide, WIDE / 2)] {
        for pooled in POOLINGS {
            let (_folder, package, loaded) = model(kind, pooled)?;
            assert_eq!(usize::try_from(package.recipe.width)?, width, "{kind:?} {pooled:?}");
            let vectors = loaded.embed(&[row(&mut Seeded::new(9), 5)?])?;
            assert_eq!(vectors.len(), width, "{kind:?} {pooled:?}");
        }
    }
    Ok(())
}

#[test]
fn a_both_ways_first_token_vector_changes_with_what_follows_it() -> Tested {
    for kind in BOTH_WAYS {
        let (_folder, _package, loaded) = model(kind, Pooled::First)?;
        let mut seeded = Seeded::new(4);
        let (one, other) = (row(&mut seeded, 5)?, row(&mut seeded, 9)?);
        let gap = apart(&loaded.embed(&[one])?, &loaded.embed(&[other])?);
        assert!(gap > 1e-4, "{kind:?}: a model reading both ways lets the first position see the rest: {gap}");
    }
    Ok(())
}

#[test]
fn a_squashing_models_vector_differs_from_that_of_its_folder_without_a_modules_file() -> Tested {
    for pooled in POOLINGS {
        let (folder, package, squashed) = model(TinyModel::Qwen3Both, pooled)?;
        assert!(package.recipe.squashed);
        std::fs::remove_file(folder.path().join("modules.json"))?;
        let (plain_package, plain) = load(folder.path())?;
        assert!(!plain_package.recipe.squashed);
        let rows = [row(&mut Seeded::new(5), 7)?];
        let (with, without) = (squashed.embed(&rows)?, plain.embed(&rows)?);
        finite_unit_rows(&with, WIDTH);
        finite_unit_rows(&without, WIDTH);
        assert!(apart(&with, &without) > 1e-4, "{pooled:?}: tanh left the vector as it was");
    }
    Ok(())
}

#[test]
fn a_modernbert_rows_vector_is_the_same_alone_and_in_a_batch_with_longer_rows() -> Tested {
    each(&[TinyModel::ModernBert], |loaded, _, _| assert_batch_matches_alone(loaded, WIDTH))
}

#[test]
fn a_bert_rows_vector_is_the_same_alone_and_in_a_batch_with_longer_rows() -> Tested {
    each(&[TinyModel::Bert], |loaded, _, _| assert_batch_matches_alone(loaded, WIDTH))
}

#[test]
fn different_inputs_give_different_vectors_and_the_same_input_the_same_vector() -> Tested {
    each(&EMBEDDERS, |loaded, kind, pooled| {
        let mut seeded = Seeded::new(3);
        let first = row(&mut seeded, 6)?;
        let base = loaded.embed(std::slice::from_ref(&first))?;
        let mut other_start = first.clone();
        other_start.splice(0..1, [7]);
        assert!(apart(&base, &loaded.embed(&[other_start])?) > 1e-4, "another first token");
        assert!(apart(&base, &loaded.embed(std::slice::from_ref(&first))?) < 1e-6, "the same row");
        if !(causal(kind) && pooled == Pooled::First) {
            assert!(apart(&base, &loaded.embed(&[row(&mut seeded, 6)?])?) > 1e-4, "another row");
            let mut changed = first.clone();
            changed.splice(3..4, [if first.get(3) == Some(&3) { 4 } else { 3 }]);
            assert!(apart(&base, &loaded.embed(&[changed])?) > 1e-4, "another word");
            let mut swapped = first;
            swapped.swap(2, 4);
            assert!(apart(&base, &loaded.embed(&[swapped])?) > 1e-4, "another order");
        }
        Ok(())
    })
}

#[test]
fn a_qwen3_first_token_vector_ignores_what_follows_it() -> Tested {
    let (_folder, _package, loaded) = model(TinyModel::Qwen3, Pooled::First)?;
    let mut seeded = Seeded::new(4);
    let (one, other) = (row(&mut seeded, 5)?, row(&mut seeded, 9)?);
    let gap = apart(&loaded.embed(&[one])?, &loaded.embed(&[other])?);
    assert!(gap < 1e-5, "a causal model's first position sees only itself: {gap}");
    Ok(())
}

#[test]
fn an_empty_row_is_embedded_as_one_padding_token() -> Tested {
    each(&EMBEDDERS, |loaded, kind, _| {
        let pad = u32::from(kind == TinyModel::Bert);
        let empty = loaded.embed(&[Vec::new()])?;
        assert_eq!(empty.len(), width_of(kind));
        assert!(apart(&empty, &loaded.embed(&[vec![pad]])?) < 1e-6);
        Ok(())
    })
}

#[test]
fn a_model_without_a_ranking_head_refuses_to_score() -> Tested {
    each(&EMBEDDERS, |loaded, _, _| {
        let refusal = loaded.score(&[vec![1, 5, 2]]).err().map(|error| error.to_string());
        assert_eq!(refusal.as_deref(), Some("this model embeds and does not rank"));
        Ok(())
    })
}

#[test]
fn the_tiny_models_run_on_the_cpu() -> Tested {
    let (_folder, _package, loaded) = model(TinyModel::Qwen3, Pooled::Last)?;
    assert_eq!(loaded.device(), "cpu");
    Ok(())
}
