use sift_core::fields::{prefix, term, value};
use sift_core::filter::{Filter, Op, passes};
use sift_core::rows::RowSet;
use sift_index::lexicon::{Lexicon, List};
use sift_store::failure::Failure;
use sift_store::files::Io;

/// Bars every row of a segment whose document does not pass the filter.
pub(crate) fn barred_unfiltered(
    io: Io<'_>,
    lexicon: &Lexicon,
    filter: &Filter,
    barred: &mut RowSet,
) -> Result<(), Failure> {
    let passing = rows(io, lexicon, filter)?;
    for row in 0..lexicon.rows() {
        if !passing.contains(row) {
            barred.insert(row);
        }
    }
    Ok(())
}

fn rows(io: Io<'_>, lexicon: &Lexicon, filter: &Filter) -> Result<RowSet, Failure> {
    let count = lexicon.rows();
    match filter {
        Filter::Has(key) => listed(io, lexicon, &prefix(key), |_| true),
        Filter::Test { key, op: Op::Is, value: wanted } if !wanted.contains('*') && wanted.parse::<f64>().is_err() => {
            let mut found = RowSet::empty(count);
            let list = lexicon.list(io, &term(key, wanted))?;
            list.iter().flat_map(List::rows).for_each(|row| found.insert(row));
            Ok(found)
        }
        Filter::Test { key, op, value: wanted } => listed(io, lexicon, &prefix(key), |held| passes(*op, held, wanted)),
        Filter::All(all) => {
            let mut found = RowSet::empty(count);
            (0..count).for_each(|row| found.insert(row));
            for each in all {
                let passing = rows(io, lexicon, each)?;
                (0..count).filter(|row| !passing.contains(*row)).for_each(|row| found.remove(row));
            }
            Ok(found)
        }
        Filter::Any(any) => {
            let mut found = RowSet::empty(count);
            for each in any {
                found.join(&rows(io, lexicon, each)?);
            }
            Ok(found)
        }
        Filter::Not(inner) => {
            let passing = rows(io, lexicon, inner)?;
            let mut found = RowSet::empty(count);
            (0..count).filter(|row| !passing.contains(*row)).for_each(|row| found.insert(row));
            Ok(found)
        }
    }
}

fn listed(io: Io<'_>, lexicon: &Lexicon, prefix: &str, keep: impl Fn(&str) -> bool) -> Result<RowSet, Failure> {
    let mut found = RowSet::empty(lexicon.rows());
    let terms: Vec<&str> = lexicon
        .starting(prefix)
        .filter(|(held, _)| value(held, prefix).is_some_and(&keep))
        .map(|(held, _)| held)
        .collect();
    for held in terms {
        let list = lexicon.list(io, held)?;
        list.iter().flat_map(List::rows).for_each(|row| found.insert(row));
    }
    Ok(found)
}
