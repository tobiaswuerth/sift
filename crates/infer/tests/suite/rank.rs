use std::error::Error;

use sift_model::formula::Purpose;
use sift_testkit::seeded::Seeded;
use sift_testkit::tiny::{Pooled, TinyModel};

use crate::Tested;
use crate::common::{GOLDEN_NEAR, WIDTH, apart, model, row};
use crate::golden;

fn even(count: u64) -> Result<Vec<Vec<u32>>, Box<dyn Error>> {
    let mut seeded = Seeded::new(8);
    (0..count).map(|_| Ok(row(&mut seeded, 6)?)).collect()
}

fn rows(count: u64) -> Result<Vec<Vec<u32>>, Box<dyn Error>> {
    let mut seeded = Seeded::new(6);
    (0..count).map(|number| Ok(row(&mut seeded, number.saturating_mul(5).saturating_add(2))?)).collect()
}

#[test]
fn a_ranker_scores_one_finite_number_per_row() -> Tested {
    for pooled in [Pooled::First, Pooled::Mean] {
        let (_folder, package, loaded) = model(TinyModel::Ranker, pooled)?;
        assert_eq!((package.formula().kind, package.formula().width), (Purpose::Ranking, 1));
        let scores = loaded.score(&even(3)?)?;
        assert_eq!(scores.len(), 3);
        assert!(scores.iter().all(|score| score.is_finite()), "{scores:?}");
        assert_eq!(loaded.score(&[])?, Vec::<f32>::new());
    }
    Ok(())
}

#[test]
fn a_ranker_answers_the_recorded_golden_score() -> Tested {
    for pooled in [Pooled::First, Pooled::Mean] {
        let (_folder, _package, loaded) = model(TinyModel::Ranker, pooled)?;
        let found = loaded.score(&[golden::ROW.to_vec()])?;
        let wanted = golden::expected(TinyModel::Ranker, pooled)?;
        assert_eq!(found.len(), wanted.len());
        let gap = apart(&found, &wanted);
        assert!(gap < GOLDEN_NEAR, "{pooled:?}: differing by {gap}");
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
    assert_eq!((package.formula().kind, usize::try_from(package.formula().width)?), (Purpose::Embedding, WIDTH));
    let refusal = loaded.score(&rows(1)?).err().map(|error| error.to_string());
    assert_eq!(refusal.as_deref(), Some("this model embeds and does not rank"));
    Ok(())
}
