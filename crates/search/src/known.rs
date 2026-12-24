use std::collections::BTreeSet;

use sift_core::filter::Filter;
use sift_core::num::thin;
use sift_core::time::Deadline;
use sift_core::words::folded;
use sift_store::failure::Failure;

use crate::answer::Refusal;
use crate::asked::Pinned;
use crate::fields::{holds, named};
use crate::living::field_lives;
use crate::nearest::nearest;

const MOST_NAMES_SAID: usize = 20;
const NONE_AT_ALL: &str = "no searched collection holds";
const NONE_HERE: &str = "no collection searched here holds";
const NONE_KNOWN: &str = "no collection searched here is known to hold";

pub(crate) struct Known<'a> {
    pub(crate) held: &'a [Pinned],
    pub(crate) deadline: Deadline,
    pub(crate) alone: bool,
    pub(crate) missed: &'a dyn Fn(u32, &Failure),
}

impl Known<'_> {
    pub(crate) fn decisive(&self) -> bool {
        self.alone && !self.incomplete()
    }

    fn incomplete(&self) -> bool {
        self.held.iter().any(Pinned::incomplete)
    }

    pub(crate) fn unheld(&self, filter: &Filter) -> Result<Vec<String>, Refusal> {
        let mut notes = Vec::new();
        for key in named(filter) {
            let lacking = self.lacking(&key);
            if lacking.len() == self.held.len() && self.decisive() {
                let known = shown(&self.names(), std::slice::from_ref(&key));
                return Err(Refusal::Request(format!("{NONE_AT_ALL} the field `{key}` the filter names; {known}")));
            }
            notes.extend(lacking.into_iter().map(|name| format!("{name} holds no field `{key}`")));
        }
        Ok(notes)
    }

    pub(crate) fn unknown(&self, wanted: &[String]) -> Option<String> {
        let asked: BTreeSet<String> = wanted.iter().map(|name| folded(name.trim())).collect();
        let nowhere = |name: &String| self.lacking(name).len() == self.held.len();
        let missing: Vec<String> = asked.into_iter().filter(nowhere).collect();
        let what = match missing.as_slice() {
            [] => return None,
            [one] => format!("the field `{one}`"),
            many => format!("the fields {}", quoted(many)),
        };
        let none = match (self.incomplete(), self.alone) {
            (true, _) => NONE_KNOWN,
            (false, true) => NONE_AT_ALL,
            (false, false) => NONE_HERE,
        };
        Some(format!("{none} {what} the fields name; {}", shown(&self.names(), &missing)))
    }

    fn lacking(&self, name: &str) -> Vec<&str> {
        let numbered = (0_u32..).zip(self.held);
        let without = numbered.filter(|(scope, pinned)| {
            let held = holds(&pinned.snapshot, pinned.io(self.deadline), name);
            !held.unwrap_or_else(|failure| {
                (self.missed)(*scope, &failure);
                true
            })
        });
        without.map(|(_, pinned)| pinned.name.as_str()).collect()
    }

    fn names(&self) -> BTreeSet<String> {
        let mut known = BTreeSet::new();
        for (scope, pinned) in self.held.iter().enumerate() {
            if let Err(failure) = gather(pinned, self.deadline, &mut known) {
                (self.missed)(thin(scope), &failure);
            }
        }
        known
    }
}

fn gather(pinned: &Pinned, deadline: Deadline, known: &mut BTreeSet<String>) -> Result<(), Failure> {
    for part in pinned.snapshot.parts() {
        for name in part.opened.rows.columns().names() {
            if !known.contains(&name) && field_lives(pinned.io(deadline), part, &name)? {
                known.insert(name);
            }
        }
    }
    Ok(())
}

fn shown(known: &BTreeSet<String>, wanted: &[String]) -> String {
    if known.is_empty() {
        return "they hold: none".to_owned();
    }
    if known.len() <= MOST_NAMES_SAID {
        return format!("they hold: {}", known.iter().map(String::as_str).collect::<Vec<&str>>().join(", "));
    }
    let near = nearest(known, wanted, MOST_NAMES_SAID).join(", ");
    format!("they hold {} fields, the nearest by name: {near}", known.len())
}

fn quoted(names: &[String]) -> String {
    names.iter().map(|name| format!("`{name}`")).collect::<Vec<_>>().join(", ")
}
