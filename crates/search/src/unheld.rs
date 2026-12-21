use sift_core::filter::Filter;

use crate::answer::{Refusal, Scope};
use crate::fields::{holds, known, named};

pub(crate) fn unheld(scopes: &[Scope], filter: &Filter) -> Result<Vec<String>, Refusal> {
    let mut notes = Vec::new();
    for key in named(filter) {
        let lacking: Vec<&str> = scopes
            .iter()
            .filter(|scope| !holds(&scope.collection.snapshot(), &key))
            .map(|scope| scope.name.as_str())
            .collect();
        if lacking.len() == scopes.len() {
            let shown = known(scopes);
            let said = format!("no searched collection holds the field `{key}` the filter names; they hold: {shown}");
            return Err(Refusal::Request(said));
        }
        notes.extend(lacking.into_iter().map(|name| format!("{name} holds no field `{key}`")));
    }
    Ok(notes)
}
