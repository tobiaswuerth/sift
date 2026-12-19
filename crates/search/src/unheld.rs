use sift_core::filter::Filter;
use sift_core::time::Deadline;

use crate::answer::{Refusal, Scope};
use crate::fields::{fields, holds, named};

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
            let known = known_fields(scopes, deadline)?;
            let said = format!("no searched collection holds the field `{key}` the filter names; they hold: {known}");
            return Err(Refusal::Request(said));
        }
        notes.extend(lacking.into_iter().map(|name| format!("{name} holds no field `{key}`")));
    }
    Ok(notes)
}

fn known_fields(scopes: &[Scope], deadline: Deadline) -> Result<String, Refusal> {
    let mut known = Vec::new();
    for scope in scopes {
        let held = fields(scope.collection.io(deadline), &scope.collection.snapshot())?;
        known.extend(held.into_iter().map(|field| field.name));
    }
    known.sort_unstable();
    known.dedup();
    Ok(if known.is_empty() { "none".to_owned() } else { known.join(", ") })
}
