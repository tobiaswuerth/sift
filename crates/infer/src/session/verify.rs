use sift_model::formula::Purpose;
use sift_model::package::Package;

use crate::session::vectors::cosine;
use crate::session::{Breakdown, Session};

pub(super) fn verify(session: &mut Session, package: &Package) -> Result<(), Breakdown> {
    let bound = package.formula().cosine;
    let cases = package.reference().cases();
    let rows: Vec<Vec<u32>> = cases.iter().map(|case| case.ids.clone()).collect();
    let answered: Vec<Vec<f32>> = if package.formula().kind == Purpose::Ranking {
        session.score(&rows)?.into_iter().map(|score| vec![score]).collect()
    } else {
        session.embed(&rows)?
    };
    for (case, vector) in cases.iter().zip(&answered) {
        let found = cosine(vector, &case.output)?;
        if !found.is_finite() || found < bound {
            return Err(Breakdown::Reference { cosine: found, bound });
        }
    }
    Ok(())
}
