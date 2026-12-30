use sift_store::failure::Failure;
use sift_store::files::Io;

use crate::packed_places::PackedPlaces;
use crate::place_lots::PlaceStream;
use crate::terms::Term;
use crate::words::{Posting, Terms, Words};

pub(crate) struct ListCursor<'a> {
    words: &'a Words,
    terms: Terms<'a>,
    places: PlaceStream<'a>,
}

impl<'a> ListCursor<'a> {
    pub(crate) fn begin(words: &'a Words) -> Self {
        Self { words, terms: words.terms(), places: PlaceStream::begin(&words.container) }
    }

    pub(crate) fn peek(&mut self, io: Io<'_>) -> Result<Option<&Term>, Failure> {
        self.terms.peek(io)
    }

    pub(crate) fn take(
        &mut self,
        io: Io<'_>,
        text: &str,
        visit: &mut dyn FnMut(Posting, PackedPlaces<'_>) -> Result<(), Failure>,
    ) -> Result<(), Failure> {
        let Some(term) = self.terms.take(text) else { return Ok(()) };
        let list = self.words.listed(io, &term)?;
        for (entry, posting) in (list.entries.first..).zip(list.postings()) {
            visit(posting, self.places.at(io, entry)?)?;
        }
        Ok(())
    }
}
