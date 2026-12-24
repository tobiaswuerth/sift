use std::collections::{BTreeMap, BTreeSet};
use std::mem::take;
use std::time::Duration;

use sift_core::num::wide;
use sift_core::time::{Clock, Deadline};
use sift_proto::inside::{InnerPlace, ReadTerms};
use sift_proto::readout::{Body, MOST_READOUTS, Readout};

use crate::fault::{ConvertFault, brief};

pub const MOST_LEFT_OUT: usize = 8;
pub(crate) const CONVERT_ODD: &str = "the convert worker answered something else than blocks";
const MOST_WAITING: u64 = 1 << 16;
const MOST_UNFOLDED: u64 = 128 << 20;
const TOO_MANY: &str = "holds more files than are read at once: unpack it";
const TOO_MUCH: &str = "holds more text than is read at once: unpack it";

#[derive(Default)]
struct WorkerStand {
    path: String,
    place: InnerPlace,
}

#[derive(Default)]
struct ReadTurn {
    ends: Option<Deadline>,
    parts: u64,
}

#[derive(Default)]
pub struct Unfolding {
    terms: ReadTerms,
    at: WorkerStand,
    turn: ReadTurn,
    own: Option<Readout>,
    parts: BTreeMap<InnerPlace, Readout>,
    told: u64,
    waiting: u64,
    bytes: u64,
    left_out: usize,
}

impl Unfolding {
    #[must_use]
    pub const fn terms(&self) -> &ReadTerms {
        &self.terms
    }

    pub fn begin(&mut self, clock: &dyn Clock, turn: Duration) -> Deadline {
        self.at = WorkerStand::default();
        *self.turn.ends.get_or_insert_with(|| Deadline::within(clock, turn))
    }

    pub fn enters(&mut self, path: String, place: InnerPlace) -> bool {
        let back = place.depth() < self.at.place.depth();
        let left = std::mem::replace(&mut self.at, WorkerStand { path, place });
        if back {
            self.terms.after = left.place;
        } else if left.place.encloses(&self.at.place) && !left.place.encloses(&self.terms.after) {
            self.terms.after = left.place.inner(0);
        }
        !back
    }

    pub fn hold(&mut self, place: InnerPlace, readout: Readout) -> Result<(), ConvertFault> {
        if place.depth() == 0 {
            match &readout.body {
                Body::Blocks(_) => {}
                Body::Raw(_) => return Err(ConvertFault::Refused(CONVERT_ODD.to_owned())),
                Body::Refused(reason) => return Err(ConvertFault::Refused(reason.clone())),
            }
        }
        self.bytes = self.bytes.saturating_add(weight(&readout));
        if self.bytes > MOST_UNFOLDED {
            return Err(ConvertFault::Refused(TOO_MUCH.to_owned()));
        }
        let (count, most) =
            if waits(&readout) { (&mut self.waiting, MOST_WAITING) } else { (&mut self.told, MOST_READOUTS) };
        if *count >= most {
            return Err(ConvertFault::Refused(TOO_MANY.to_owned()));
        }
        *count = count.saturating_add(1);
        self.turn.parts = self.turn.parts.saturating_add(1);
        if place.depth() == 0 {
            self.own = Some(readout);
        } else {
            self.parts.insert(place, readout);
        }
        Ok(())
    }

    #[must_use]
    pub fn stopped(&self, fault: ConvertFault) -> ConvertFault {
        fault.inside(self.at.path.clone(), self.left_out)
    }

    pub fn leaves_out(&mut self, fault: &ConvertFault) -> bool {
        let ConvertFault::Inside { fault: root, .. } = fault else { return false };
        if self.left_out >= MOST_LEFT_OUT {
            return false;
        }
        let WorkerStand { path, place } = take(&mut self.at);
        let refused = Readout { name: path, body: Body::Refused(brief(&root.to_string())), ..Readout::of(Vec::new()) };
        self.parts.insert(place.clone(), refused);
        self.terms.after = place;
        self.left_out = self.left_out.saturating_add(1);
        self.turn.parts = self.turn.parts.saturating_add(1);
        true
    }

    pub fn pauses(&mut self) -> bool {
        take(&mut self.turn).parts > 0
    }

    #[must_use]
    pub fn inner(&mut self) -> Vec<Readout> {
        take(&mut self.parts).into_values().collect()
    }

    #[must_use]
    pub fn own(self) -> Option<Readout> {
        let begun = self.told.saturating_add(self.waiting) > 0;
        self.own.or_else(|| begun.then(|| Readout::of(Vec::new())))
    }
}

pub(crate) fn leave_unread(unfolding: &mut Unfolding, families: &BTreeSet<String>) {
    unfolding.terms.unread = families.iter().cloned().collect();
}

pub fn finish(unfolding: &mut Unfolding, readouts: Vec<Readout>) -> Result<(), ConvertFault> {
    let whole = InnerPlace::default();
    let places = std::iter::once(whole.clone()).chain((1..).map(|step| whole.inner(step)));
    places.zip(readouts).try_for_each(|(place, readout)| unfolding.hold(place, readout))
}

const fn waits(readout: &Readout) -> bool {
    matches!(&readout.body, Body::Blocks(blocks) if blocks.is_empty()) && !readout.to_read.is_empty()
}

fn weight(readout: &Readout) -> u64 {
    match &readout.body {
        Body::Blocks(blocks) => blocks.iter().map(|piece| wide(piece.text.len())).sum(),
        Body::Raw(bytes) => wide(bytes.len()),
        Body::Refused(reason) => wide(reason.len()),
    }
}
