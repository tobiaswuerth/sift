use std::fmt::Display;

use sift_core::fields::FieldValue;
use sift_proto::inside::{InnerPlace, ReadTerms};
use sift_proto::message::Message;
use sift_proto::readout::{Body, Readout};

use crate::fault::brief;

pub struct Tour<'a> {
    pub id: u64,
    pub terms: &'a ReadTerms,
    pub tell: &'a mut dyn FnMut(Message),
}

pub(crate) struct Enclosing<'a> {
    pub(crate) path: &'a str,
    pub(crate) name: &'a str,
    pub(crate) place: &'a InnerPlace,
    pub(crate) layer: usize,
}

pub(crate) struct InnerFile {
    pub(crate) path: String,
    pub(crate) place: InnerPlace,
}

impl Enclosing<'_> {
    pub(crate) fn inner(&self, step: u32, name: &str) -> InnerFile {
        let path = if self.path.is_empty() { name.to_owned() } else { format!("{}/{name}", self.path) };
        InnerFile { path, place: self.place.inner(step) }
    }
}

impl InnerFile {
    pub(crate) const fn holding(&self, layer: usize) -> Enclosing<'_> {
        let layer = layer.saturating_add(1);
        Enclosing { path: self.path.as_str(), name: self.path.as_str(), place: &self.place, layer }
    }
}

impl Tour<'_> {
    pub(crate) fn enter(&mut self, inner: &InnerFile) {
        self.stand(&inner.path, &inner.place);
    }

    pub(crate) fn return_to(&mut self, holder: &Enclosing<'_>) {
        self.stand(holder.path, holder.place);
    }

    pub(crate) fn introduce(&mut self, holder: &Enclosing<'_>, body: Body, fields: Vec<FieldValue>) {
        if !holder.place.encloses(&self.terms.after) {
            self.describe(holder, body, fields);
        }
    }

    pub(crate) fn describe(&mut self, holder: &Enclosing<'_>, body: Body, fields: Vec<FieldValue>) {
        self.send(holder.place, Readout { fields, ..bare(holder.path, body) });
    }

    pub(crate) fn give(&mut self, inner: &InnerFile, readout: Readout) {
        self.send(&inner.place, Readout { name: inner.path.clone(), ..readout });
    }

    pub(crate) fn refuse(&mut self, inner: &InnerFile, reason: &dyn Display) {
        self.send(&inner.place, bare(&inner.path, Body::Refused(brief(&reason.to_string()))));
    }

    fn stand(&mut self, path: &str, place: &InnerPlace) {
        (self.tell)(Message::Reading { id: self.id, path: path.to_owned(), place: place.clone() });
    }

    fn send(&mut self, place: &InnerPlace, readout: Readout) {
        (self.tell)(Message::Part { id: self.id, place: place.clone(), readout });
    }
}

pub(crate) fn bare(path: &str, body: Body) -> Readout {
    Readout { name: path.to_owned(), body, ..Readout::of(Vec::new()) }
}
