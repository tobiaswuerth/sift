use sift_core::num::unit;
use sift_model::formula::Purpose;
use sift_model::package::Package;

use crate::session::vectors::cosine;
use crate::session::{Breakdown, Session, unsound};

const SCORE_GAP: f32 = 0.1;
const TOGETHER: usize = 64;

pub(crate) fn answers(session: &mut Session, purpose: Purpose, rows: &[Vec<u32>]) -> Result<Vec<Vec<f32>>, Breakdown> {
    let long = |row: &Vec<u32>| row.len() > TOGETHER;
    let short: Vec<Vec<u32>> = rows.iter().filter(|row| !long(row)).cloned().collect();
    let mut together = Vec::with_capacity(short.len());
    for part in short.chunks(session.limits().rows.max(1)) {
        together.extend(answered(session, purpose, part)?);
    }
    let mut together = together.into_iter();
    let mut found = Vec::with_capacity(rows.len());
    for row in rows {
        let alone = if long(row) { answered(session, purpose, std::slice::from_ref(row))? } else { Vec::new() };
        found.extend(alone.into_iter().next().or_else(|| together.next()));
    }
    Ok(found)
}

fn answered(session: &mut Session, purpose: Purpose, rows: &[Vec<u32>]) -> Result<Vec<Vec<f32>>, Breakdown> {
    if purpose == Purpose::Ranking {
        return Ok(session.score(rows)?.into_iter().map(|score| vec![score]).collect());
    }
    let vectors = session.embed(rows)?;
    if vectors.iter().all(|vector| unit(vector)) { Ok(vectors) } else { Err(unsound(&vectors)) }
}

pub(crate) fn verify(session: &mut Session, package: &Package) -> Result<(), Breakdown> {
    let formula = package.formula();
    let cases = package.reference().cases();
    let rows: Vec<Vec<u32>> = cases.iter().map(|case| case.ids.clone()).collect();
    for (case, answer) in cases.iter().zip(answers(session, formula.kind, &rows)?) {
        if formula.kind == Purpose::Ranking {
            require_like_scores(&answer, &case.output)?;
        } else {
            let found = cosine(&answer, &case.output)?;
            if !found.is_finite() || found < formula.cosine {
                return Err(Breakdown::Reference { cosine: found, bound: formula.cosine });
            }
        }
    }
    Ok(())
}

fn require_like_scores(answer: &[f32], wanted: &[f32]) -> Result<(), Breakdown> {
    let score = |values: &[f32]| values.first().copied().map_or(f64::NAN, f64::from);
    let gap = (score(answer) - score(wanted)).abs();
    let bound = f64::from(SCORE_GAP);
    if gap <= bound { Ok(()) } else { Err(Breakdown::Score { gap, bound }) }
}
