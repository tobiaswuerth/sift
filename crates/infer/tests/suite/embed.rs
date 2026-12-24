use sift_infer::loaded::Loaded;
use sift_testkit::seeded::Seeded;
use sift_testkit::tiny::{TinyModel, WIDE};

use crate::Tested;
use crate::rig::{EMBEDDERS, WIDTH, apart, model, row};

const QWENS: [TinyModel; 3] = [TinyModel::Qwen3, TinyModel::Qwen3Mha, TinyModel::Qwen3Wide];

fn each(kinds: &[TinyModel], check: impl Fn(&Loaded, TinyModel) -> Tested) -> Tested {
    for kind in kinds {
        let (_folder, _package, loaded) = model(*kind)?;
        check(&loaded, *kind).map_err(|error| format!("{kind:?}: {error}"))?;
    }
    Ok(())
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

#[test]
fn a_call_of_more_rows_than_one_batch_takes_is_answered_whole_and_in_the_order_of_the_call() -> Tested {
    let (_folder, _package, loaded) = model(TinyModel::Qwen3)?;
    let mut seeded = Seeded::new(9);
    let rows: Vec<Vec<u32>> = (0..40_u64).map(|place| row(&mut seeded, (place * 7) % 31)).collect::<Result<_, _>>()?;
    let together = loaded.embed(&rows)?;
    assert_eq!(together.len(), rows.len().saturating_mul(WIDTH));
    let (vectors, _) = together.as_chunks::<WIDTH>();
    for (alone, inside) in rows.iter().zip(vectors) {
        let gap = apart(&loaded.embed(std::slice::from_ref(alone))?, inside);
        assert!(gap < 1e-4, "a row of {} tokens differs by {gap}", alone.len());
    }
    Ok(())
}

#[test]
fn a_call_is_judged_whole_before_any_of_it_runs() -> Tested {
    let (_folder, package, loaded) = model(TinyModel::Qwen3)?;
    let mut seeded = Seeded::new(4);
    let unknown = vec![package.formula().vocabulary; 30];
    let usual: Vec<Vec<u32>> = (0..40).map(|_| row(&mut seeded, 20)).collect::<Result<_, _>>()?;
    let rows = [vec![unknown], usual, vec![Vec::new()]].concat();
    let said = loaded.embed(&rows).err().map(|fault| fault.to_string());
    assert_eq!(said, Some(sift_infer::session::Breakdown::Empty.to_string()));
    Ok(())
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
    each(&EMBEDDERS, |loaded, kind| {
        let mut seeded = Seeded::new(1);
        let rows = [row(&mut seeded, 6)?, row(&mut seeded, 6)?, row(&mut seeded, 6)?];
        let vectors = loaded.embed(&rows)?;
        assert_eq!(vectors.len(), rows.len() * width_of(kind));
        finite_unit_rows(&vectors, width_of(kind));
        Ok(())
    })
}

#[test]
fn a_qwen3_rows_vector_is_the_same_alone_and_in_a_batch_with_longer_and_shorter_rows() -> Tested {
    each(&QWENS, |loaded, kind| assert_batch_matches_alone(loaded, width_of(kind)))
}

#[test]
fn a_qwen3_model_gives_the_width_its_package_states() -> Tested {
    for (kind, width) in [(TinyModel::Qwen3, WIDTH), (TinyModel::Qwen3Wide, WIDE / 2)] {
        let (_folder, package, loaded) = model(kind)?;
        assert_eq!(usize::try_from(package.formula().width)?, width, "{kind:?}");
        let vectors = loaded.embed(&[row(&mut Seeded::new(9), 5)?])?;
        assert_eq!(vectors.len(), width, "{kind:?}");
    }
    Ok(())
}

#[test]
fn a_modernbert_rows_vector_is_the_same_alone_and_in_a_batch_with_longer_rows() -> Tested {
    each(&[TinyModel::ModernBert], |loaded, _| assert_batch_matches_alone(loaded, WIDTH))
}

#[test]
fn different_inputs_give_different_vectors_and_the_same_input_the_same_vector() -> Tested {
    each(&EMBEDDERS, |loaded, _| {
        let mut seeded = Seeded::new(3);
        let first = row(&mut seeded, 6)?;
        let base = loaded.embed(std::slice::from_ref(&first))?;
        let mut other_start = first.clone();
        other_start.splice(0..1, [7]);
        assert!(apart(&base, &loaded.embed(&[other_start])?) > 1e-4, "another first token");
        assert!(apart(&base, &loaded.embed(std::slice::from_ref(&first))?) < 1e-6, "the same row");
        assert!(apart(&base, &loaded.embed(&[row(&mut seeded, 6)?])?) > 1e-4, "another row");
        let mut changed = first.clone();
        changed.splice(3..4, [if first.get(3) == Some(&3) { 4 } else { 3 }]);
        assert!(apart(&base, &loaded.embed(&[changed])?) > 1e-4, "another word");
        let mut swapped = first;
        swapped.swap(2, 4);
        assert!(apart(&base, &loaded.embed(&[swapped])?) > 1e-4, "another order");
        Ok(())
    })
}

#[test]
fn an_empty_row_is_refused() -> Tested {
    for kind in EMBEDDERS {
        let (_folder, _package, loaded) = model(kind)?;
        let refused = loaded.embed(&[Vec::new()]).err().map(|error| error.to_string());
        assert_eq!(refused.as_deref(), Some("a row holds no token: every row needs at least one"), "{kind:?}");
    }
    Ok(())
}

#[test]
fn a_model_without_a_ranking_head_refuses_to_score() -> Tested {
    each(&EMBEDDERS, |loaded, _| {
        let refusal = loaded.score(&[vec![1, 5, 2]]).err().map(|error| error.to_string());
        assert_eq!(refusal.as_deref(), Some("this model embeds and does not rank"));
        Ok(())
    })
}

#[test]
fn the_tiny_models_run_on_the_cpu() -> Tested {
    let (_folder, _package, loaded) = model(TinyModel::Qwen3)?;
    assert_eq!(loaded.device(), "cpu");
    Ok(())
}
