use sift_core::fields::{prefix, term, value};
use sift_core::filter::{Filter, Op, passes};
use sift_core::rows::RowSet;
use sift_index::snapshot::Opened;
use sift_index::words::List;
use sift_store::failure::Failure;
use sift_store::files::Io;

pub(crate) fn bar_failing(io: Io<'_>, opened: &Opened, filter: &Filter, barred: &mut RowSet) -> Result<(), Failure> {
    let passing = rows(io, opened, filter)?;
    for row in 0..opened.rows.count() {
        if !passing.contains(row) {
            barred.insert(row);
        }
    }
    Ok(())
}

fn rows(io: Io<'_>, opened: &Opened, filter: &Filter) -> Result<RowSet, Failure> {
    let count = opened.rows.count();
    match filter {
        Filter::Has(key) => listed(io, opened, &prefix(key), |_| true),
        Filter::Test { key, op: Op::Is, value } if value.exact().is_some() => {
            termed(io, opened, &term(key, value.exact().unwrap_or_default()))
        }
        Filter::Test { key, op, value } => listed(io, opened, &prefix(key), |held| passes(*op, held, value)),
        Filter::All(all) => {
            let mut found = RowSet::empty(count);
            (0..count).for_each(|row| found.insert(row));
            for each in all {
                let passing = rows(io, opened, each)?;
                (0..count).filter(|row| !passing.contains(*row)).for_each(|row| found.remove(row));
            }
            Ok(found)
        }
        Filter::Any(any) => {
            let mut found = RowSet::empty(count);
            for each in any {
                found.join(&rows(io, opened, each)?);
            }
            Ok(found)
        }
        Filter::Not(inner) => {
            let passing = rows(io, opened, inner)?;
            let mut found = RowSet::empty(count);
            (0..count).filter(|row| !passing.contains(*row)).for_each(|row| found.insert(row));
            Ok(found)
        }
    }
}

fn termed(io: Io<'_>, opened: &Opened, term: &str) -> Result<RowSet, Failure> {
    let mut found = RowSet::empty(opened.rows.count());
    let list = opened.words.list(io, term)?;
    list.iter().flat_map(List::rows).for_each(|row| found.insert(row));
    Ok(found)
}

fn listed(io: Io<'_>, opened: &Opened, prefix: &str, keep: impl Fn(&str) -> bool) -> Result<RowSet, Failure> {
    let mut found = RowSet::empty(opened.rows.count());
    let mut terms = Vec::new();
    let started = opened.words.starting(io, prefix, &mut |term| {
        if value(&term.text, prefix).is_some_and(&keep) {
            terms.push(term.clone());
        }
        true
    });
    started?;
    for term in terms {
        opened.words.listed(io, &term)?.rows().for_each(|row| found.insert(row));
    }
    Ok(found)
}
