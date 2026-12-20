use sift_core::fields::normalised;
use sift_core::filter::{Filter, Op, Operand};
use sift_core::rows::RowSet;
use sift_core::words::folded;
use sift_index::snapshot::Opened;
use sift_store::failure::Failure;
use sift_store::files::Io;

pub(crate) fn failing(io: Io<'_>, opened: &Opened, filter: &Filter) -> Result<RowSet, Failure> {
    let passing = rows(io, opened, filter)?;
    let count = opened.rows.count();
    let mut failing = RowSet::empty(count);
    for row in 0..count {
        if !passing.contains(row) {
            failing.insert(row);
        }
    }
    Ok(failing)
}

#[derive(Clone, Copy)]
struct FieldTest<'a> {
    key: &'a str,
    op: Op,
    value: &'a Operand,
}

fn rows(io: Io<'_>, opened: &Opened, filter: &Filter) -> Result<RowSet, Failure> {
    let count = opened.rows.count();
    match filter {
        Filter::Has(key) => has(io, opened, key),
        Filter::Test { key, op, value } => compared(io, opened, FieldTest { key, op: *op, value }),
        Filter::Marked => Ok(opened.rows.marked().clone()),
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

fn has(io: Io<'_>, opened: &Opened, key: &str) -> Result<RowSet, Failure> {
    let name = folded(key.trim());
    Ok(opened.rows.columns().present(io, &name)?.unwrap_or_else(|| RowSet::empty(opened.rows.count())))
}

fn compared(io: Io<'_>, opened: &Opened, test: FieldTest<'_>) -> Result<RowSet, Failure> {
    let name = folded(test.key.trim());
    let wanted = effective(test.op, test.value);
    Ok(opened
        .rows
        .columns()
        .matching(io, &name, test.op, &wanted)?
        .unwrap_or_else(|| RowSet::empty(opened.rows.count())))
}

fn effective(op: Op, value: &Operand) -> Operand {
    if op != Op::Is {
        return value.clone();
    }
    let Some(exact) = value.exact() else { return value.clone() };
    Operand::Quoted(normalised(exact))
}
