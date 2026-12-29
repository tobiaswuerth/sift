use std::collections::HashSet;

use sift_core::hash::ContentHash;
use sift_core::num::at;
use sift_index::snapshot::Snapshot;
use sift_store::catalog::{Catalog, Entry};
use sift_store::failure::Failure;
use sift_store::files::Io;

use crate::noting::accounted;
use crate::run::Run;
use crate::within::file_of;

pub(crate) struct Healing<'a> {
    pub(crate) run: &'a Run,
    pub(crate) io: Io<'a>,
    pub(crate) before: &'a Snapshot,
    pub(crate) fresh: &'a HashSet<ContentHash>,
}

impl Healing<'_> {
    pub(crate) fn complete(&self, after: &Catalog) -> Result<bool, Failure> {
        let unread = self.run.spared.prefixes();
        if !unread.is_empty() && after.layers().iter().all(|layer| layer.rows() == 0) {
            return Ok(false);
        }
        for prefix in unread {
            if !self.whole_under(&prefix, after)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn whole_under(&self, prefix: &str, after: &Catalog) -> Result<bool, Failure> {
        let own = prefix.strip_suffix('#').map_or(Ok(None), |file| after.get(self.io, file))?;
        let mut held = own.map_or(Ok(true), |entry| self.stands(&entry));
        after.walk(self.run.collection.bulk(), prefix, &mut |seen| {
            let within = matches!(held, Ok(true)) && seen.entry.path.starts_with(prefix);
            if within {
                held = self.stands(&seen.entry);
            }
            within
        })?;
        held
    }

    fn stands(&self, entry: &Entry) -> Result<bool, Failure> {
        let Some(content) = entry.state.content().filter(|content| !self.fresh.contains(*content)) else {
            return Ok(true);
        };
        let Some(seat) = self.before.place(self.io, content)? else { return Ok(false) };
        let Some(part) = self.before.parts().get(at(seat.part)) else { return Ok(false) };
        let kind = self.run.plan.converter.as_ref().and_then(|converter| converter.kind(file_of(entry)));
        accounted(self.io, self.before, part, seat.content, kind.as_ref())
    }
}
