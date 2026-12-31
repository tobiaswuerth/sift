use std::error::Error;

use sift_model::formula::Purpose;
use sift_testkit::seeded::Seeded;
use sift_testkit::tiny::TinyModel;

use crate::Tested;
use crate::golden;
use crate::rig::{GOLDEN_NEAR, WIDTH, apart, model, row};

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
    let (_folder, package, mut loaded) = model(TinyModel::Ranker)?;
    assert_eq!((package.formula().kind, package.formula().width), (Purpose::Ranking, 1));
    let scores = loaded.score(&even(3)?)?;
    assert_eq!(scores.len(), 3);
    assert!(scores.iter().all(|score| score.is_finite()), "{scores:?}");
    assert_eq!(loaded.score(&[])?, Vec::<f32>::new());
    Ok(())
}

#[test]
fn a_ranker_answers_the_recorded_golden_score() -> Tested {
    let (_folder, _package, mut loaded) = model(TinyModel::Ranker)?;
    let found = loaded.score(&[golden::ROW.to_vec()])?;
    let wanted = golden::expected(TinyModel::Ranker)?;
    assert_eq!(found.len(), wanted.len());
    let gap = apart(&found, &wanted);
    assert!(gap < GOLDEN_NEAR, "differing by {gap}");
    Ok(())
}

#[test]
fn a_rankers_score_is_the_same_alone_and_in_a_batch_with_longer_rows() -> Tested {
    let (_folder, _package, mut loaded) = model(TinyModel::Ranker)?;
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
    let (_folder, _package, mut loaded) = model(TinyModel::Ranker)?;
    let held = rows(2)?;
    let (first, second) = (held.first().ok_or("a row")?, held.get(1).ok_or("a row")?);
    let base = loaded.score(std::slice::from_ref(first))?;
    assert!(apart(&base, &loaded.score(std::slice::from_ref(second))?) > 1e-4);
    assert!(apart(&base, &loaded.score(std::slice::from_ref(first))?) < 1e-6);
    Ok(())
}

#[test]
fn an_embedder_states_its_width_and_cannot_score() -> Tested {
    let (_folder, package, mut loaded) = model(TinyModel::ModernBert)?;
    assert_eq!((package.formula().kind, usize::try_from(package.formula().width)?), (Purpose::Embedding, WIDTH));
    let refusal = loaded.score(&rows(1)?).err().map(|error| error.to_string());
    assert_eq!(refusal.as_deref(), Some("this model embeds and does not rank"));
    Ok(())
}

#[test]
fn a_ranker_refuses_to_embed_and_goes_on_scoring() -> Tested {
    let (_folder, _package, mut loaded) = model(TinyModel::Ranker)?;
    let refused = loaded.embed(&even(2)?).err().ok_or("a ranker embedded")?;
    assert_eq!(refused.to_string(), "this model ranks and does not embed");
    assert!(refused.harmless());
    assert_eq!(loaded.score(&even(2)?)?.len(), 2);
    Ok(())
}

#[test]
fn a_ranker_scores_a_pair_the_same_to_the_last_bit_alone_and_in_calls_of_any_size_and_order() -> Tested {
    let (_folder, _package, mut loaded) = model(TinyModel::Ranker)?;
    let mut seeded = Seeded::new(775);
    let drawn = |number: u64| Ok(row(&mut seeded, number.saturating_mul(3).saturating_add(2))?);
    let rows = (0..20).map(drawn).collect::<Result<Vec<Vec<u32>>, Box<dyn Error>>>()?;
    let mut alone = Vec::new();
    for row in &rows {
        alone.extend(loaded.score(std::slice::from_ref(row))?.into_iter().map(f32::to_bits));
    }
    let places: Vec<usize> = (0..rows.len()).collect();
    let turned = [0, 7, 13].map(|step| {
        let mut turned = places.clone();
        turned.rotate_left(step);
        turned
    });
    for order in turned.into_iter().chain([places.into_iter().rev().collect()]) {
        for size in [2, 3, 8, 20] {
            for part in order.chunks(size) {
                let call: Vec<Vec<u32>> = part.iter().filter_map(|place| rows.get(*place).cloned()).collect();
                let wanted: Vec<u32> = part.iter().filter_map(|place| alone.get(*place).copied()).collect();
                let found: Vec<u32> = loaded.score(&call)?.into_iter().map(f32::to_bits).collect();
                assert_eq!(found, wanted, "{part:?}");
            }
        }
    }
    Ok(())
}
