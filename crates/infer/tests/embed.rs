mod common;

use sift_infer::loaded::Loaded;
use sift_testkit::seeded::Seeded;
use sift_testkit::tiny::{Kind, Pooled};

use crate::common::{WIDTH, apart, model, row};

type Tested = Result<(), Box<dyn std::error::Error>>;

const EMBEDDERS: [Kind; 4] = [Kind::Qwen3, Kind::Qwen3Mha, Kind::ModernBert, Kind::Bert];
const POOLINGS: [Pooled; 3] = [Pooled::Last, Pooled::First, Pooled::Mean];

fn each(kinds: &[Kind], check: impl Fn(&Loaded, Kind, Pooled) -> Tested) -> Tested {
    for kind in kinds {
        for pooled in POOLINGS {
            let (_folder, _package, loaded) = model(*kind, pooled)?;
            check(&loaded, *kind, pooled).map_err(|error| format!("{kind:?} {pooled:?}: {error}"))?;
        }
    }
    Ok(())
}

fn causal(kind: Kind) -> bool {
    matches!(kind, Kind::Qwen3 | Kind::Qwen3Mha)
}

fn finite_unit_rows(vectors: &[f32]) {
    for vector in vectors.chunks(WIDTH) {
        let size = vector.iter().map(|value| value * value).sum::<f32>().sqrt();
        assert!((size - 1.0).abs() < 1e-4, "length {size}");
    }
}

fn batch_matches_alone(loaded: &Loaded) -> Tested {
    let mut seeded = Seeded::new(2);
    let rows = [row(&mut seeded, 4)?, row(&mut seeded, 17)?, row(&mut seeded, 1)?, row(&mut seeded, 30)?];
    let together = loaded.embed(&rows)?;
    finite_unit_rows(&together);
    for (place, alone) in rows.iter().enumerate() {
        let single = loaded.embed(std::slice::from_ref(alone))?;
        let inside = together.get(place * WIDTH..(place + 1) * WIDTH).ok_or("a row")?;
        let gap = apart(&single, inside);
        assert!(gap < 1e-4, "row {place} of {} tokens differs by {gap}", alone.len());
    }
    Ok(())
}

#[test]
fn every_embedding_row_has_length_one_and_the_stated_width() -> Tested {
    each(&EMBEDDERS, |loaded, _, _| {
        let mut seeded = Seeded::new(1);
        let rows = [row(&mut seeded, 6)?, row(&mut seeded, 6)?, row(&mut seeded, 6)?];
        let vectors = loaded.embed(&rows)?;
        assert_eq!(vectors.len(), rows.len() * WIDTH);
        finite_unit_rows(&vectors);
        Ok(())
    })
}

#[test]
fn a_qwen3_rows_vector_is_the_same_alone_and_in_a_batch_with_longer_rows() -> Tested {
    each(&[Kind::Qwen3, Kind::Qwen3Mha], |loaded, _, _| batch_matches_alone(loaded))
}

#[test]
fn a_modernbert_rows_vector_is_the_same_alone_and_in_a_batch_with_longer_rows() -> Tested {
    each(&[Kind::ModernBert], |loaded, _, _| batch_matches_alone(loaded))
}

#[test]
fn a_bert_rows_vector_is_the_same_alone_and_in_a_batch_with_longer_rows() -> Tested {
    each(&[Kind::Bert], |loaded, _, _| batch_matches_alone(loaded))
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
    let (_folder, _package, loaded) = model(Kind::Qwen3, Pooled::First)?;
    let mut seeded = Seeded::new(4);
    let (one, other) = (row(&mut seeded, 5)?, row(&mut seeded, 9)?);
    let gap = apart(&loaded.embed(&[one])?, &loaded.embed(&[other])?);
    assert!(gap < 1e-5, "a causal model's first position sees only itself: {gap}");
    Ok(())
}

#[test]
fn an_empty_row_is_embedded_as_one_padding_token() -> Tested {
    each(&EMBEDDERS, |loaded, kind, _| {
        let pad = u32::from(kind == Kind::Bert);
        let empty = loaded.embed(&[Vec::new()])?;
        assert_eq!(empty.len(), WIDTH);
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
    let (_folder, _package, loaded) = model(Kind::Qwen3, Pooled::Last)?;
    assert_eq!(loaded.device(), "cpu");
    Ok(())
}
