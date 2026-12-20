use sift_core::filter::Filter;
use sift_core::time::Deadline;

use crate::answer::{Refusal, Scope};
use crate::fields::{holds, known, named};

pub(crate) fn unheld(scopes: &[Scope], filter: &Filter, deadline: Deadline) -> Result<Vec<String>, Refusal> {
    let mut notes = Vec::new();
    for key in named(filter) {
        let mut lacking = Vec::new();
        for scope in scopes {
            if !holds(scope.collection.io(deadline), &scope.collection.snapshot(), &key)? {
                lacking.push(scope.name.as_str());
            }
        }
        if lacking.len() == scopes.len() {
            let shown = known(scopes, deadline)?;
            let said = format!("no searched collection holds the field `{key}` the filter names; they hold: {shown}");
            return Err(Refusal::Request(said));
        }
        notes.extend(lacking.into_iter().map(|name| format!("{name} holds no field `{key}`")));
    }
    Ok(notes)
}
